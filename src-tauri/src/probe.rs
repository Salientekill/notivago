//! Asks a source that may hang without ever hanging the caller.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

pub struct Probe<T> {
    ask: Sender<()>,
    answers: Receiver<T>,
    waiting: bool,
}

impl<T: Send + 'static> Probe<T> {
    /// `open` and the reader it returns only ever run on the probe's thread.
    pub fn new<R: FnMut() -> T>(open: impl FnOnce() -> R + Send + 'static) -> Self {
        let (ask, asked) = channel();
        let (answer, answers) = channel();
        std::thread::spawn(move || {
            let mut read = open();
            while asked.recv().is_ok() && answer.send(read()).is_ok() {}
        });
        Self { ask, answers, waiting: false }
    }

    /// `None` when there is no answer in time. At most one question is open,
    /// so a stuck source is not flooded and recovers by itself.
    pub fn read(&mut self, timeout: Duration) -> Option<T> {
        if !self.waiting {
            self.ask.send(()).ok()?;
            self.waiting = true;
        }
        let answer = self.answers.recv_timeout(timeout).ok()?;
        self.waiting = false;
        Some(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const SHORT: Duration = Duration::from_millis(50);
    const LONG: Duration = Duration::from_secs(5);

    #[test]
    fn answers_each_question() {
        let mut n = 0;
        let mut probe = Probe::new(move || move || {
            n += 1;
            n
        });
        assert_eq!(probe.read(LONG), Some(1));
        assert_eq!(probe.read(LONG), Some(2));
    }

    #[test]
    fn a_stuck_source_does_not_block_and_can_recover() {
        let (release, stuck) = channel::<()>();
        let mut probe = Probe::new(move || move || {
            let _ = stuck.recv();
            7
        });
        let start = Instant::now();
        assert_eq!(probe.read(SHORT), None);
        assert_eq!(probe.read(SHORT), None);
        assert!(start.elapsed() < LONG);
        release.send(()).unwrap();
        assert_eq!(probe.read(LONG), Some(7));
    }
}
