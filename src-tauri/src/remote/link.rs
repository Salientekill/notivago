//! The bond with one phone: who may talk to us, and since when.

use serde::{Deserialize, Serialize};

use super::crypto::{Channel, Direction, Secret};
use super::message::{Command, Envelope, Inbox};

pub const PAIRING_MS: u64 = 5 * 60 * 1000;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// What is written to disk, protected by the system.
#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub secret: String,
    pub device: Device,
}

pub struct Link {
    secret: Secret,
    pub device: Option<Device>,
    /// Until when an unpaired phone may present itself.
    pub open_until: u64,
    pub to_phone: Channel,
    to_pc: Channel,
    inbox: Inbox,
}

/// A command that passed every check, with the id to answer to.
#[derive(PartialEq, Debug)]
pub struct Order {
    pub id: String,
    pub command: Command,
}

impl Link {
    pub fn pairing(now: u64) -> Self {
        // A new secret has no past, so there is nothing old to refuse.
        Self::build(Secret::generate(), None, now + PAIRING_MS, 0)
    }

    pub fn restore(saved: &Saved, now: u64) -> Option<Self> {
        Some(Self::build(Secret::decode(&saved.secret)?, Some(saved.device.clone()), 0, now))
    }

    fn build(secret: Secret, device: Option<Device>, open_until: u64, opened_at: u64) -> Self {
        Self {
            to_phone: secret.channel(Direction::ToPhone),
            to_pc: secret.channel(Direction::ToPc),
            inbox: Inbox::new(opened_at),
            secret,
            device,
            open_until,
        }
    }

    pub fn saved(&self) -> Option<Saved> {
        Some(Saved { secret: self.secret.encode(), device: self.device.clone()? })
    }

    /// The server is part of the code, so each laptop may use its own.
    pub fn code(&self, server: &str) -> String {
        self.secret.pairing_link(server)
    }

    pub fn listen_topic(&self) -> String {
        self.to_pc.topic.clone()
    }

    pub fn expired(&self, now: u64) -> bool {
        self.device.is_none() && now >= self.open_until
    }

    /// Anything unexpected is dropped without an answer.
    pub fn receive(&mut self, now: u64, sealed: &str) -> Option<Order> {
        let Envelope { id, at, body } = serde_json::from_slice::<Envelope<Command>>(&self.to_pc.open(sealed)?).ok()?;
        self.inbox.accept(now, &id, at).ok()?;
        match (&self.device, &body) {
            (None, Command::Hello { device, name }) if now < self.open_until => {
                let name = name.chars().filter(|c| !c.is_control()).take(40).collect();
                self.device = Some(Device { id: device.clone(), name });
            }
            (Some(known), Command::Hello { device, .. }) if known.id == *device => {}
            (None, _) | (_, Command::Hello { .. }) => return None,
            _ => {}
        }
        Some(Order { id, command: body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000_000;

    fn send(link: &Link, id: &str, at: u64, body: Command) -> String {
        link.to_pc.seal(&serde_json::to_vec(&Envelope { id: id.into(), at, body }).unwrap())
    }
    fn hello(device: &str) -> Command {
        Command::Hello { device: device.into(), name: "POCO".into() }
    }
    fn paired() -> Link {
        let mut link = Link::pairing(T);
        let text = send(&link, "h", T + 1, hello("d1"));
        assert!(link.receive(T + 2, &text).is_some());
        link
    }

    #[test]
    fn the_first_phone_in_time_is_paired() {
        let link = paired();
        assert_eq!(link.device, Some(Device { id: "d1".into(), name: "POCO".into() }));
        assert!(!link.expired(T + 10 * PAIRING_MS));
    }

    /// Nothing older can exist for a secret that was just made.
    #[test]
    fn pairs_a_phone_whose_clock_is_a_little_behind() {
        let mut link = Link::pairing(T);
        let text = send(&link, "h", T - 30_000, hello("d1"));
        assert!(link.receive(T + 5, &text).is_some());
        let next = send(&link, "s", T - 25_000, Command::Status);
        assert!(link.receive(T + 5_000, &next).is_some(), "and goes on obeying it");
    }

    #[test]
    fn the_code_expires() {
        let mut link = Link::pairing(T);
        let late = T + PAIRING_MS;
        assert!(!link.expired(late - 1) && link.expired(late));
        let text = send(&link, "h", late, hello("d1"));
        assert_eq!(link.receive(late, &text), None);
        assert_eq!(link.device, None);
    }

    #[test]
    fn nothing_is_obeyed_before_pairing() {
        let mut link = Link::pairing(T);
        let text = send(&link, "s", T + 1, Command::Suspend);
        assert_eq!(link.receive(T + 1, &text), None);
    }

    #[test]
    fn a_second_phone_cannot_take_over() {
        let mut link = paired();
        let text = send(&link, "h2", T + 5, hello("d2"));
        assert_eq!(link.receive(T + 5, &text), None);
        assert_eq!(link.device.as_ref().unwrap().id, "d1");
        let again = send(&link, "h3", T + 6, hello("d1"));
        assert!(link.receive(T + 6, &again).is_some());
    }

    #[test]
    fn obeys_once_and_ignores_strangers() {
        let mut link = paired();
        let text = send(&link, "s", T + 9, Command::Suspend);
        assert_eq!(link.receive(T + 9, &text), Some(Order { id: "s".into(), command: Command::Suspend }));
        assert_eq!(link.receive(T + 10, &text), None, "repeated");
        let stranger = send(&Link::pairing(T), "x", T + 9, Command::Suspend);
        assert_eq!(link.receive(T + 9, &stranger), None);
        assert_eq!(link.receive(T + 9, "garbage"), None);
    }

    #[test]
    fn survives_a_restart() {
        let link = paired();
        let saved = link.saved().unwrap();
        let mut again = Link::restore(&saved, T + 100).unwrap();
        let text = send(&link, "s", T + 101, Command::Status);
        assert_eq!(again.receive(T + 101, &text).unwrap().command, Command::Status);
        assert!(Link::pairing(T).saved().is_none());
    }
}
