//! Carries sealed messages through an ntfy server.

use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use ureq::{Agent, RequestBuilder};
use ureq::tls::TlsConfig;

pub const PUBLIC_SERVER: &str = "https://ntfy.sh";

#[derive(PartialEq, Debug)]
pub enum Trouble {
    /// Not an address, or one without HTTPS.
    BadAddress,
    WrongToken,
    Unreachable,
}

/// Tokens travel in every request, so only this computer may skip HTTPS.
fn safe(server: &str) -> bool {
    let host = |scheme| server.strip_prefix(scheme).map(|rest| rest.split(['/', ':']).next().unwrap_or_default());
    host("https://").is_some_and(|h| h.contains('.') && !h.contains(char::is_whitespace)) || host("http://") == Some("127.0.0.1")
}
/// The server sends a sign of life every 45 seconds.
const SILENCE: Duration = Duration::from_secs(100);
const TIMEOUT: Duration = Duration::from_secs(15);

pub struct Relay {
    agent: Agent,
    server: String,
    token: Option<String>,
    /// As typed: the address, then "#" and the token when there is one.
    pub place: String,
}

#[derive(Deserialize)]
struct Event {
    id: String,
    event: String,
    #[serde(default)]
    message: String,
}

impl Relay {
    pub fn new(place: &str) -> Self {
        let (server, token) = place.split_once('#').unwrap_or((place, ""));
        // Deprecated for lacking post-quantum key exchange. The messages are
        // sealed before TLS with a key that only travels in the QR code, so
        // this adds no exposure, and it avoids building a second C library.
        #[allow(deprecated)]
        let crypto = Arc::new(rustls::crypto::ring::default_provider());
        let tls = TlsConfig::builder().unversioned_rustls_crypto_provider(crypto).build();
        let agent = Agent::config_builder()
            .tls_config(tls)
            .user_agent("Notivago")
            .timeout_connect(Some(TIMEOUT))
            .timeout_recv_response(Some(TIMEOUT))
            .timeout_per_read(Some(SILENCE))
            .build()
            .into();
        let token = Some(token).filter(|t| !t.is_empty()).map(|t| format!("Bearer {t}"));
        Self { agent, server: server.trim_end_matches('/').into(), token, place: place.into() }
    }

    /// Whether the token would travel protected.
    pub fn is_safe(&self) -> bool {
        safe(&self.server)
    }

    pub fn is_public(&self) -> bool {
        self.server == PUBLIC_SERVER
    }

    /// The address without the token, to show on screen.
    pub fn address(&self) -> &str {
        self.server.split_once("://").map_or(&self.server, |(_, host)| host)
    }

    /// Asks for nothing, on a topic nobody uses, just to see the answer.
    pub fn check(&self) -> Result<(), Trouble> {
        if !safe(&self.server) {
            return Err(Trouble::BadAddress);
        }
        let url = format!("{}/nv{}/json?poll=1", self.server, "0".repeat(32));
        match self.sign(self.agent.get(url)).call() {
            Ok(_) => Ok(()),
            Err(ureq::Error::StatusCode(401 | 403)) => Err(Trouble::WrongToken),
            Err(_) => Err(Trouble::Unreachable),
        }
    }

    fn sign<B>(&self, request: RequestBuilder<B>) -> RequestBuilder<B> {
        match &self.token {
            Some(token) => request.header("Authorization", token),
            None => request,
        }
    }

