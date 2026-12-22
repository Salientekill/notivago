//! Alerts on the owner's phone and actions back. Off, with no network access
//! at all, until a phone is paired.

pub mod alerts;
pub mod link;
pub mod setup;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use notivago_shared::{crypto, message, relay};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::controller::Notice;
use crate::lid::write_atomic;
use crate::sys::secret;
use alerts::Alert;
use link::{Link, Order, Saved};
use message::{Command, Envelope};
use relay::{PUBLIC_SERVER, Relay, Trouble};

/// The laptop, as seen from here.
pub trait Host: Send + Sync + 'static {
    /// May take a moment; never called from the safety loop.
    fn snapshot(&self) -> Value;
    fn execute(&self, command: &Command) -> Result<(), String>;
}

#[derive(Serialize, Default)]
pub struct RemoteStatus {
    pub paired: Option<String>,
    /// Seconds left to scan the code.
    pub pairing: Option<u64>,
    /// Addresses of the servers, never their tokens.
    pub servers: Vec<String>,
}

type Job = Box<dyn FnOnce(&Inner) + Send>;

struct Inner {
    host: Box<dyn Host>,
    /// In order of preference. Every one is listened to; messages go to the
    /// first that works.
    relays: Mutex<Arc<Vec<Relay>>>,
    /// Where the servers and the paired phone are kept.
    servers_path: PathBuf,
    path: PathBuf,
    link: Mutex<Option<Link>>,
    /// Grows with every new link, which retires older listeners.
    generation: AtomicU64,
}

