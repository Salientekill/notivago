//! Passes sealed messages between Notivago laptops and phones. It speaks the
//! small part of the ntfy protocol that Notivago uses, keeps everything in
//! memory and never logs addresses, topics or messages.

mod store;

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures_util::stream;
use serde::Deserialize;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, broadcast};
use tokio::time::{Instant, interval_at};

use store::{MAX_BYTES, Message, Refusal, Store};

const LISTENERS: usize = 5000;
const MIN_TOKEN: usize = 32;
const ALIVE: Duration = Duration::from_secs(45);

#[derive(Clone)]
struct App {
    store: Arc<Mutex<Store>>,
    listeners: Arc<Semaphore>,
    /// Only a trusted proxy may tell the visitor's address.
    behind_proxy: bool,
    /// Whoever does not present it is turned away. `None` is open to anyone.
    token: Option<Arc<str>>,
}

impl App {
    fn new(behind_proxy: bool, token: Option<&str>) -> Self {
        Self { store: Arc::default(), listeners: Arc::new(Semaphore::new(LISTENERS)), behind_proxy, token: token.map(Into::into) }
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn admits(&self, headers: &HeaderMap) -> bool {
        let Some(token) = &self.token else {
            return true;
        };
        let told = headers.get(header::AUTHORIZATION).and_then(|h| h.as_bytes().strip_prefix(b"Bearer ")).unwrap_or_default();
        // Looks at every byte, so the time taken does not help guessing.
        told.len() == token.len() && told.iter().zip(token.bytes()).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
    }

    fn visitor(&self, headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
        let told = || headers.get("x-forwarded-for")?.to_str().ok()?.rsplit(',').next()?.trim().parse().ok();
        self.behind_proxy.then(told).flatten().unwrap_or(peer.ip())
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Refusal::BadTopic => StatusCode::NOT_FOUND,
            Refusal::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Refusal::TooMany => StatusCode::TOO_MANY_REQUESTS,
            Refusal::Full => StatusCode::SERVICE_UNAVAILABLE,
        }
        .into_response()
    }
}

fn line(message: &Message) -> String {
    serde_json::to_string(message).expect("plain data") + "\n"
}

fn sign(event: &'static str) -> String {
    line(&Message { id: String::new(), time: now(), event, message: String::new() })
}

async fn publish(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(topic): Path<String>,
    headers: HeaderMap,
    text: String,
) -> Result<String, Refusal> {
    let from = app.visitor(&headers, peer);
    app.store().publish(now(), from, &topic, text).map(|m| line(&m))
}

#[derive(Deserialize)]
struct Follow {
    #[serde(default)]
    since: String,
    #[serde(default)]
    poll: String,
}

struct Listener {
    first: Option<String>,
    live: broadcast::Receiver<Message>,
    alive: tokio::time::Interval,
    _place: OwnedSemaphorePermit,
}

async fn follow(State(app): State<App>, Path(topic): Path<String>, Query(ask): Query<Follow>) -> Result<Response, Refusal> {
    let since = if ask.since.is_empty() { now().to_string() } else { ask.since };
    let (missed, live) = app.store().follow(now(), &topic, &since)?;
    let missed: String = missed.iter().map(line).collect();
    let kind = [(header::CONTENT_TYPE, "application/x-ndjson"), (header::CACHE_CONTROL, "no-store")];
    if ask.poll == "1" {
        return Ok((kind, missed).into_response());
    }
    let place = app.listeners.clone().try_acquire_owned().map_err(|_| Refusal::Full)?;
    let listener = Listener { first: Some(sign("open") + &missed), live, alive: interval_at(Instant::now() + ALIVE, ALIVE), _place: place };
    let body = stream::unfold(listener, |mut l| async move {
        let text = match l.first.take() {
            Some(first) => first,
            None => tokio::select! {
                message = l.live.recv() => line(&message.ok()?), // fell behind: let it reconnect
                _ = l.alive.tick() => sign("keepalive"),
            },
        };
        Some((Ok::<_, Infallible>(text), l))
    });
    Ok((kind, Body::from_stream(body)).into_response())
}

async fn guard(State(app): State<App>, request: Request, next: Next) -> Response {
    if app.admits(request.headers()) { next.run(request).await } else { StatusCode::UNAUTHORIZED.into_response() }
}