    pub fn publish(&self, topic: &str, sealed: &str, urgent: bool) -> Result<(), String> {
        self.sign(self.agent.post(format!("{}/{topic}", self.server)))
            .header("Priority", if urgent { "high" } else { "default" })
            .send(sealed)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Stays on one connection until it drops or `on_message` returns false.
    /// `since` remembers the last message, so none is lost in between.
    pub fn listen(&self, topic: &str, since: &mut String, mut on_message: impl FnMut(Option<&str>) -> bool) -> Result<(), String> {
        let url = format!("{}/{topic}/json?since={since}", self.server);
        let response = self.sign(self.agent.get(url)).call().map_err(|e| e.to_string())?;
        for line in BufReader::new(response.into_body().into_reader()).lines() {
            let line = line.map_err(|e| e.to_string())?;
            let Ok(event) = serde_json::from_str::<Event>(&line) else {
                continue;
            };
            let is_message = event.event == "message";
            if is_message {
                *since = event.id;
            }
            if !on_message(is_message.then_some(&event.message)) {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    fn server(body: &'static str) -> (Relay, Receiver<String>) {
        server_with(body, "")
    }

    /// Answers one request with `body` and reports what was asked.
    fn server_with(body: &'static str, token: &str) -> (Relay, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay = Relay::new(&format!("http://{}/{token}", listener.local_addr().unwrap()));
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = String::new();
            let mut buffer = [0; 4096];
            loop {
                let n = stream.read(&mut buffer).unwrap();
                request.push_str(&String::from_utf8_lossy(&buffer[..n]));
                let done = !request.starts_with("POST") || request.ends_with("sealed-text");
                if n == 0 || (request.contains("\r\n\r\n") && done) {
                    break;
                }
            }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            tx.send(request).unwrap();
        });
        (relay, rx)
    }

    #[test]
    fn publishes_to_the_topic() {
        let (relay, request) = server("{}");
        relay.publish("nvabc", "sealed-text", true).unwrap();
        let request = request.recv().unwrap().to_lowercase();
        assert!(request.starts_with("post /nvabc http/1.1"));
        assert!(request.contains("priority: high") && request.ends_with("sealed-text"));
    }

    #[test]
    fn listens_and_remembers_the_last_message() {
        let (relay, request) = server(concat!(
            r#"{"id":"o1","event":"open","topic":"t"}"#, "\n", "garbage\n",
            r#"{"id":"m1","event":"message","message":"one"}"#, "\n",
            r#"{"id":"k1","event":"keepalive"}"#, "\n",
            r#"{"id":"m2","event":"message","message":"two"}"#, "\n",
        ));
        let (mut since, mut got) = ("m0".to_string(), vec![]);
        relay.listen("t", &mut since, |m| { got.extend(m.map(String::from)); true }).unwrap();
        assert_eq!(got, ["one", "two"]);
        assert_eq!(since, "m2");
        assert!(request.recv().unwrap().starts_with("GET /t/json?since=m0 "));
    }

    #[test]
    fn presents_the_token_but_not_in_the_address() {
        let (relay, request) = server_with("{}", "#s3cret");
        relay.publish("nvabc", "sealed-text", false).unwrap();
        let request = request.recv().unwrap();
        assert!(request.starts_with("POST /nvabc HTTP/1.1"));
        assert!(request.to_lowercase().contains("authorization: bearer s3cret"));
        let (relay, request) = server_with("", "#s3cret");
        relay.listen("t", &mut "all".into(), |_| true).unwrap();
        assert!(request.recv().unwrap().to_lowercase().contains("authorization: bearer s3cret"));
    }

    #[test]
    fn checks_a_server_before_using_it() {
        assert_eq!(server("").0.check(), Ok(()));
        assert_eq!(Relay::new("http://127.0.0.1:9#t").check(), Err(Trouble::Unreachable));
        for bad in ["", "relay", "http://relay.example.com#t", "https://", "https://a b.com", "ftp://a.com"] {
            assert_eq!(Relay::new(bad).check(), Err(Trouble::BadAddress), "{bad}");
        }
        assert_eq!(Relay::new("https://relay.example.com/#t").address(), "relay.example.com");
    }

    #[test]
    fn stops_when_told_to() {
        let (relay, _request) = server("{\"id\":\"a\",\"event\":\"keepalive\"}\n{\"id\":\"b\",\"event\":\"message\",\"message\":\"x\"}\n");
        let mut calls = 0;
        relay.listen("t", &mut "all".into(), |_| { calls += 1; false }).unwrap();
        assert_eq!(calls, 1);
    }
}
