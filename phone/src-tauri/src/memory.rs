//! What the phone knows about the laptop. Pure: time and messages come in,
//! and what to tell the user goes out.

use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use notivago_shared::crypto::{Direction, Secret};
use notivago_shared::message::{Command, Envelope};
use notivago_shared::relay::Relay;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The laptop speaks every 10 minutes while a mode is on.
pub const LOST_MS: u64 = 15 * 60 * 1000;
/// Servers keep messages this long, so older ones are never genuine.
const KEEP_MS: u64 = 12 * 3600 * 1000;
const HISTORY: usize = 50;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Pairing {
    pub secret: String,
    pub servers: Vec<String>,
    /// Tells this phone from another one that saw the same code.
    pub device: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Event {
    pub at: u64,
    /// "hot", "on_battery", "low_battery", "stopping", "lost" or "back".
    pub kind: String,
    pub reason: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Memory {
    pub pairing: Option<Pairing>,
    /// The laptop answered: the code was accepted.
    pub confirmed: bool,
    pub state: Option<Value>,
    pub state_at: u64,
    pub last_seen: u64,
    pub history: Vec<Event>,
    /// Silence is expected (it went to sleep) or was already told.
    quiet: bool,
    seen: HashMap<String, u64>,
}

#[derive(Serialize, PartialEq, Debug)]
#[serde(tag = "tell", rename_all = "snake_case")]
pub enum News {
    /// Only the screen and the discreet notification change.
    Updated,
    Alert { event: Event },
    /// Answer to something asked from this phone.
    Answer { re: String, error: Option<String> },
    Unpaired,
}

/// Since when somebody has been listening. The iPhone freezes the app when it
/// leaves the screen, and that silence says nothing about the laptop.
#[derive(Default)]
pub struct Attention {
    checked: u64,
    since: u64,
}

impl Attention {
    /// Checks come every minute, so a longer gap means we were frozen.
    pub fn since(&mut self, now: u64) -> u64 {
        if now.saturating_sub(self.checked) > 3 * 60 * 1000 {
            self.since = now;
        }
        self.checked = now;
        self.since
    }
}

/// Reads the QR code. Refuses servers that would expose their token.
pub fn read_code(text: &str, device: &str) -> Option<Pairing> {
    let fields: HashMap<_, _> = text.trim().strip_prefix("notivago://pair?")?.split('&').filter_map(|f| f.split_once('=')).collect();
    if *fields.get("v")? != "1" {
        return None;
    }
    let secret = Secret::decode(fields.get("s")?)?.encode();
    let servers = String::from_utf8(URL_SAFE_NO_PAD.decode(fields.get("r")?).ok()?).ok()?;
    let servers: Vec<_> = servers.split(',').map(String::from).collect();
    let safe = servers.iter().all(|s| Relay::new(s).is_safe());
    safe.then(|| Pairing { secret, servers, device: device.into() })
}

impl Memory {
    pub fn new(pairing: Pairing) -> Self {
        Self { pairing: Some(pairing), ..Default::default() }
    }

    pub fn receive(&mut self, now: u64, sealed: &str) -> Option<News> {
        let channel = Secret::decode(&self.pairing.as_ref()?.secret)?.channel(Direction::ToPhone);
        let Envelope { id, at, body } = serde_json::from_slice::<Envelope<Value>>(&channel.open(sealed)?).ok()?;
        self.seen.retain(|_, seen_at| now.abs_diff(*seen_at) <= KEEP_MS);
        if now.abs_diff(at) > KEEP_MS || self.seen.insert(id, at).is_some() {
            return None;
        }
        let word = |name: &str| body[name].as_str().map(String::from);
        let kind = word("is")?;
        if kind == "unpaired" {
            *self = Self::default();
            return Some(News::Unpaired);
        }
        self.confirmed = true;
        if at >= self.last_seen {
            self.last_seen = at;
            if self.history.last().is_some_and(|e| e.kind == "lost") {
                self.remember(at, "back", None);
            }
            self.quiet = kind == "stopping";
        }
        if body["state"].is_object() && at >= self.state_at {
            self.state = Some(body["state"].clone());
            self.state_at = at;
        }
        Some(match kind.as_str() {
            "alert" => News::Alert { event: self.remember(at, &word("alert")?, None) },
            "stopping" => News::Alert { event: self.remember(at, "stopping", word("reason")) },
            "result" | "state" | "paired" => News::Answer { re: word("re")?, error: word("error") },
            _ => News::Updated,
        })
    }

    fn remember(&mut self, at: u64, kind: &str, reason: Option<String>) -> Event {
        let event = Event { at, kind: kind.into(), reason };
        self.history.push(event.clone());
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
        event
    }

    /// Some mode is on, so the laptop should be talking.
    pub fn is_working(&self) -> bool {
        let on = |mode: &str| self.state.as_ref().is_some_and(|s| s[mode]["on"] == true);
        !self.quiet && (on("lid") || on("screen"))
    }

    /// Called now and then. Tells once when the laptop goes silent.
    pub fn check_silence(&mut self, now: u64, listening_since: u64) -> Option<News> {
        if self.pairing.is_none() || !self.is_working() || now.saturating_sub(self.last_seen.max(listening_since)) < LOST_MS {
            return None;
        }
        self.quiet = true;
        Some(News::Alert { event: self.remember(now, "lost", None) })
    }

    /// The sealed text of a request, and its id.
    pub fn ask(&self, now: u64, command: Command) -> Option<(String, String)> {
        let channel = Secret::decode(&self.pairing.as_ref()?.secret)?.channel(Direction::ToPc);
        let id = Secret::generate().encode();
        let text = serde_json::to_vec(&Envelope { id: id.clone(), at: now, body: command }).ok()?;
        Some((id, channel.seal(&text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn being_frozen_is_not_the_laptop_going_silent() {
        let mut m = paired();
        m.state = Some(state(true));
        let mut attention = Attention::default();
        // opened after hours: nothing was heard because nobody was listening
        let opened = T + 300 * MIN;
        let since = attention.since(opened);
        assert_eq!(m.check_silence(opened, since), None);
        // minute by minute, the silence becomes real
        for minute in 1..15 {
            let now = opened + minute * MIN;
            let since = attention.since(now);
            assert_eq!(m.check_silence(now, since), None);
        }
        // frozen again just before the limit: starts over
        let back = opened + 60 * MIN;
        assert_eq!(attention.since(back), back);
        let now = back + MIN;
        assert_eq!(attention.since(now), back);
        assert!(m.check_silence(back + LOST_MS, back).is_some());
    }

    const T: u64 = 1_800_000_000_000;
    const MIN: u64 = 60_000;

    fn secret() -> Secret {
        Secret::decode(&URL_SAFE_NO_PAD.encode([7; 32])).unwrap()
    }
    fn paired() -> Memory {
        let pairing = read_code(&secret().pairing_link("https://relay.example.com#tok"), "d1").unwrap();
        Memory { pairing: Some(pairing), confirmed: true, last_seen: T, ..Default::default() }
    }
    fn laptop(id: &str, at: u64, body: Value) -> String {
        secret().channel(Direction::ToPhone).seal(&serde_json::to_vec(&Envelope { id: id.into(), at, body }).unwrap())
    }
    fn state(lid: bool) -> Value {
        json!({ "lid": { "on": lid }, "screen": { "on": false }, "metrics": { "zone_c": 91.0 } })
    }

    #[test]
    fn reads_the_code_of_the_laptop() {
        let p = read_code(&secret().pairing_link("https://a.example.com#tok,https://ntfy.sh"), "d1").unwrap();
        assert_eq!(p.servers, ["https://a.example.com#tok", "https://ntfy.sh"]);
        assert_eq!((p.secret, p.device.as_str()), (secret().encode(), "d1"));
        let link = |server| secret().pairing_link(server);
        for bad in ["", "https://example.com", "notivago://pair?v=1", "notivago://pair?v=2&s=x&r=y", &link(""), &link("http://a.example.com#tok")] {
            assert_eq!(read_code(bad, "d1"), None, "{bad}");
        }
    }

    #[test]
    fn keeps_the_latest_state() {
        let mut m = paired();
        assert_eq!(m.receive(T + 10, &laptop("1", T + 5, json!({ "is": "alive", "state": state(true) }))), Some(News::Updated));
        assert_eq!((m.state_at, m.last_seen), (T + 5, T + 5));
        // arrives late: must not replace a newer one
        m.receive(T + 20, &laptop("0", T + 1, json!({ "is": "alive", "state": state(false) })));
        assert_eq!(m.state.as_ref().unwrap()["lid"]["on"], true);
    }

    #[test]
    fn an_alert_is_told_and_remembered_once() {
        let mut m = paired();
        let text = laptop("1", T, json!({ "is": "alert", "alert": "hot", "state": state(true) }));
        let event = Event { at: T, kind: "hot".into(), reason: None };
        assert_eq!(m.receive(T + MIN, &text), Some(News::Alert { event: event.clone() }));
        assert_eq!(m.receive(T + MIN, &text), None, "came through the other server too");
        assert_eq!(m.history, [event]);
    }

    #[test]
    fn an_alert_missed_while_offline_still_counts() {
        let mut m = paired();
        let alert = |id: &str, at| laptop(id, at, json!({ "is": "alert", "alert": "low_battery", "state": state(true) }));
        assert!(m.receive(T + 11 * 60 * MIN, &alert("1", T)).is_some());
        assert_eq!(m.receive(T + 13 * 60 * MIN, &alert("2", T)), None);
    }

    #[test]
    fn answers_carry_errors() {
        let mut m = paired();
        let text = laptop("1", T, json!({ "is": "result", "re": "q", "error": "protected process", "state": state(true) }));
        assert_eq!(m.receive(T, &text), Some(News::Answer { re: "q".into(), error: Some("protected process".into()) }));
        let text = laptop("2", T, json!({ "is": "state", "re": "q2", "state": state(true) }));
        assert_eq!(m.receive(T, &text), Some(News::Answer { re: "q2".into(), error: None }));
    }

    #[test]
    fn pairing_is_confirmed_by_the_laptop() {
        let mut m = Memory { confirmed: false, ..paired() };
        m.receive(T, &laptop("1", T, json!({ "is": "paired", "re": "h", "state": state(false) })));
        assert!(m.confirmed);
        assert_eq!(m.receive(T, &laptop("2", T, json!({ "is": "unpaired" }))), Some(News::Unpaired));
        assert!(m.pairing.is_none() && m.state.is_none() && !m.confirmed);
    }

    #[test]
    fn tells_once_when_the_laptop_goes_silent_and_when_it_is_back() {
        let mut m = paired();
        m.receive(T, &laptop("1", T, json!({ "is": "alive", "state": state(true) })));
        assert_eq!(m.check_silence(T + LOST_MS - 1, 0), None);
        let Some(News::Alert { event }) = m.check_silence(T + LOST_MS, 0) else { panic!() };
        assert_eq!((event.kind.as_str(), event.at), ("lost", T + LOST_MS));
        assert_eq!(m.check_silence(T + 2 * LOST_MS, 0), None);
        m.receive(T + 3 * LOST_MS, &laptop("2", T + 3 * LOST_MS, json!({ "is": "alive", "state": state(true) })));
        assert_eq!(m.history.last().unwrap().kind, "back");
        assert!(m.check_silence(T + 4 * LOST_MS, 0).is_some(), "counts again");
    }

    #[test]
    fn silence_is_normal_after_sleeping_or_with_no_mode_on() {
        let mut m = paired();
        m.receive(T, &laptop("1", T, json!({ "is": "alive", "state": state(false) })));
        assert_eq!(m.check_silence(T + 9 * LOST_MS, 0), None);
        let mut m = paired();
        m.receive(T, &laptop("1", T, json!({ "is": "alive", "state": state(true) })));
        let news = m.receive(T, &laptop("2", T + 1, json!({ "is": "stopping", "reason": "StoppedOverheat" })));
        assert_eq!(news, Some(News::Alert { event: Event { at: T + 1, kind: "stopping".into(), reason: Some("StoppedOverheat".into()) } }));
        assert_eq!(m.check_silence(T + 9 * LOST_MS, 0), None);
    }

    #[test]
    fn ignores_strangers() {
        let other = Secret::generate().channel(Direction::ToPhone).seal(b"{}");
        assert_eq!(paired().receive(T, &other), None);
        assert_eq!(paired().receive(T, "garbage"), None);
        assert_eq!(Memory::default().receive(T, "garbage"), None);
    }

    #[test]
    fn the_laptop_understands_what_we_ask() {
        let (id, sealed) = paired().ask(T, Command::Suspend).unwrap();
        let plain = secret().channel(Direction::ToPc).open(&sealed).unwrap();
        let got: Envelope<Command> = serde_json::from_slice(&plain).unwrap();
        assert_eq!((got.id, got.at, got.body), (id, T, Command::Suspend));
        assert!(Memory::default().ask(T, Command::Status).is_none());
    }

    #[test]
    fn the_history_does_not_grow_forever() {
        let mut m = paired();
        for i in 0..80 {
            m.receive(T + i, &laptop(&i.to_string(), T + i, json!({ "is": "alert", "alert": "hot" })));
        }
        assert_eq!(m.history.len(), HISTORY);
        assert_eq!(m.history.last().unwrap().at, T + 79);
    }
}
