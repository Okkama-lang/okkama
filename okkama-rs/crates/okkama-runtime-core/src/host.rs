//! Состояние хоста для providers: текущий каталог
//! программы виртуальный (процесс не меняет свой cwd; каталог worker'а
//! ставится в копию, от неё разрешаются относительные пути natives; своего
//! `chdir` у программ нет с #1022), окружение — копия,
//! которую получают дочерние процессы; переносимые коды отказов ввода-вывода.
//! Состояние принадлежит сессии запуска ([`Session`]), а не потоку.
#![allow(unsafe_code)]
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Начальное состояние хоста запуска: текущий каталог и окружение, которые
/// программа видит при старте.
#[derive(Clone, Debug)]
pub struct Context {
    pub cwd: PathBuf,
    pub environment: BTreeMap<String, String>,
}

impl Context {
    /// Снимок процесса: его текущий каталог и окружение плюс переменные
    /// запускающего ([`default_environment`]), которых у процесса нет, и те, что он задал сам ([`set_environment`]).
    /// A variable whose name or value is not UTF-8 is left out (#1467): a program's environment is text, and
    /// such a variable must not panic the process (`std::env::vars` does). A switch the runtime reads keeps its
    /// own error naming it (`env_switch`, #1205).
    pub fn process() -> Self {
        let mut environment = utf8_environment(std::env::vars_os());
        if let Ok(defaults) = DEFAULTS.lock() {
            for (name, value) in defaults.iter() {
                environment.entry(name.clone()).or_insert_with(|| value.clone());
            }
        }
        if let Ok(given) = GIVEN.lock() {
            for (name, value) in given.iter() {
                match value {
                    Some(value) => environment.insert(name.clone(), value.clone()),
                    None => environment.remove(name),
                };
            }
        }
        Self { cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")), environment }
    }

    /// Без переменной `name` (служебные метки запускающего).
    pub fn without(mut self, name: &str) -> Self {
        self.environment.remove(name);
        self
    }
}

/// The variables of `vars` whose name and value are both UTF-8 (#1467).
fn utf8_environment(vars: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>) -> BTreeMap<String, String> {
    vars.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))).collect()
}

type State = Context;

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Переменные, которые запускающий добавляет в окружение программы, если их
/// нет у процесса (включая `OKKAMA_ICU_LIBDIR` от `okkama run`).
static DEFAULTS: std::sync::Mutex<BTreeMap<String, String>> = std::sync::Mutex::new(BTreeMap::new());

pub fn default_environment(name: &str, value: &str) {
    if let Ok(mut defaults) = DEFAULTS.lock() {
        defaults.insert(name.into(), value.into());
    }
}

/// What a launcher set for the program itself, `None` a variable taken away (#1870).
static GIVEN: std::sync::Mutex<BTreeMap<String, Option<String>>> = std::sync::Mutex::new(BTreeMap::new());

/// The program sees `name` with this value, or without one, whatever the process has. What the process reads for itself
/// stays as it was.
pub fn set_environment(name: &str, value: Option<&str>) {
    if let Ok(mut given) = GIVEN.lock() {
        given.insert(name.into(), value.map(Into::into));
    }
}

/// Сессия хоста одного запуска (#40): пока она жива, natives потока видят её
/// каталог и окружение; смена каталога в ней (каталог worker'а) остаётся в
/// ней и исчезает вместе с ней, а прежнее состояние потока возвращается.
/// Процесс не меняется никогда. Каждая точка входа движка открывает сессию,
/// поэтому второй запуск в том же потоке не наследует состояние первого.
#[derive(Debug)]
pub struct Session {
    previous: Option<State>,
    /// Сессия принадлежит потоку, в котором открыта.
    _thread: std::marker::PhantomData<*const ()>,
}

/// Открыть сессию с начальным состоянием `context`.
pub fn enter(context: Context) -> Session {
    let previous = STATE.with(|state| state.borrow_mut().replace(context));
    Session { previous, _thread: std::marker::PhantomData }
}

/// Открыть сессию со снимком процесса ([`Context::process`]).
pub fn session() -> Session {
    enter(Context::process())
}

