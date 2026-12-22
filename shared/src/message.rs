//! What travels between the laptop and the phone, once opened.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// How long a mode stays on.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum KeepFor {
    OneHour,
    TwoHours,
    UntilOff,
}

pub const MAX_AGE_MS: u64 = 2 * 60 * 1000;

#[derive(Serialize, Deserialize, Debug)]
pub struct Envelope<T> {
    pub id: String,
    /// Milliseconds since 1970, by the sender's clock.
    pub at: u64,
    pub body: T,
}

/// The complete list of what a phone may ask for.
#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    Hello { device: String, name: String },
    Status,
    End { pid: u32, start_time: u64 },
    SetScreen { keep: Option<KeepFor> },
    SetLid { keep: Option<KeepFor> },
    Suspend,
    Unpair,
}

#[derive(PartialEq, Debug)]
pub enum Reject {
    TooOld,
    Repeated,
}

/// Refuses anything recorded and sent again later.
pub struct Inbox {
    opened_at: u64,
    seen: HashMap<String, u64>,
}

impl Inbox {
    pub fn new(now: u64) -> Self {
        Self { opened_at: now, seen: HashMap::new() }
    }

    pub fn accept(&mut self, now: u64, id: &str, at: u64) -> Result<(), Reject> {
        if at < self.opened_at || now.abs_diff(at) > MAX_AGE_MS {
            return Err(Reject::TooOld);
        }
        self.seen.retain(|_, seen_at| now.abs_diff(*seen_at) <= MAX_AGE_MS);
        match self.seen.insert(id.into(), at) {
            Some(_) => Err(Reject::Repeated),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000_000;

    #[test]
    fn accepts_a_message_only_once() {
        let mut inbox = Inbox::new(T);
        assert_eq!(inbox.accept(T + 10, "a", T + 5), Ok(()));
        assert_eq!(inbox.accept(T + 20, "a", T + 5), Err(Reject::Repeated));
        assert_eq!(inbox.accept(T + 20, "b", T + 5), Ok(()));
    }

    #[test]
    fn refuses_old_and_future_messages() {
        let mut inbox = Inbox::new(T);
        let now = T + 10 * MAX_AGE_MS;
        assert_eq!(inbox.accept(now, "a", now - MAX_AGE_MS), Ok(()));
        assert_eq!(inbox.accept(now, "b", now - MAX_AGE_MS - 1), Err(Reject::TooOld));
        assert_eq!(inbox.accept(now, "c", now + MAX_AGE_MS + 1), Err(Reject::TooOld));
    }

    /// After a restart the list of seen messages is gone.
    #[test]
    fn refuses_messages_from_before_it_opened() {
        assert_eq!(Inbox::new(T).accept(T + 10, "a", T - 1), Err(Reject::TooOld));
    }

    #[test]
    fn forgets_ids_that_are_too_old_to_come_back() {
        let mut inbox = Inbox::new(T);
        for i in 0..100 {
            let now = T + i * MAX_AGE_MS;
            inbox.accept(now, &i.to_string(), now).unwrap();
        }
        assert!(inbox.seen.len() < 5);
    }

    #[test]
    fn understands_the_phone() {
        let parse = |text| serde_json::from_str::<Command>(text);
        assert_eq!(parse(r#"{"do":"status"}"#).unwrap(), Command::Status);
        assert_eq!(parse(r#"{"do":"end","pid":7,"start_time":9}"#).unwrap(), Command::End { pid: 7, start_time: 9 });
        assert_eq!(parse(r#"{"do":"set_lid","keep":"TwoHours"}"#).unwrap(), Command::SetLid { keep: Some(KeepFor::TwoHours) });
        assert_eq!(parse(r#"{"do":"set_screen","keep":null}"#).unwrap(), Command::SetScreen { keep: None });
        assert!(parse(r#"{"do":"run","command":"calc"}"#).is_err());
    }
}
