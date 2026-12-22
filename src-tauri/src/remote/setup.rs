//! Sets the relay up on the user's own server, over SSH. The password or key
//! is used for that one connection and never stored.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::ChannelMsg;
use russh::client::{self, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key};
use serde::{Deserialize, Serialize};

const INSTALLER: &str = include_str!("../../../relay/deploy/install.sh");
const CONNECT: Duration = Duration::from_secs(15);
const FINISH: Duration = Duration::from_secs(300);

#[derive(Deserialize, Clone)]
pub struct Login {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: Option<String>,
    /// The text of a private key; `password` then unlocks it.
    pub key: Option<String>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Check,
    Install,
    Remove,
}

/// Fixed names, which the panel translates.
#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    BadAddress,
    Unreachable,
    /// The server is not the one the user confirmed.
    IdentityChanged,
    BadKey,
    LoginRefused,
    /// Connected, but the work did not finish.
    Interrupted,
}

struct Gate {
    /// `None` accepts nobody: just takes note of who answered.
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Gate {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false); // a plain key is what the user can compare
        };
        let print = key.fingerprint(HashAlg::Sha256).to_string();
        let same = self.expected.as_ref() == Some(&print);
        *self.seen.lock().unwrap() = Some(print);
        Ok(same)
    }
}

/// Goes into a command line on the server, so only plain names pass.
pub fn valid_host(host: &str) -> bool {
    host.contains('.')
        && host.len() < 254
        && !host.starts_with(['-', '.'])
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

/// On a thread of its own: the caller may already be inside a runtime, which
/// cannot hold another one.
fn wait_for<T: Send>(work: impl Future<Output = T> + Send) -> T {
    std::thread::scope(|s| s.spawn(|| runtime().block_on(work)).join()).expect("the work does not panic")
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("system resources")
}

async fn knock(host: &str, port: u16, expected: Option<String>) -> (Option<Handle<Gate>>, Option<String>) {
    let seen = Arc::new(Mutex::new(None));
    let gate = Gate { expected, seen: seen.clone() };
    let config = Arc::new(client::Config { inactivity_timeout: Some(FINISH), ..Default::default() });
    let session = tokio::time::timeout(CONNECT, client::connect(config, (host, port), gate)).await;
    let print = seen.lock().unwrap().take();
    (session.ok().and_then(Result::ok), print)
}

/// Who is answering at this address. Sends no login.
pub fn identity(host: &str, port: u16) -> Result<String, Failure> {
    if !valid_host(host) {
        return Err(Failure::BadAddress);
    }
    wait_for(knock(host, port, None)).1.ok_or(Failure::Unreachable)
}

/// `program` is the relay to install. The answers are the installer's own.
pub fn run(login: &Login, identity: &str, action: Action, program: &[u8]) -> Result<BTreeMap<String, String>, Failure> {
    if !valid_host(&login.host) {
        return Err(Failure::BadAddress);
    }
    wait_for(async {
        let (session, seen) = knock(&login.host, login.port, Some(identity.into())).await;
        let mut session = match (session, seen) {
            (Some(session), _) => session,
            (None, Some(other)) if other != identity => return Err(Failure::IdentityChanged),
            _ => return Err(Failure::Unreachable),
        };
        enter(&mut session, login).await?;
        let work = tokio::time::timeout(FINISH, perform(&session, &login.host, action, program)).await;
        work.ok().and_then(Result::ok).map(|text| answers(&text)).filter(|a| !a.is_empty()).ok_or(Failure::Interrupted)
    })
}

async fn enter(session: &mut Handle<Gate>, login: &Login) -> Result<(), Failure> {
    let password = login.password.clone().unwrap_or_default();
    let result = match &login.key {
        Some(text) => {
            let unlock = Some(password.as_str()).filter(|p| !p.is_empty());
            let key = decode_secret_key(text, unlock).map_err(|_| Failure::BadKey)?;
            let hash = session.best_supported_rsa_hash().await.ok().flatten().flatten();
            session.authenticate_publickey(&login.user, PrivateKeyWithHashAlg::new(Arc::new(key), hash)).await
        }
        None => session.authenticate_password(&login.user, password).await,
    };
    match result {
        Ok(answer) if answer.success() => Ok(()),
        Ok(_) => Err(Failure::LoginRefused),
        Err(_) => Err(Failure::Unreachable),
    }
}

/// Both files go through the input, to a private folder that is erased at the
/// end. The installer runs from a file, or `apt` would swallow its text.
fn command(host: &str, action: Action) -> String {
    let action = match action {
        Action::Check => "check",
        Action::Install => "install",
        Action::Remove => "remove",
    };
    let size = INSTALLER.len();
    format!(
        "d=$(mktemp -d) && trap 'rm -rf \"$d\"' EXIT && head -c {size} >\"$d/install.sh\" && cat >\"$d/relay\" && \
         if [ \"$(id -u)\" = 0 ]; then as=; else as='sudo -n'; fi; \
         $as env NOTIVAGO_BIN=\"$d/relay\" sh \"$d/install.sh\" {action} {host} </dev/null 2>/dev/null"
    )
}

async fn perform(session: &Handle<Gate>, host: &str, action: Action, program: &[u8]) -> Result<String, russh::Error> {
    let mut channel = session.channel_open_session().await?;
    channel.exec(true, command(host, action)).await?;
    channel.data(INSTALLER.as_bytes()).await?;
    if action == Action::Install {
        channel.data(program).await?;
    }
    channel.eof().await?;
    let mut out = vec![];
    while let Some(message) = channel.wait().await {
        if let ChannelMsg::Data { data } = message {
            out.extend_from_slice(&data);
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn answers(text: &str) -> BTreeMap<String, String> {
    text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.trim().into())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_reach_the_command_line() {
        assert!(valid_host("relay.example.com") && valid_host("203.0.113.7"));
        for bad in ["", "server", "a.b;reboot", "a.b c", "$(id).x", "-o.x", ".x", "a.b\nc", "a.b'"] {
            assert!(!valid_host(bad), "{bad:?}");
        }
        assert_eq!(identity("a.b;reboot", 22), Err(Failure::BadAddress));
    }

    /// The panel's commands already run inside the app's own runtime.
    #[test]
    fn works_from_inside_the_app() {
        let print = runtime().block_on(async { identity("127.0.0.1", 9) });
        assert_eq!(print, Err(Failure::Unreachable));
        let login = Login { host: "127.0.0.1".into(), port: 9, user: "root".into(), password: None, key: None };
        let result = runtime().block_on(async { run(&login, "SHA256:x", Action::Check, &[]) });
        assert_eq!(result, Err(Failure::Unreachable));
    }

    #[test]
    fn reads_the_installer_answers() {
        let a = answers("system=Ubuntu 24.04\nnoise\nport_80=\nconnect=https://a.b#x=y\n");
        assert_eq!(a["system"], "Ubuntu 24.04");
        assert_eq!(a["port_80"], "");
        assert_eq!(a["connect"], "https://a.b#x=y");
        assert_eq!(a.len(), 3);
    }

    #[test]
    fn the_installer_has_unix_line_ends() {
        assert!(!INSTALLER.contains('\r'));
    }

    /// NOTIVAGO_SSH_HOST, _PRINT and _KEY (a file). Only looks.
    #[test]
    #[ignore = "needs a server"]
    fn looks_at_a_real_server() {
        let var = |name: &str| std::env::var(format!("NOTIVAGO_SSH_{name}")).unwrap();
        let (host, print) = (var("HOST"), var("PRINT"));
        assert_eq!(identity(&host, 22).unwrap(), print);
        let key = std::fs::read_to_string(var("KEY")).unwrap();
        let login = Login { host, port: 22, user: "root".into(), password: None, key: Some(key) };
        assert_eq!(run(&login, "SHA256:other", Action::Check, &[]), Err(Failure::IdentityChanged));
        let wrong = Login { key: None, password: Some("not-the-password".into()), ..login.clone() };
        assert_eq!(run(&wrong, &print, Action::Check, &[]), Err(Failure::LoginRefused));
        let found = run(&login, &print, Action::Check, &[]).unwrap();
        println!("{found:?}");
        assert_eq!(found["ready"], "yes");
    }
}