impl Drop for Session {
    fn drop(&mut self) {
        let previous = self.previous.take();
        STATE.with(|state| *state.borrow_mut() = previous);
    }
}

/// Вне сессии (REPL, прямые вызовы natives) состояние потока создаётся
/// снимком процесса при первом обращении.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        f(state.get_or_insert_with(Context::process))
    })
}

/// Абсолютный текущий каталог программы.
pub fn cwd() -> PathBuf {
    with(|state| state.cwd.clone())
}

pub fn set_cwd(path: PathBuf) {
    with(|state| state.cwd = path);
}

/// Путь хоста: относительный — от текущего каталога программы.
pub fn path(text: &str) -> PathBuf {
    with(|state| state.cwd.join(text))
}

pub fn environment() -> BTreeMap<String, String> {
    with(|state| state.environment.clone())
}

/// Переносимый код отказа (`portable_code_for_errno`).
pub fn code(error: &std::io::Error) -> &'static str {
    use std::io::ErrorKind::*;
    match error.kind() {
        NotFound => return "not_found",
        PermissionDenied => return "permission_denied",
        AlreadyExists => return "already_exists",
        DirectoryNotEmpty => return "not_empty",
        NotADirectory | IsADirectory | InvalidInput | InvalidFilename => return "invalid_input",
        CrossesDevices | Unsupported => return "unsupported",
        StorageFull | OutOfMemory | QuotaExceeded => return "resource_exhausted",
        BrokenPipe => return "broken_pipe",
        Interrupted => return "interrupted",
        WouldBlock => return "would_block",
        ReadOnlyFilesystem => return "permission_denied",
        _ => {}
    }
    let text = error.to_string().to_lowercase();
    if text.contains("no such file") {
        "not_found"
    } else if text.contains("permission denied") || text.contains("not permitted") || text.contains("read-only file system") {
        "permission_denied"
    } else if text.contains("file exists") {
        "already_exists"
    } else if text.contains("not empty") {
        "not_empty"
    } else if ["is a directory", "not a directory", "invalid argument", "too many levels", "name too long", "bad file descriptor"]
        .iter()
        .any(|needle| text.contains(needle))
    {
        "invalid_input"
    } else if text.contains("cross-device") || text.contains("not supported") {
        "unsupported"
    } else if ["no space", "too many open files", "quota", "cannot allocate"]
        .iter()
        .any(|needle| text.contains(needle))
    {
        "resource_exhausted"
    } else if text.contains("broken pipe") {
        "broken_pipe"
    } else if text.contains("interrupted") {
        "interrupted"
    } else if text.contains("resource temporarily unavailable") || text.contains("would block") {
        "would_block"
    } else {
        "unexpected"
    }
}

