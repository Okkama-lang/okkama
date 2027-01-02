//! Where a program that agreed to be debugged is found (#1877): a Unix socket, `PID.sock`, in a directory that only its user may enter.
//!
//! No network has anything to do with it. Each side asks the system who is at the other end and speaks to its own user only. The
//! program says first, on one line, which it is; a list of the programs is made of these lines. Then the Debug Adapter Protocol is
//! spoken, by one client at a time: one that only looked at the line is none.

use super::Event;
use super::wire::{self, Client, Request};
use serde_json::{Value, json};
use sparrow_core::peer::{peer_user, user};
use std::ffi::OsString;
use std::fs::{DirBuilder, remove_file, symlink_metadata};
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

/// How long a client may leave the program waiting with what it is told and with its first request, and a program a client that asks which it is.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the next client waits for the one before it to be gone.
const LEAVING: Duration = Duration::from_millis(500);
/// The longest line a program says of itself.
const LINE: u64 = 16 << 10;

/// The program's end.
#[derive(Debug)]
pub struct Endpoint {
    path: PathBuf,
    /// There is a client.
    taken: Arc<AtomicBool>,
}

impl Endpoint {
    /// From now on clients of `program` come as [`Event::Joined`], their requests after it, and [`Event::Closed`] at the end of each.
    pub fn open(program: &str, events: &SyncSender<Event>) -> Result<Self, String> {
        let mut refused = String::new();
        let directory = places(std::env::var_os("XDG_RUNTIME_DIR"), &std::env::temp_dir()).into_iter().find(|place| {
            make(place).and_then(|()| own(place)).map_err(|why| refused = format!("{}: {why}", place.display())).is_ok()
        }).ok_or(refused)?;
        clear(&directory);
        let path = directory.join(format!("{}.sock", std::process::id()));
        // It gets its name when it listens: until then it would look like one whose program is gone. The name may be there already, and so may
        // the other one: of a process that had this number before.
        let unnamed = directory.join(format!("{}.new", std::process::id()));
        let _ = remove_file(&unnamed);
        let listener = UnixListener::bind(&unnamed).and_then(|listener| std::fs::rename(&unnamed, &path).map(|()| listener));
        let listener = listener.map_err(|error| format!("{}: {error}", path.display()))?;
        let taken = Arc::new(AtomicBool::new(false));
        let line = format!("{}\n", json!({ "okkama": okkama_build_info::VERSION, "process": std::process::id(), "program": program }));
        let (events, busy) = (events.clone(), taken.clone());
        let listening = std::thread::Builder::new().name("okkama-endpoint".into()).spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else {
                    // The process has no file left, for the moment.
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                if peer_user(&stream).ok() == Some(user()) {
                    let (line, events, busy) = (line.clone(), events.clone(), busy.clone());
                    let _ = std::thread::Builder::new().name("okkama-client".into()).spawn(move || meet(stream, &line, &events, &busy));
                }
            }
        });
        listening.map_err(|error| error.to_string())?;
        Ok(Self { path, taken })
    }

    /// The client has gone, and another may come.
    pub fn free(&self) {
        self.taken.store(false, Ordering::Release);
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = remove_file(&self.path);
    }
}

