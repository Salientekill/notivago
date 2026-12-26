//! Keeps the conversation with the laptop going. One per process: the screen
//! and the background service share it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use notivago_shared::crypto::{Direction, Secret};
use notivago_shared::message::Command;
use notivago_shared::relay::Relay;
use serde::Serialize;
use serde_json::Value;

use crate::memory::{Attention, Event, Memory, News, read_code};

pub static CORE: OnceLock<Arc<Core>> = OnceLock::new();

/// Outside its screen the app stands still, without a background service.
const FREEZES: bool = cfg!(target_os = "ios");

type Teller = Box<dyn Fn(&News) + Send + Sync>;

pub struct Core {
    memory: Mutex<Memory>,
    file: PathBuf,
    /// Shown on the laptop, such as "POCO F7 Ultra".
    name: String,
    tell: Teller,
    /// Grows with every pairing, which retires older listeners.
    generation: AtomicU64,
    /// Live connections of the current generation.
    connected: Mutex<Arc<AtomicUsize>>,
    attention: Mutex<Attention>,
    bell: (Mutex<()>, Condvar),
}

/// What the screen shows.
#[derive(Serialize)]
pub struct View {
    pub paired: bool,
    pub confirmed: bool,
    pub connected: bool,
    pub working: bool,
    pub state: Option<Value>,
    pub state_at: u64,
    pub last_seen: u64,
    pub history: Vec<Event>,
    pub servers: Vec<String>,
}