/// Текст `strerror` ошибки файловой системы.
pub fn strerror(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rfind(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// Код и текст ошибки, как `_errno` Perl.
pub fn reason(error: &std::io::Error) -> (&'static str, String) {
    let code = code(error);
    let text = match code {
        "not_found" => "No such file or directory".to_string(),
        "permission_denied" => "Permission denied".to_string(),
        "already_exists" => "File exists".to_string(),
        "not_empty" => "Directory not empty".to_string(),
        _ => strerror(error),
    };
    (code, text)
}

/// `access(path, R_OK)`: путь доступен для чтения.
pub fn readable(path: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(text) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: строка с завершающим нулём живёт до конца вызова.
    unsafe { libc::access(text.as_ptr(), libc::R_OK) == 0 }
}

/// Сигнал процессу-потомку.
pub fn signal(pid: u32, number: i32) -> bool {
    // SAFETY: kill(2) по идентификатору потомка.
    unsafe { libc::kill(pid as i32, number) == 0 }
}

/// SIGKILL группе процессов потомка, который её возглавляет (#359).
pub fn kill_group(pid: u32) -> bool {
    // SAFETY: kill(2) с отрицательным pid — группе процессов `pid`.
    unsafe { libc::kill(-(pid as i32), libc::SIGKILL) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1467: a variable whose name or value is not UTF-8 is left out of a program's environment, never a panic;
    /// the others stay, empty values included.
    #[cfg(unix)]
    #[test]
    fn a_variable_that_is_not_utf8_is_left_out() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let vars = vec![
            (OsString::from("PLAIN"), OsString::from("text")),
            (OsString::from("BAD_VALUE"), OsString::from_vec(vec![0xff])),
            (OsString::from_vec(b"BAD\xffNAME".to_vec()), OsString::from("x")),
            (OsString::from("EMPTY"), OsString::new()),
        ];
        assert_eq!(
            utf8_environment(vars.into_iter()),
            BTreeMap::from([("EMPTY".to_string(), String::new()), ("PLAIN".to_string(), "text".to_string())])
        );
    }

    fn context(cwd: &str, variable: &str) -> Context {
        Context { cwd: cwd.into(), environment: BTreeMap::from([(variable.to_string(), "1".to_string())]) }
    }

    #[test]
    fn runs_in_one_thread_do_not_share_state() {
        {
            let _first = enter(context("/first", "FIRST"));
            set_cwd("/elsewhere".into());
            assert_eq!(path("file"), PathBuf::from("/elsewhere/file"));
        }
        let _second = enter(context("/second", "SECOND"));
        assert_eq!(cwd(), PathBuf::from("/second"));
        assert_eq!(environment().keys().collect::<Vec<_>>(), ["SECOND"]);
    }

    #[test]
    fn a_nested_session_restores_the_outer_one() {
        let _outer = enter(context("/outer", "OUTER"));
        {
            let _inner = enter(context("/inner", "INNER"));
            assert_eq!(environment().keys().collect::<Vec<_>>(), ["INNER"]);
        }
        assert_eq!(cwd(), PathBuf::from("/outer"));
        assert_eq!(environment()["OUTER"], "1");
    }

    #[test]
    fn a_session_never_changes_the_process() {
        let before = std::env::current_dir().unwrap();
        {
            let _session = session();
            set_cwd("/".into());
        }
        assert_eq!(std::env::current_dir().unwrap(), before);
    }
}

/// Pieces of one file read on the program's thread while the page cache holds
/// them (#121), so only a read that would wait for the disk goes to a worker.
/// Linux first asks `preadv2` with `RWF_NOWAIT`, which answers from the page
/// cache or refuses. Where the file system cannot tell (overlayfs, tmpfs) and
/// on other systems, `mincore` over a mapping of a window ahead of the read
/// says how far the file is cached; the range is kept, so pieces read in order
/// cost one check per window.
#[derive(Clone, Copy, Debug, Default)]
pub struct CachedRange {
    from: u64,
    through: u64,
}

/// How far ahead of a read one residency check looks.
const CACHE_WINDOW: u64 = 1 << 20;

impl CachedRange {
    /// The bytes of `file` from `offset`, at most `limit`, when the read needs
    /// no wait for the disk. `None`: the read would wait, or a check failed;
    /// the caller then reads on a worker thread, which also reports a failure.
    #[cfg(unix)]
    pub fn read(&mut self, file: &std::fs::File, offset: u64, limit: usize) -> Option<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        let end = offset.checked_add(limit as u64)?;
        let mut buffer = vec![0u8; limit];
        if !(self.from <= offset && end <= self.through) {
            #[cfg(target_os = "linux")]
            match read_nowait(file, &mut buffer, offset) {
                Ok(count) => {
                    buffer.truncate(count);
                    return Some(buffer);
                }
                Err(error) if error.raw_os_error() == Some(libc::EAGAIN) => return None,
                Err(_) => {}
            }
            let size = file.metadata().ok()?.len();
            let stop = end.max(offset.saturating_add(CACHE_WINDOW)).min(size);
            self.from = offset;
            self.through = if offset < stop { resident_through(file, offset, stop)? } else { offset };
            // Bytes past the end of the file need no disk.
            if end.min(size) > self.through {
                return None;
            }
        }
        let count = file.read_at(&mut buffer, offset).ok()?;
        buffer.truncate(count);
        Some(buffer)
    }

    #[cfg(not(unix))]
    pub fn read(&mut self, _file: &std::fs::File, _offset: u64, _limit: usize) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(target_os = "linux")]
fn read_nowait(file: &std::fs::File, buffer: &mut [u8], offset: u64) -> std::io::Result<usize> {
    use std::os::fd::AsRawFd;
    let offset = libc::off_t::try_from(offset).map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
    let piece = libc::iovec {
        iov_base: buffer.as_mut_ptr().cast(),
        iov_len: buffer.len(),
    };
    // The system call, not glibc's wrapper: the Linux packages are linked
    // against glibc 2.17, which has no preadv2 (2.26; #545). Kernels before
    // 4.6 answer ENOSYS, and the caller then checks the page cache instead.
    // On 64-bit targets the offset is the low half and the high half is 0.
    // SAFETY: one iovec over a live buffer; the descriptor is borrowed for the call.
    let count = unsafe {
        libc::syscall(libc::SYS_preadv2, file.as_raw_fd(), &piece as *const libc::iovec, 1, offset, 0, libc::RWF_NOWAIT)
    };
    usize::try_from(count).map_err(|_| std::io::Error::last_os_error())
}

/// Up to where the page cache holds `file` from `start` (below `stop`, which
/// is within the file): `mincore` over a read-only shared mapping of the
/// range, unmapped at once. `None` when the check itself failed.
#[cfg(unix)]
fn resident_through(file: &std::fs::File, start: u64, stop: u64) -> Option<u64> {
    use std::os::fd::AsRawFd;
    static PAGE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let page = *PAGE.get_or_init(|| {
        // SAFETY: sysconf has no preconditions.
        let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        u64::try_from(size).ok().filter(|size| *size > 0).unwrap_or(4096)
    });
    let first = start - start % page;
    let length = usize::try_from(stop - first).ok()?;
    let at = libc::off_t::try_from(first).ok()?;
    let mut residency = vec![0u8; length.div_ceil(page as usize)];
    // SAFETY: a fresh read-only mapping of `length` bytes that only mincore
    // looks at; mincore writes one byte per page into `residency`, which has
    // a byte for every page; the mapping is removed before return.
    let answered = unsafe {
        let address = libc::mmap(
            std::ptr::null_mut(),
            length,
            libc::PROT_READ,
            libc::MAP_SHARED,
            file.as_raw_fd(),
            at,
        );
        if address == libc::MAP_FAILED {
            return None;
        }
        let answered = libc::mincore(address as _, length, residency.as_mut_ptr() as _) == 0;
        libc::munmap(address, length);
        answered
    };
    if !answered {
        return None;
    }
    let cached = residency.iter().take_while(|state| *state & 1 == 1).count() as u64;
    Some((first + cached * page).min(stop))
}

#[cfg(all(test, target_os = "linux"))]
mod cached_range_tests {
    use super::{CachedRange, resident_through};
    use std::os::fd::AsRawFd;

    #[test]
    fn cached_pieces_are_read_at_once_and_evicted_ones_are_refused() {
        let directory = std::env::temp_dir().join(format!("okkama-cached-range-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("scratch directory");
        let path = directory.join("pieces.bin");
        std::fs::write(&path, vec![7u8; 256 * 1024]).expect("written file");
        let file = std::fs::File::open(&path).expect("opened file");
        let mut range = CachedRange::default();
        assert_eq!(range.read(&file, 0, 65536).map(|piece| piece.len()), Some(65536));
        assert_eq!(range.read(&file, 3 * 65536, 65536).map(|piece| piece.len()), Some(65536));
        assert_eq!(range.read(&file, 300_000, 16).map(|piece| piece.len()), Some(0));
        file.sync_all().expect("synced file");
        // SAFETY: advice over the whole of an open descriptor.
        unsafe {
            libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
        }
        // tmpfs keeps its pages whatever the advice: nothing to refuse there.
        if resident_through(&file, 0, 256 * 1024) == Some(256 * 1024) {
            eprintln!("skipped: the file system keeps the pages");
        } else {
            assert_eq!(CachedRange::default().read(&file, 0, 65536), None);
        }
        std::fs::remove_dir_all(&directory).expect("removed scratch");
    }
}
