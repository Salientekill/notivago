//! Messages waiting to be picked up. In memory only: nothing touches the disk.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;

use serde::Serialize;
use tokio::sync::broadcast;

pub const MAX_BYTES: usize = 4096;
const KEEP_SECONDS: u64 = 12 * 3600;
const PER_TOPIC: usize = 60;
const TOPICS: usize = 20_000;
/// Per address: a burst, then one more every few seconds.
const BURST: f64 = 40.0;
const PER_SECOND: f64 = 0.2;

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Message {
    pub id: String,
    pub time: u64,
    pub event: &'static str,
    pub message: String,
}

struct Topic {
    messages: VecDeque<Message>,
    live: broadcast::Sender<Message>,
    used: u64,
}

#[derive(PartialEq, Debug)]
pub enum Refusal {
    BadTopic,
    TooLarge,
    TooMany,
    Full,
}

#[derive(Default)]
pub struct Store {
    topics: HashMap<String, Topic>,
    visitors: HashMap<IpAddr, (f64, u64)>,
    count: u64,
}

/// Only names derived from a pairing secret: "nv" and 32 hex digits.
pub fn valid(topic: &str) -> bool {
    topic.strip_prefix("nv").is_some_and(|t| t.len() == 32 && t.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

impl Store {
    pub fn publish(&mut self, now: u64, from: IpAddr, topic: &str, text: String) -> Result<Message, Refusal> {
        if text.len() > MAX_BYTES {
            return Err(Refusal::TooLarge);
        }
        let (left, at) = self.visitors.get(&from).copied().unwrap_or((BURST, now));
        let left = (left + now.saturating_sub(at) as f64 * PER_SECOND).min(BURST);
        if left < 1.0 {
            return Err(Refusal::TooMany);
        }
        self.count += 1;
        let message = Message { id: format!("m{now}-{}", self.count), time: now, event: "message", message: text };
        let place = self.topic(now, topic)?;
        place.messages.push_back(message.clone());
        if place.messages.len() > PER_TOPIC {
            place.messages.pop_front();
        }
        let _ = place.live.send(message.clone()); // nobody listening is fine
        self.visitors.insert(from, (left - 1.0, now));
        Ok(message)
    }

    fn topic(&mut self, now: u64, name: &str) -> Result<&mut Topic, Refusal> {
        if !valid(name) {
            return Err(Refusal::BadTopic);
        }
        if self.topics.len() >= TOPICS && !self.topics.contains_key(name) {
            return Err(Refusal::Full);
        }
        let new = || Topic { messages: VecDeque::new(), live: broadcast::channel(PER_TOPIC).0, used: now };
        let topic = self.topics.entry(name.into()).or_insert_with(new);
        topic.used = now;
        Ok(topic)
    }

    /// Messages after `since` (an id, a time or "all"), and those to come.
    pub fn follow(&mut self, now: u64, topic: &str, since: &str) -> Result<(Vec<Message>, broadcast::Receiver<Message>), Refusal> {
        let topic = self.topic(now, topic)?;
        let waiting = topic.messages.iter().cloned();
        let missed = if let Ok(time) = since.parse::<u64>() {
            waiting.filter(|m| m.time >= time).collect()
        } else if let Some(at) = topic.messages.iter().position(|m| m.id == since) {
            waiting.skip(at + 1).collect()
        } else {
            waiting.collect()
        };
        Ok((missed, topic.live.subscribe()))
    }

    pub fn clean(&mut self, now: u64) {
        let old = |at: u64| now.saturating_sub(at) > KEEP_SECONDS;
        self.topics.retain(|_, topic| {
            topic.messages.retain(|m| !old(m.time));
            topic.live.receiver_count() > 0 || !topic.messages.is_empty() || !old(topic.used)
        });
        self.visitors.retain(|_, (_, at)| now.saturating_sub(*at) as f64 * PER_SECOND < BURST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "nv00112233445566778899aabbccddeeff";
    const ME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(1, 2, 3, 4));

    fn texts(messages: &[Message]) -> Vec<&str> {
        messages.iter().map(|m| m.message.as_str()).collect()
    }

    #[test]
    fn accepts_only_secret_looking_topics() {
        assert!(valid(A));
        for bad in ["", "nv", "alerts", &A[..33], &A.to_uppercase(), &format!("{A}0")] {
            assert!(!valid(bad), "{bad}");
        }
        assert_eq!(Store::default().publish(0, ME, "alerts", "x".into()), Err(Refusal::BadTopic));
        assert_eq!(Store::default().follow(0, "alerts", "all").err(), Some(Refusal::BadTopic));
    }

    #[tokio::test]
    async fn delivers_now_and_later() {
        let mut s = Store::default();
        let first = s.publish(10, ME, A, "one".into()).unwrap();
        s.publish(20, ME, A, "two".into()).unwrap();
        assert_eq!(texts(&s.follow(20, A, "all").unwrap().0), ["one", "two"]);
        assert_eq!(texts(&s.follow(20, A, &first.id).unwrap().0), ["two"]);
        assert_eq!(texts(&s.follow(20, A, "15").unwrap().0), ["two"]);
        // after a restart the id is unknown: better twice than never
        assert_eq!(texts(&s.follow(20, A, "Nunknown").unwrap().0), ["one", "two"]);
        let (_, mut live) = s.follow(20, A, "20").unwrap();
        s.publish(30, ME, A, "three".into()).unwrap();
        assert_eq!(live.recv().await.unwrap().message, "three");
    }

    #[test]
    fn topics_do_not_mix() {
        let mut s = Store::default();
        s.publish(1, ME, A, "one".into()).unwrap();
        assert!(s.follow(1, &A.replace('f', "0"), "all").unwrap().0.is_empty());
    }

    #[test]
    fn limits_size_and_pace() {
        let mut s = Store::default();
        assert_eq!(s.publish(0, ME, A, "x".repeat(MAX_BYTES + 1)), Err(Refusal::TooLarge));
        for _ in 0..40 {
            s.publish(0, ME, A, "x".into()).unwrap();
        }
        assert_eq!(s.publish(0, ME, A, "x".into()), Err(Refusal::TooMany));
        assert!(s.publish(0, IpAddr::from([9, 9, 9, 9]), A, "x".into()).is_ok());
        assert!(s.publish(5, ME, A, "x".into()).is_ok());
        assert_eq!(s.publish(5, ME, A, "x".into()), Err(Refusal::TooMany));
    }

    #[test]
    fn forgets_with_time_and_keeps_a_few() {
        let mut s = Store::default();
        for i in 0..100 {
            s.publish(i * 5, ME, A, i.to_string()).unwrap();
        }
        assert_eq!(s.follow(500, A, "all").unwrap().0.len(), PER_TOPIC);
        s.clean(500 + KEEP_SECONDS + 1);
        assert!(s.topics.is_empty() && s.visitors.is_empty());
    }

    #[test]
    fn a_followed_topic_survives_cleaning() {
        let mut s = Store::default();
        let (_, _live) = s.follow(0, A, "all").unwrap();
        s.clean(10 * KEEP_SECONDS);
        assert_eq!(s.topics.len(), 1);
    }
}
