use crate::{Transport, hex};
use std::collections::VecDeque;
use std::io;
use std::time::Duration;

/// One exchange with a device, in the order it happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Write(Vec<u8>),
    Read(Vec<u8>),
    SetFeature(Vec<u8>),
    GetFeature { id: u8, len: usize, reply: Vec<u8> },
}

/// A stand-in device that replays a recording. Every report written must be the next one in the recording, reads
/// return the recorded input reports in order (and time out when the recording's next step is not a read), and
/// feature reads return what was recorded. A tool that sends anything else fails the test on the spot.
#[derive(Debug)]
pub struct Replay {
    events: VecDeque<Event>,
    done: usize,
}

impl Replay {
    pub fn new(events: impl IntoIterator<Item = Event>) -> Replay {
        Replay { events: events.into_iter().collect(), done: 0 }
    }

    /// The steps the tool never got to. A finished replay has none.
    pub fn remaining(&self) -> &VecDeque<Event> {
        &self.events
    }

    fn next(&mut self, what: &str, got: &str) -> Event {
        let Some(event) = self.events.pop_front() else {
            panic!("step {}: {what} {got}, but the recording has ended", self.done);
        };
        self.done += 1;
        event
    }
}

impl Transport for Replay {
    fn write(&mut self, report: &[u8]) -> io::Result<()> {
        match self.next("wrote", &hex(report)) {
            Event::Write(want) if want == report => Ok(()),
            other => panic!("step {}: wrote {} but the recording has {other:?}", self.done, hex(report)),
        }
    }

    fn read(&mut self, len: usize, _timeout: Duration) -> io::Result<Option<Vec<u8>>> {
        if !matches!(self.events.front(), Some(Event::Read(_))) {
            return Ok(None);
        }
        let Event::Read(mut reply) = self.next("read", "") else { unreachable!() };
        reply.truncate(len);
        Ok(Some(reply))
    }

    fn set_feature(&mut self, report: &[u8]) -> io::Result<()> {
        match self.next("set feature", &hex(report)) {
            Event::SetFeature(want) if want == report => Ok(()),
            other => panic!("step {}: set feature {} but the recording has {other:?}", self.done, hex(report)),
        }
    }

    fn get_feature(&mut self, id: u8, len: usize) -> io::Result<Vec<u8>> {
        match self.next("get feature", &format!("{id:#04x} ({len} bytes)")) {
            Event::GetFeature { id: want_id, len: want_len, reply } if want_id == id && want_len == len => Ok(reply),
            other => panic!("step {}: get feature {id:#04x} ({len} bytes) but the recording has {other:?}", self.done),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Event, Replay};
    use crate::Transport;
    use std::time::Duration;

    #[test]
    fn replays_in_order() {
        let mut device = Replay::new([
            Event::Write(vec![0, 0x23]),
            Event::Read(vec![0xaa, 0x55]),
            Event::SetFeature(vec![0x06, 1]),
            Event::GetFeature { id: 0x06, len: 4, reply: vec![0x06, 1, 2, 3] },
        ]);
        assert_eq!(device.read(64, Duration::ZERO).unwrap(), None);
        device.write(&[0, 0x23]).unwrap();
        assert_eq!(device.read(1, Duration::ZERO).unwrap(), Some(vec![0xaa]));
        assert_eq!(device.read(64, Duration::ZERO).unwrap(), None);
        device.set_feature(&[0x06, 1]).unwrap();
        assert_eq!(device.get_feature(0x06, 4).unwrap(), [0x06, 1, 2, 3]);
        assert!(device.remaining().is_empty());
    }

    #[test]
    #[should_panic(expected = "wrote 0024 but the recording has Write([0, 35])")]
    fn a_different_report_fails() {
        Replay::new([Event::Write(vec![0, 0x23])]).write(&[0, 0x24]).unwrap();
    }

    #[test]
    #[should_panic(expected = "the recording has ended")]
    fn an_extra_report_fails() {
        Replay::new([]).write(&[0]).unwrap();
    }
}