/// Serve one that has connected until it goes.
fn meet(stream: UnixStream, line: &str, events: &SyncSender<Event>, taken: &AtomicBool) {
    let Ok(requests) = stream.try_clone() else { return };
    let mut peer = Peer(stream);
    if peer.0.set_write_timeout(Some(PATIENCE)).is_err() || peer.0.set_read_timeout(Some(PATIENCE)).is_err() || peer.write_all(line.as_bytes()).is_err() {
        return;
    }
    let mut requests = BufReader::new(requests);
    let Ok(Some(Some(first))) = wire::read(&mut requests).map(|message| message.map(Request::of)) else { return };
    // From now on it may be silent: whoever debugs thinks.
    if peer.0.set_read_timeout(None).is_err() {
        return;
    }
    let mut client = Client::new(peer);
    // One that has just left may be on its way out still: an editor attaches again at once.
    let begun = Instant::now();
    while taken.swap(true, Ordering::AcqRel) {
        if begun.elapsed() < LEAVING {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        return client.refuse(&first, "Another debugger is attached to this program.");
    }
    let mut next = Some(Event::Joined(client));
    let mut request = Some(first);
    loop {
        let last = matches!(next, Some(Event::Closed(_)));
        if next.take().is_some_and(|event| events.send(event).is_err()) || last {
            return;
        }
        next = match request.take() {
            Some(request) => Some(Event::Request(request)),
            None => match wire::read(&mut requests) {
                Ok(Some(message)) => Request::of(message).map(Event::Request),
                Ok(None) => Some(Event::Closed(None)),
                Err(why) => Some(Event::Closed(Some(why))),
            },
        };
    }
}

/// An end that is shut when nobody writes to it any more, and when the other does not read: who reads the same connection hears of it.
struct Peer(UnixStream);

impl Write for Peer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.0.write(bytes);
        if written.as_ref().is_err_and(|error| error.kind() != ErrorKind::Interrupted) {
            let _ = self.0.shutdown(Shutdown::Both);
        }
        written
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

/// A program that waits for a debugger.
#[derive(Debug)]
pub struct Found {
    pub process: u32,
    pub program: String,
    pub stream: BufReader<UnixStream>,
}

/// The programs of this user that can be debugged, by their numbers.
pub fn all() -> Vec<Found> {
    let mut found: Vec<Found> = reached().filter_map(hear).collect();
    found.sort_by_key(|program| program.process);
    found
}

/// The program with this number, or the only one.
pub fn find(process: Option<u32>) -> Result<Found, String> {
    if let Some(process) = process {
        // Another that is suspended and says nothing is not waited for.
        return reached().find(|(number, _)| *number == process).and_then(hear).ok_or_else(|| format!("No process {process} of yours can be debugged: `okkama debug --listen FILE` starts one that can."));
    }
    let mut found = all();
    match found.len() {
        0 => Err("No program of yours can be debugged now: `okkama debug --listen FILE` starts one that can.".to_string()),
        1 => Ok(found.remove(0)),
        _ => Err(format!("Several programs can be debugged, name the process of one: {}", found.iter().map(|program| format!("{} {}", program.process, program.program)).collect::<Vec<_>>().join(", "))),
    }
}

/// A connection to each of them.
fn reached() -> impl Iterator<Item = (u32, UnixStream)> {
    let places = places(std::env::var_os("XDG_RUNTIME_DIR"), &std::env::temp_dir());
    places.into_iter().filter(|place| own(place).is_ok()).flat_map(|place| clear(&place))
}

/// What the program at the other end says it is.
fn hear((process, stream): (u32, UnixStream)) -> Option<Found> {
    stream.set_read_timeout(Some(PATIENCE)).ok()?;
    let (mut stream, mut line) = (BufReader::new(stream), String::new());
    stream.by_ref().take(LINE).read_line(&mut line).ok()?;
    let said: Value = serde_json::from_str(&line).ok()?;
    stream.get_ref().set_read_timeout(None).ok()?;
    Some(Found { process, program: said["program"].as_str()?.to_string(), stream })
}

/// Connections to the programs that listen in `directory`. The socket of one that was killed is removed.
fn clear(directory: &Path) -> Vec<(u32, UnixStream)> {
    let mut found = Vec::new();
    for entry in directory.read_dir().into_iter().flatten().flatten() {
        let path = entry.path();
        let number = path.file_name().and_then(|name| name.to_str()?.strip_suffix(".sock")?.parse().ok());
        let Some(process) = number else { continue };
        match UnixStream::connect(&path) {
            Ok(stream) if peer_user(&stream).ok() == Some(user()) => found.push((process, stream)),
            Err(error) if error.kind() == ErrorKind::ConnectionRefused && symlink_metadata(&path).is_ok_and(|found| found.file_type().is_socket()) => {
                let _ = remove_file(&path);
            }
            _ => {}
        }
    }
    found
}

/// Where the sockets may be, the first that can be used is taken: a session's own directory, which not every shell of a user knows, and
/// one among the temporary files. A client looks in both.
fn places(runtime: Option<OsString>, temporary: &Path) -> Vec<PathBuf> {
    let runtime = runtime.map(PathBuf::from).filter(|runtime| runtime.is_absolute());
    runtime.map(|runtime| runtime.join("okkama-debug")).into_iter().chain([temporary.join(format!("okkama-debug-{}", user()))]).collect()
}

fn make(directory: &Path) -> Result<(), String> {
    match DirBuilder::new().mode(0o700).create(directory) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// Whether nobody else can have put anything into `directory`, or can come to what is in it.
fn own(directory: &Path) -> Result<(), String> {
    // Not where a link leads: who made the link could lead it elsewhere later.
    let found = symlink_metadata(directory).map_err(|error| error.to_string())?;
    if !found.is_dir() {
        return Err("it is not a directory".to_string());
    }
    if found.uid() != user() {
        return Err("it belongs to another user".to_string());
    }
    if found.mode() & 0o077 != 0 {
        return Err("other users may enter it: its mode must be 700".to_string());
    }
    // Who may rename what it lies in can put another in its place.
    let real = directory.canonicalize().map_err(|error| error.to_string())?;
    for above in real.ancestors().skip(1) {
        let found = symlink_metadata(above).map_err(|error| error.to_string())?;
        if ![0, user()].contains(&found.uid()) || found.mode() & 0o022 != 0 && found.mode() & 0o1000 == 0 {
            return Err(format!("other users may change what is in {}", above.display()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{make, own, places};
    use std::fs::{Permissions, create_dir, set_permissions, write};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    #[test]
    fn a_directory_that_others_can_touch_is_refused() {
        let root = std::env::temp_dir().join(format!("okkama-endpoint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        make(&root).unwrap();
        let (good, open, link, file) = (root.join("good"), root.join("open"), root.join("link"), root.join("file"));
        make(&good).unwrap();
        make(&good).unwrap();
        assert_eq!(own(&good), Ok(()));
        create_dir(&open).unwrap();
        for mode in [0o710, 0o701, 0o777] {
            set_permissions(&open, Permissions::from_mode(mode)).unwrap();
            // It is not put right either: what is in it may be somebody else's.
            make(&open).unwrap();
            assert!(own(&open).unwrap_err().contains("mode must be 700"));
        }
        symlink(&good, &link).unwrap();
        write(&file, "").unwrap();
        for other in [&link, &file] {
            make(other).unwrap();
            assert!(own(other).unwrap_err().contains("not a directory"), "{}", other.display());
        }
        assert!(make(&root.join("no/where")).is_err());
        // The directory above it: only one that keeps to each user what is theirs may be written by others, as /tmp is.
        let (above, below) = (root.join("above"), root.join("above/below"));
        create_dir(&above).unwrap();
        make(&below).unwrap();
        for (mode, good) in [(0o755, true), (0o775, false), (0o757, false), (0o1777, true)] {
            set_permissions(&above, Permissions::from_mode(mode)).unwrap();
            assert_eq!(own(&below).is_ok(), good, "{mode:o}");
        }
        // The root of the files is the administrator's.
        if sparrow_core::peer::user() != 0 {
            assert!(own(Path::new("/")).unwrap_err().contains("another user"));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_session_directory_comes_first() {
        let own = format!("/tmp/okkama-debug-{}", sparrow_core::peer::user());
        assert_eq!(places(None, Path::new("/tmp")), [PathBuf::from(&own)]);
        assert_eq!(places(Some("here".into()), Path::new("/tmp")), [PathBuf::from(&own)]);
        assert_eq!(places(Some("/run/user/7".into()), Path::new("/tmp")), [PathBuf::from("/run/user/7/okkama-debug"), PathBuf::from(&own)]);
    }
}
