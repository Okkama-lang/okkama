//! The program's standard streams, apart from the protocol's.
//!
//! The process was started with the client on its standard input and output. They move to descriptors nobody else knows, and
//! the program gets pipes in their place. So whatever writes to standard output, the program, a native library or a process
//! they start, its bytes come to the client as output and never among the messages.

use super::Event;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use nix::unistd::dup2;
use std::fs::File;
use std::io::{self, PipeReader, Read};
use std::os::fd::{AsFd, AsRawFd};
use std::path::Path;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, PoisonError};

/// How much [`Streams::drain`] takes of one stream: a pipe holds less, and another process may never stop writing.
const DRAINED: usize = 1 << 20;

#[derive(Debug)]
pub struct Streams {
    output: Stream,
    error: Stream,
}

#[derive(Debug)]
struct Stream {
    /// What the protocol calls it.
    category: &'static str,
    pipe: PipeReader,
    /// The beginning of a character whose end has not come. Who reads the pipe holds it until the bytes are in `events`.
    begun: Mutex<Vec<u8>>,
    events: SyncSender<Event>,
}

/// The client's requests, where its answers go, and the program's output, which comes as [`Event::Output`] from now on.
pub fn take(events: &SyncSender<Event>) -> io::Result<(File, File, Arc<Streams>)> {
    let requests = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let answers = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let stream = |category, descriptor| {
        let (pipe, end) = io::pipe()?;
        dup2(end.as_raw_fd(), descriptor)?;
        io::Result::Ok(Stream { category, pipe, begun: Mutex::default(), events: events.clone() })
    };
    let streams = Arc::new(Streams { output: stream("stdout", 1)?, error: stream("stderr", 2)? });
    input(Path::new("/dev/null"))?;
    for of in [|streams: &Streams| streams.output.follow(), |streams: &Streams| streams.error.follow()] {
        let streams = streams.clone();
        std::thread::Builder::new().name("okkama-output".into()).spawn(move || of(&streams))?;
    }
    Ok((requests, answers, streams))
}

/// The program reads its standard input from `file`.
pub fn input(file: &Path) -> io::Result<()> {
    dup2(File::open(file)?.as_raw_fd(), 0)?;
    Ok(())
}

impl Streams {
    /// All that was written up to now is in the events when this returns. `last`: nothing follows, and a character that has
    /// only begun is shown as it is.
    pub fn drain(&self, last: bool) {
        for stream in [&self.output, &self.error] {
            let mut begun = stream.begun.lock().unwrap_or_else(PoisonError::into_inner);
            let mut taken = 0;
            while taken < DRAINED && stream.has_more(PollTimeout::ZERO) {
                match stream.pass(&mut begun) {
                    0 => break,
                    some => taken += some,
                }
            }
            if last && !begun.is_empty() {
                stream.show(&std::mem::take(&mut *begun));
            }
        }
    }
}

impl Stream {
    fn follow(&self) {
        loop {
            self.has_more(PollTimeout::NONE);
            let mut begun = self.begun.lock().unwrap_or_else(PoisonError::into_inner);
            // `drain` may have been faster.
            if self.has_more(PollTimeout::ZERO) && self.pass(&mut begun) == 0 {
                return;
            }
        }
    }

    fn has_more(&self, limit: PollTimeout) -> bool {
        poll(&mut [PollFd::new(self.pipe.as_fd(), PollFlags::POLLIN)], limit).is_ok_and(|ready| ready > 0)
    }

    /// Pass on what the pipe has; the number of bytes.
    fn pass(&self, begun: &mut Vec<u8>) -> usize {
        let mut bytes = vec![0; 64 << 10];
        let count = loop {
            match (&self.pipe).read(&mut bytes) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                read => break read.unwrap_or(0),
            }
        };
        begun.extend_from_slice(&bytes[..count]);
        let rest = begun.split_off(begun.len() - unfinished(begun));
        self.show(&std::mem::replace(begun, rest));
        count
    }

    fn show(&self, bytes: &[u8]) {
        if !bytes.is_empty() {
            // Nobody listens once the client has left.
            let _ = self.events.send(Event::Output { category: self.category, text: String::from_utf8_lossy(bytes).into_owned() });
        }
    }
}

/// How many of the last bytes begin a character of UTF-8 and do not end it.
fn unfinished(bytes: &[u8]) -> usize {
    let last = bytes.iter().rev().take(3).position(|byte| byte & 0xC0 != 0x80).map(|at| at + 1);
    last.filter(|&from_end| {
        let length = match bytes[bytes.len() - from_end] {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => 1,
        };
        from_end < length
    }).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::unfinished;

    #[test]
    fn a_character_is_not_cut() {
        for (text, cut) in [("aж", 1), ("a€", 1), ("a€", 2), ("a😀", 1), ("a😀", 2), ("a😀", 3)] {
            let bytes = &text.as_bytes()[..text.len() - cut];
            assert_eq!(unfinished(bytes), bytes.len() - 1, "{text} without {cut}");
        }
        for whole in [b"".as_slice(), b"abc", "ж".as_bytes(), "😀".as_bytes(), b"\xff", b"\x80\x80\x80\x80", b"\xc3a"] {
            assert_eq!(unfinished(whole), 0, "{whole:?}");
        }
    }
}