pub fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Core {
    pub fn open(folder: &Path, name: &str, tell: Teller) -> Arc<Self> {
        let file = folder.join("laptop.json");
        let memory = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Memory>(&b).ok()).unwrap_or_default();
        let core = Arc::new(Self {
            memory: Mutex::new(memory),
            file,
            name: name.into(),
            tell,
            generation: AtomicU64::new(0),
            connected: Default::default(),
            attention: Default::default(),
            bell: Default::default(),
        });
        core.start_listening();
        let watch = Arc::downgrade(&core);
        std::thread::spawn(move || {
            while let Some(core) = watch.upgrade() {
                core.check_silence();
                drop(core);
                std::thread::sleep(Duration::from_secs(60));
            }
        });
        core
    }

    pub fn view(&self) -> View {
        let m = locked(&self.memory);
        let servers = m.pairing.iter().flat_map(|p| &p.servers).map(|s| Relay::new(s).address().to_string()).collect();
        View {
            paired: m.pairing.is_some(),
            confirmed: m.confirmed,
            connected: locked(&self.connected).load(Ordering::SeqCst) > 0,
            working: m.is_working(),
            state: m.state.clone(),
            state_at: m.state_at,
            last_seen: m.last_seen,
            history: m.history.clone(),
            servers,
        }
    }

    pub fn pair(self: &Arc<Self>, code: &str) -> Result<String, String> {
        let device = Secret::generate().encode();
        let pairing = read_code(code, &device).ok_or("bad_code")?;
        *locked(&self.memory) = Memory::new(pairing);
        self.save();
        self.start_listening();
        self.ask(Command::Hello { device, name: self.name.clone() })
    }

    pub fn forget(&self) {
        let _ = self.ask(Command::Unpair);
        self.clear();
    }

    fn clear(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        *locked(&self.memory) = Memory::default();
        self.save();
        self.nudge();
    }

    /// Sends a request and returns its id; the answer comes as news.
    pub fn ask(&self, command: Command) -> Result<String, String> {
        let (id, sealed, topic, servers) = {
            let m = locked(&self.memory);
            let pairing = m.pairing.as_ref().ok_or("not_paired")?;
            let (id, sealed) = m.ask(unix_ms(), command).ok_or("not_paired")?;
            let topic = Secret::decode(&pairing.secret).ok_or("not_paired")?.channel(Direction::ToPc).topic;
            (id, sealed, topic, pairing.servers.clone())
        };
        let sent = servers.iter().any(|s| Relay::new(s).publish(&topic, &sealed, true).is_ok());
        if sent { Ok(id) } else { Err("offline".into()) }
    }

    /// The network came back: connect now instead of waiting.
    pub fn nudge(&self) {
        let _guard = locked(&self.bell.0);
        self.bell.1.notify_all();
    }

    /// Back on screen after being frozen: the old connections may be dead
    /// without knowing it, so they are left behind.
    pub fn reconnect(self: &Arc<Self>) {
        self.start_listening();
        self.nudge();
    }

    fn rest(&self, seconds: u64) {
        let _ = self.bell.1.wait_timeout(locked(&self.bell.0), Duration::from_secs(seconds));
    }

    fn start_listening(self: &Arc<Self>) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let connected = Arc::new(AtomicUsize::new(0));
        *locked(&self.connected) = connected.clone();
        let servers = locked(&self.memory).pairing.as_ref().map_or(vec![], |p| p.servers.clone());
        for server in servers {
            let (core, connected) = (self.clone(), connected.clone());
            std::thread::spawn(move || core.listen(&server, generation, &connected));
        }
    }

    fn listen(&self, server: &str, generation: u64, connected: &AtomicUsize) {
        let relay = Relay::new(server);
        let current = || self.generation.load(Ordering::SeqCst) == generation;
        let (topic, last_seen) = {
            let m = locked(&self.memory);
            let Some(secret) = m.pairing.as_ref().and_then(|p| Secret::decode(&p.secret)) else {
                return;
            };
            (secret.channel(Direction::ToPhone).topic, m.last_seen)
        };
        // What was missed while closed, with a margin for clocks that differ.
        let mut since = if last_seen == 0 { (unix_ms() / 1000).saturating_sub(5) } else { (last_seen / 1000).saturating_sub(120) }.to_string();
        let mut pause = 2;
        while current() {
            let mut counted = false;
            let result = relay.listen(&topic, &mut since, |message| {
                if !counted {
                    counted = true;
                    connected.fetch_add(1, Ordering::SeqCst);
                    (self.tell)(&News::Updated);
                }
                pause = 2;
                if let Some(sealed) = message {
                    self.receive(sealed);
                }
                self.check_silence();
                current()
            });
            if counted {
                connected.fetch_sub(1, Ordering::SeqCst);
            }
            if result.is_err() || !counted {
                self.rest(pause);
                pause = (pause * 2).min(120);
            }
        }
    }

    fn receive(&self, sealed: &str) {
        let news = locked(&self.memory).receive(unix_ms(), sealed);
        if let Some(news) = news {
            if news == News::Unpaired {
                self.clear();
            }
            self.save();
            (self.tell)(&news);
        }
    }

    fn check_silence(&self) {
        let now = unix_ms();
        let since = if FREEZES { locked(&self.attention).since(now) } else { 0 };
        let news = locked(&self.memory).check_silence(now, since);
        if let Some(news) = news {
            self.save();
            (self.tell)(&news);
        }
    }

    /// The folder is private to the app and left out of backups.
    fn save(&self) {
        let write = || -> std::io::Result<()> {
            let temp = self.file.with_extension("tmp");
            std::fs::write(&temp, serde_json::to_vec(&*locked(&self.memory))?)?;
            std::fs::rename(&temp, &self.file)
        };
        if let Err(e) = write() {
            eprintln!("cannot save: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnects_without_waiting_for_the_dead_connection() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let place = format!("http://{}#tok", server.local_addr().unwrap());
        let accept = || {
            let (mut stream, _) = server.accept().unwrap();
            let _ = stream.read(&mut [0; 2048]).unwrap();
            write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{{\"id\":\"o\",\"event\":\"open\"}}\n").unwrap();
            stream
        };
        let dir = tempfile::tempdir().unwrap();
        let pairing = read_code(&Secret::generate().pairing_link(&place), "d1").unwrap();
        std::fs::write(dir.path().join("laptop.json"), serde_json::to_vec(&Memory::new(pairing)).unwrap()).unwrap();
        let core = Core::open(dir.path(), "iPhone", Box::new(|_| {}));
        let becomes = |on: bool| (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            core.view().connected == on
        });
        let _dead = accept(); // says nothing more, and never closes
        assert!(becomes(true));
        core.reconnect();
        assert!(!core.view().connected);
        let fresh = accept();
        assert!(becomes(true));
        drop(fresh);
        assert!(becomes(false), "the dead connection must not count");
    }

    #[test]
    fn remembers_the_laptop_and_forgets_on_request() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Core::open(dir.path(), "POCO", Box::new(|_| {}));
        let core = open();
        assert!(!core.view().paired);
        assert_eq!(core.pair("nonsense"), Err("bad_code".into()));
        assert_eq!(core.ask(Command::Status), Err("not_paired".into()));
        // nobody answers there, but the code is good
        let code = Secret::generate().pairing_link("http://127.0.0.1:9#tok");
        assert_eq!(core.pair(&code), Err("offline".into()));
        let again = open().view();
        assert!(again.paired && !again.confirmed && !again.connected);
        assert_eq!(again.servers, ["127.0.0.1:9"]);
        core.forget();
        assert!(!open().view().paired);
    }
}