fn router(app: App) -> Router {
    Router::new()
        .route("/{topic}", post(publish))
        .route("/{topic}/json", get(follow))
        .route_layer(from_fn_with_state(app.clone(), guard))
        .route("/health", get(|| async { concat!("notivago-relay ", env!("CARGO_PKG_VERSION"), "\n") }))
        .layer(DefaultBodyLimit::max(MAX_BYTES))
        .with_state(app)
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    if std::env::args().any(|a| a == "--version") {
        println!("notivago-relay {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let address = std::env::var("NOTIVAGO_LISTEN").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let on = |name| std::env::var(name).is_ok_and(|v| v == "1");
    let token = std::env::var("NOTIVAGO_TOKEN").ok().filter(|t| t.len() >= MIN_TOKEN);
    if token.is_none() && !on("NOTIVAGO_OPEN") {
        let why = format!("set NOTIVAGO_TOKEN ({MIN_TOKEN} characters or more), or NOTIVAGO_OPEN=1 to serve anyone");
        return Err(std::io::Error::other(why));
    }
    let app = App::new(on("NOTIVAGO_BEHIND_PROXY"), token.as_deref());
    let cleaner = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(300));
        loop {
            every.tick().await;
            cleaner.store().clean(now());
        }
    });
    let listener = tokio::net::TcpListener::bind(&address).await?;
    println!("notivago-relay {} on {address}", env!("CARGO_PKG_VERSION"));
    let service = router(app).into_make_service_with_connect_info::<SocketAddr>();
    tokio::select! {
        result = axum::serve(listener, service) => result,
        _ = stop() => Ok(()), // listeners never end by themselves
    }
}

async fn stop() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signals work");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "nv00112233445566778899aabbccddeeff";

    async fn server(behind_proxy: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let service = router(App::new(behind_proxy, None)).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await });
        url
    }

    #[tokio::test]
    async fn a_listener_gets_missed_and_new_messages() {
        let url = server(false).await;
        let client = reqwest::Client::new();
        let send = |text: &'static str| client.post(format!("{url}/{A}")).body(text).send();
        send("before").await.unwrap().error_for_status().unwrap();
        let mut stream = client.get(format!("{url}/{A}/json?since=all")).send().await.unwrap();
        let first = String::from_utf8(stream.chunk().await.unwrap().unwrap().to_vec()).unwrap();
        assert!(first.starts_with(r#"{"id":"","#) && first.contains(r#""event":"open""#) && first.contains("before"));
        send("after").await.unwrap();
        let next = stream.chunk().await.unwrap().unwrap();
        assert!(String::from_utf8_lossy(&next).contains(r#""message":"after""#));
    }

    #[tokio::test]
    async fn polling_answers_at_once() {
        let url = server(false).await;
        let text = reqwest::get(format!("{url}/{A}/json?since=all&poll=1")).await.unwrap().text().await.unwrap();
        assert_eq!(text, "");
    }

    #[tokio::test]
    async fn refuses_what_it_should() {
        let url = server(false).await;
        let client = reqwest::Client::new();
        let status = async |path: &str, size: usize| client.post(format!("{url}/{path}")).body("x".repeat(size)).send().await.unwrap().status();
        assert_eq!(status("alerts", 1).await, 404);
        assert_eq!(status(A, MAX_BYTES + 1).await, 413);
        assert_eq!(status(A, MAX_BYTES).await, 200);
        assert!(reqwest::get(format!("{url}/health")).await.unwrap().status().is_success());
    }

    #[tokio::test]
    async fn without_the_token_nothing_works() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let service = router(App::new(false, Some("right"))).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await });
        let client = reqwest::Client::new();
        for (token, status) in [("", 401), ("Bearer wrong", 401), ("Bearer righ", 401), ("right", 401), ("Bearer right", 200)] {
            let post = client.post(format!("{url}/{A}")).header("authorization", token).body("x").send().await.unwrap();
            let get = client.get(format!("{url}/{A}/json?poll=1")).header("authorization", token).send().await.unwrap();
            assert_eq!((post.status().as_u16(), get.status().as_u16()), (status, status), "{token}");
        }
        assert_eq!(client.post(format!("{url}/{A}")).body("x").send().await.unwrap().status(), 401);
        assert_eq!(client.get(format!("{url}/health")).send().await.unwrap().status(), 200);
    }

    #[tokio::test]
    async fn only_a_trusted_proxy_tells_the_address() {
        let headers = HeaderMap::from_iter([("x-forwarded-for".parse().unwrap(), "6.6.6.6, 7.7.7.7".parse().unwrap())]);
        let peer: SocketAddr = "1.1.1.1:5".parse().unwrap();
        assert_eq!(App::new(false, None).visitor(&headers, peer), peer.ip());
        assert_eq!(App::new(true, None).visitor(&headers, peer), IpAddr::from([7, 7, 7, 7]));
    }
}