pub struct Remote {
    inner: Arc<Inner>,
    jobs: Mutex<Sender<Job>>,
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Remote {
    /// `forced` replaces the saved servers, for development.
    pub fn open(folder: &Path, forced: Option<Vec<String>>, host: impl Host) -> Self {
        let (path, servers_path) = (folder.join("phone.bin"), folder.join("servers.bin"));
        let servers: Vec<String> = forced.or_else(|| load(&servers_path)).unwrap_or_default();
        let link = load::<Saved>(&path).and_then(|saved| Link::restore(&saved, unix_ms()));
        let known = link.is_some();
        let inner = Arc::new(Inner {
            host: Box::new(host),
            relays: Mutex::new(Arc::new(servers.iter().map(|s| Relay::new(s)).collect())),
            servers_path,
            path,
            link: Mutex::new(link),
            generation: AtomicU64::new(0),
        });
        // One queue, so messages keep their order and nobody waits for them.
        let (jobs, queue) = channel::<Job>();
        let worker = inner.clone();
        std::thread::spawn(move || queue.iter().for_each(|job| job(&worker)));
        let remote = Self { inner, jobs: Mutex::new(jobs) };
        if known {
            remote.listen();
        }
        remote
    }

    pub fn status(&self) -> RemoteStatus {
        let now = unix_ms();
        let servers = self.inner.relays().iter().map(|r| r.address().to_string()).collect();
        match &*self.inner.link() {
            Some(link) if !link.expired(now) => RemoteStatus {
                servers,
                paired: link.device.as_ref().map(|d| d.name.clone()),
                pairing: link.device.is_none().then(|| (link.open_until - now) / 1000),
            },
            _ => RemoteStatus { servers, ..Default::default() },
        }
    }

    pub fn is_paired(&self) -> bool {
        self.inner.link().as_ref().is_some_and(|l| l.device.is_some())
    }

    /// Uses this server from now on, after making sure that it works. The
    /// public one can stand in when it is down.
    pub fn set_server(&self, place: &str, backup: bool) -> Result<(), Trouble> {
        let own = Relay::new(place.trim());
        own.check()?;
        let mut places = vec![own.place.clone()];
        if backup && !own.is_public() {
            places.push(PUBLIC_SERVER.into());
        }
        self.unpair(); // the phone only knows the old one
        if let Err(e) = save(&self.inner.servers_path, &places) {
            eprintln!("cannot remember the server: {e}");
        }
        *self.inner.relays.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(places.iter().map(|p| Relay::new(p)).collect());
        Ok(())
    }

    /// The text for the QR code. One phone at a time: unpair first.
    pub fn start_pairing(&self) -> Result<String, String> {
        if self.is_paired() {
            return Err("already paired".into());
        }
        let relays = self.inner.relays();
        if relays.is_empty() {
            return Err("no server".into());
        }
        let link = Link::pairing(unix_ms());
        let servers: Vec<_> = relays.iter().map(|r| r.place.as_str()).collect();
        let code = link.code(&servers.join(","));
        *self.inner.link() = Some(link);
        self.listen();
        Ok(code)
    }

    pub fn unpair(&self) {
        if self.is_paired() {
            self.run(|inner| inner.goodbye());
        } else {
            self.inner.forget();
        }
    }

    pub fn alert(&self, alert: Alert) {
        self.run(move |inner| inner.send(json!({ "is": "alert", "alert": alert, "state": inner.host.snapshot() }), true));
    }

    pub fn alive(&self) {
        self.run(|inner| inner.send(json!({ "is": "alive", "state": inner.host.snapshot() }), false));
    }

    /// Waits a little for delivery: after this the laptop goes to sleep.
    pub fn stopping(&self, reason: Option<Notice>, patience: Duration) {
        if !self.is_paired() {
            return;
        }
        let (done, delivered) = channel();
        self.run(move |inner| {
            inner.send(json!({ "is": "stopping", "reason": reason }), true);
            let _ = done.send(());
        });
        let _ = delivered.recv_timeout(patience);
    }

    fn run(&self, job: impl FnOnce(&Inner) + Send + 'static) {
        let _ = self.jobs.lock().unwrap_or_else(PoisonError::into_inner).send(Box::new(job));
    }

    fn listen(&self) {
        let generation = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        for which in 0..self.inner.relays().len() {
            let (inner, jobs) = (self.inner.clone(), jobs.clone());
            std::thread::spawn(move || inner.listen(which, generation, &jobs));
        }
    }
}

impl Inner {
    fn link(&self) -> MutexGuard<'_, Option<Link>> {
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn relays(&self) -> Arc<Vec<Relay>> {
        self.relays.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn current(&self, generation: u64) -> bool {
        self.generation.load(Ordering::SeqCst) == generation
    }

    fn listen(&self, which: usize, generation: u64, jobs: &Sender<Job>) {
        let relays = self.relays();
        let mut since = (unix_ms() / 1000).to_string();
        let mut pause = 2;
        while self.current(generation) {
            let Some(topic) = self.link().as_ref().map(Link::listen_topic) else {
                return;
            };
            let result = relays[which].listen(&topic, &mut since, |message| {
                pause = 2; // the connection works
                if !self.current(generation) {
                    return false;
                }
                if self.link().as_ref().is_none_or(|l| l.expired(unix_ms())) {
                    self.forget();
                    return false;
                }
                if let Some(order) = message.and_then(|m| self.receive(m)) {
                    let _ = jobs.send(Box::new(move |inner| inner.obey(order)));
                }
                true
            });
            if let Err(e) = result {
                eprintln!("phone link: {e}");
            }
            std::thread::sleep(Duration::from_secs(pause));
            pause = (pause * 2).min(60);
        }
    }

    fn receive(&self, sealed: &str) -> Option<Order> {
        let mut guard = self.link();
        let link = guard.as_mut()?;
        let order = link.receive(unix_ms(), sealed)?;
        if matches!(order.command, Command::Hello { .. })
            && let Some(saved) = link.saved()
            && let Err(e) = save(&self.path, &saved)
        {
            eprintln!("cannot remember the phone: {e}");
        }
        Some(order)
    }

    fn obey(&self, Order { id, command }: Order) {
        match command {
            Command::Hello { .. } => self.send(json!({ "is": "paired", "re": id, "state": self.host.snapshot() }), false),
            Command::Status => self.send(json!({ "is": "state", "re": id, "state": self.host.snapshot() }), false),
            Command::Unpair => self.goodbye(),
            Command::Suspend => {
                // The answer has to leave before the laptop sleeps.
                self.send(json!({ "is": "result", "re": id, "error": null }), false);
                if let Err(e) = self.host.execute(&command) {
                    self.send(json!({ "is": "result", "re": id, "error": e }), true);
                }
            }
            command => {
                let error = self.host.execute(&command).err();
                self.send(json!({ "is": "result", "re": id, "error": error, "state": self.host.snapshot() }), false);
            }
        }
    }

    fn goodbye(&self) {
        self.send(json!({ "is": "unpaired" }), false);
        self.forget();
    }

    fn forget(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        *self.link() = None;
        let _ = std::fs::remove_file(&self.path);
    }

    fn send(&self, body: Value, urgent: bool) {
        let Some((topic, sealed)) = self.link().as_ref().filter(|l| l.device.is_some()).map(|link| {
            let id = crypto::Secret::generate().encode();
            let text = serde_json::to_vec(&Envelope { id, at: unix_ms(), body }).expect("plain data");
            (link.to_phone.topic.clone(), link.to_phone.seal(&text))
        }) else {
            return;
        };
        for wait in [1, 3, 0] {
            for relay in self.relays().iter() {
                match relay.publish(&topic, &sealed, urgent) {
                    Ok(()) => return,
                    Err(e) => eprintln!("cannot reach the phone: {e}"),
                }
            }
            std::thread::sleep(Duration::from_secs(wait));
        }
    }
}

fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&secret::unprotect(&std::fs::read(path).ok()?)?).ok()
}

fn save(path: &Path, saved: &impl Serialize) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        secret::restrict(folder);
    }
    let sealed = secret::protect(&serde_json::to_vec(saved).map_err(|e| e.to_string())?).ok_or("cannot protect")?;
    write_atomic(path, &sealed).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crypto::{Direction, Secret};
    use std::sync::mpsc::Receiver;

    struct FakeHost(Mutex<Sender<Command>>);
    impl Host for FakeHost {
        fn snapshot(&self) -> Value {
            json!({ "cpu": 42 })
        }
        fn execute(&self, command: &Command) -> Result<(), String> {
            let text = serde_json::to_string(command).unwrap();
            self.0.lock().unwrap().send(serde_json::from_str(&text).unwrap()).unwrap();
            if matches!(command, Command::End { pid: 4, .. }) { Err("protected process".into()) } else { Ok(()) }
        }
    }

    fn remote(folder: &Path, servers: &[&str]) -> (Remote, Receiver<Command>) {
        let (tx, rx) = channel();
        (Remote::open(folder, Some(servers.iter().map(|s| s.to_string()).collect()), FakeHost(Mutex::new(tx))), rx)
    }

    #[test]
    fn the_paired_phone_is_remembered_and_unreadable_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.bin");
        let secret = Secret::generate().encode();
        let device = link::Device { id: "d".into(), name: "POCO".into() };
        save(&path, &Saved { secret: secret.clone(), device }).unwrap();
        assert_eq!(load::<Saved>(&path).unwrap().secret, secret);
        if cfg!(windows) {
            let raw = std::fs::read(&path).unwrap();
            assert!(!raw.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
        std::fs::write(&path, b"garbage").unwrap();
        assert!(load::<Saved>(&path).is_none());
    }

    #[test]
    fn does_not_wait_when_there_is_no_phone() {
        let dir = tempfile::tempdir().unwrap();
        let (remote, _rx) = remote(dir.path(), &["http://127.0.0.1:9"]);
        let start = std::time::Instant::now();
        remote.stopping(None, Duration::from_secs(3));
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(remote.status().paired.is_none() && remote.status().pairing.is_none());
    }

    #[test]
    fn starts_without_a_server_and_remembers_the_chosen_one() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Remote::open(dir.path(), None, FakeHost(Mutex::new(channel().0)));
        let remote = open();
        assert!(remote.status().servers.is_empty() && remote.start_pairing().is_err());
        assert_eq!(remote.set_server("http://127.0.0.1:9#t", false), Err(Trouble::Unreachable));
        assert!(remote.status().servers.is_empty());

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let place = format!("http://{}#s3cret", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });
        remote.set_server(&place, true).unwrap();
        let servers = open().status().servers;
        assert_eq!(servers.len(), 2);
        assert!(servers[0].starts_with("127.0.0.1:") && !servers[0].contains("s3cret"));
        assert_eq!(servers[1], "ntfy.sh");
    }

    /// The whole path, playing the phone's part. The first server is down.
    #[test]
    #[ignore = "needs a relay: NOTIVAGO_RELAY or the public one"]
    fn a_phone_pairs_asks_and_acts() {
        let server = std::env::var("NOTIVAGO_RELAY").unwrap_or(relay::PUBLIC_SERVER.into());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone.bin");
        let (laptop, executed) = remote(dir.path(), &["http://127.0.0.1:9", &server]);
        let code = laptop.start_pairing().unwrap();
        let secret = Secret::decode(code.split("&s=").nth(1).unwrap().split('&').next().unwrap()).unwrap();
        let (to_pc, to_phone) = (secret.channel(Direction::ToPc), secret.channel(Direction::ToPhone));
        let relay = Relay::new(&server);
        let (tx, answers) = channel::<Value>();
        let topic = to_phone.topic.clone();
        std::thread::spawn(move || {
            let _ = Relay::new(&server).listen(&topic, &mut "all".into(), |m| {
                m.is_none_or(|m| tx.send(serde_json::from_slice(&to_phone.open(m).unwrap()).unwrap()).is_ok())
            });
        });
        std::thread::sleep(Duration::from_secs(2));
        let ask = |id: &str, body: Command| {
            let text = serde_json::to_vec(&Envelope { id: id.into(), at: unix_ms(), body }).unwrap();
            relay.publish(&to_pc.topic, &to_pc.seal(&text), false).unwrap();
            answers.recv_timeout(Duration::from_secs(20)).unwrap()["body"].clone()
        };
        let hello = ask("1", Command::Hello { device: "d".into(), name: "POCO".into() });
        assert_eq!((&hello["is"], &hello["state"]["cpu"]), (&json!("paired"), &json!(42)));
        assert_eq!(laptop.status().paired.as_deref(), Some("POCO"));
        assert_eq!(ask("2", Command::Status)["re"], "2");
        assert_eq!(ask("3", Command::End { pid: 4, start_time: 1 })["error"], "protected process");
        assert_eq!(executed.try_recv().unwrap(), Command::End { pid: 4, start_time: 1 });
        assert_eq!(ask("4", Command::Suspend)["error"], Value::Null);
        assert_eq!(ask("5", Command::Unpair)["is"], "unpaired");
        std::thread::sleep(Duration::from_millis(300));
        assert!(!laptop.is_paired() && !path.exists());
    }
}
