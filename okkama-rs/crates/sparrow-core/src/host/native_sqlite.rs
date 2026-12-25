//! `runtime/database` SQLite provider on rusqlite with bundled SQLite. Each
//! open connection has one worker thread to itself, which creates and
//! exclusively uses its Engine; a closed connection's worker parks in a pool
//! (`Pool`, #943) and serves the next connection with a fresh Engine. Requests
//! cross as owned Send data and replies return through Tokio oneshot channels
//! into native I/O Futures. Rows reach the program as DB cells
//! (Rust data), never as intermediate VM objects.
//!
//! The second unsafe boundary of the engine (after jit.rs): a cursor borrows its
//! statement, and the authorizer, BLOB and backup use the SQLite C API directly,
//! following the reference provider.
#![allow(unsafe_code)]

use crate::host::*;
use num_traits::ToPrimitive;
use okkama_runtime_abi::{Native, NativeFailure};
use rusqlite::ffi;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// A statement and its streaming rows are confined to the connection worker.
/// Rows must be dropped before the boxed statement, and the statement before
/// its connection. The field order below is also their destruction order.
struct LibraryStatement {
    rows: Option<rusqlite::Rows<'static>>,
    statement: aliasable::boxed::AliasableBox<LibraryPrepared<'static>>,
    _connection: Rc<rusqlite::Connection>,
}

enum LibraryPrepared<'a> {
    Plain(rusqlite::Statement<'a>),
    Cached(rusqlite::CachedStatement<'a>),
}
impl std::ops::Deref for LibraryPrepared<'static> {
    type Target = rusqlite::Statement<'static>;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Plain(v) => v,
            Self::Cached(v) => v,
        }
    }
}
impl std::ops::DerefMut for LibraryPrepared<'static> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Plain(v) => v,
            Self::Cached(v) => v,
        }
    }
}
impl LibraryStatement {
    fn new(
        connection: Rc<rusqlite::Connection>,
        sql: &str,
        cached: bool,
    ) -> rusqlite::Result<Self> {
        let statement = if cached {
            LibraryPrepared::Cached(connection.prepare_cached(sql)?)
        } else {
            LibraryPrepared::Plain(connection.prepare(sql)?)
        };
        // SAFETY: the connection is heap allocated and retained below. The
        // private wrapper never lets a statement escape that owner.
        let statement = unsafe {
            std::mem::transmute::<LibraryPrepared<'_>, LibraryPrepared<'static>>(statement)
        };
        Ok(Self {
            rows: None,
            statement: aliasable::boxed::AliasableBox::from_unique(Box::new(statement)),
            _connection: connection,
        })
    }
    /// The statement must have been prepared on this exact connection.
    unsafe fn from_statement(
        connection: Rc<rusqlite::Connection>,
        statement: rusqlite::Statement<'_>,
    ) -> Self {
        // SAFETY: caller guarantees the retained owner is the statement's
        // connection; the same drop/address invariants as new apply.
        let statement = unsafe {
            std::mem::transmute::<rusqlite::Statement<'_>, rusqlite::Statement<'static>>(statement)
        };
        Self {
            rows: None,
            statement: aliasable::boxed::AliasableBox::from_unique(Box::new(
                LibraryPrepared::Plain(statement),
            )),
            _connection: connection,
        }
    }
    fn metadata(&self) -> &rusqlite::Statement<'_> {
        self.rows
            .as_ref()
            .and_then(rusqlite::Rows::as_ref)
            .unwrap_or(&self.statement)
    }
    fn reset(&mut self) {
        self.rows.take();
        self.statement.clear_bindings();
    }
    fn start_rows(&mut self) {
        debug_assert!(self.rows.is_none());
        let rows = self.statement.raw_query();
        // SAFETY: the aliasable allocation has a stable address and moving the
        // cursor cannot retag it as unique. It is retained until after rows are
        // dropped, and is not mutably accessed meanwhile.
        self.rows = Some(unsafe {
            std::mem::transmute::<rusqlite::Rows<'_>, rusqlite::Rows<'static>>(rows)
        });
    }
}

const DOMAIN: &str = "optional.sqlite";

fn fail(n: Native, code: &str, message: &str) -> NativeFailure {
    NativeFailure {
        domain: DOMAIN.into(),
        code: code.into(),
        operation: n.symbol().into(),
        message: message.into(),
    }
}

fn c_bytes(pointer: *const c_char) -> Option<Vec<u8>> {
    // SAFETY: SQLite passes a NUL-terminated string or NULL.
    (!pointer.is_null()).then(|| unsafe { CStr::from_ptr(pointer) }.to_bytes().to_vec())
}

fn strict(bytes: &[u8]) -> Option<String> {
    String::from_utf8(bytes.to_vec()).ok()
}

fn float_width(value: f64) -> usize {
    crate::scalar::float_text(value).len()
}

// ---- reply data ----

#[derive(Debug, Clone)]
enum Cell {
    Null,
    Integer(i64),
    Floating(f64),
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, Default)]
struct Data {
    kind: Option<String>,
    code: Option<String>,
    autocommit: Option<bool>,
    /// `Some(None)`: the key is present, the count is unknown (not DML).
    affected: Option<Option<String>>,
    id: Option<i64>,
    eof: bool,
    rows: Option<Vec<Vec<Cell>>>,
    names: Option<Vec<String>>,
    declarations: Option<Vec<String>>,
    size: Option<i64>,
    done: bool,
    busy: bool,
    copies: Option<i64>,
    total: Option<i64>,
    bytes: Option<Vec<u8>>,
    executions: Option<Vec<Option<String>>>,
    /// SQLite's own diagnostic of a failure (`sqlite3_errmsg`), empty for
    /// the provider's own refusals.
    message: Option<String>,
    /// A failure of the first page fetched with `rows`, raised by the first
    /// row read (kind, code, message).
    deferred: Option<(String, String, String)>,
}

#[derive(Debug)]
pub(crate) struct Reply {
    ok: bool,
    data: RefCell<Data>,
    closed: std::cell::Cell<bool>,
}

/// Engine refusal: kind, SQLITE_… code, SQLite's message (empty for the
/// provider's own refusals) and the autocommit state.
#[derive(Debug)]
enum Stop {
    Sqlite {
        kind: &'static str,
        code: String,
        message: String,
        autocommit: bool,
    },
    Unexpected,
}

type Done<T> = Result<T, Stop>;

/// Send the first page with a program's `rows` reply (one worker round trip per
/// query instead of two). Off: then reading a cursor's first row is a fetch and
/// a cancellation point, which conformance `L11.sqlite.throughput-lifetime`
/// relies on; `std/db` accepts either reply.
const PREFETCH_FIRST_PAGE: bool = false;

// ---- engine ----

const SCHEMA_ACTION: [c_int; 21] = [
    1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15, 16, 17, 26, 27, 28, 29, 30,
];

struct Statement {
    library: Option<LibraryStatement>,
    dml: bool,
    columns: c_int,
    prepared: i64,
    id: i64,
    verified: bool,
    raw_names: Vec<String>,
    raw_declarations: Vec<String>,
    pending_row: Option<(Vec<Cell>, usize)>,
}

#[derive(Debug, Clone)]
struct Options {
    path: String,
    read_only: bool,
    create: bool,
    foreign_keys: bool,
    busy_ms: c_int,
    journal: String,
}

/// Facts the worker publishes after each operation; read by the program thread.
#[derive(Default)]
struct Shared {
    autocommit: AtomicBool,
    broken: AtomicBool,
    /// #1522: the number of the last operation submitted, and of the last one cancelled. An operation asks for its own
    /// number, so a cancellation that comes before its worker starts is not lost and one that comes late cancels nothing.
    submitted: AtomicU64,
    cancelled: Mutex<u64>,
    cancelling: std::sync::Condvar,
    interrupt: Mutex<Option<Arc<rusqlite::InterruptHandle>>>,
}

/// The number of an operation nobody can cancel.
const UNCANCELLABLE: u64 = u64::MAX;

impl Shared {
    fn submit(&self) -> u64 {
        self.submitted.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn cancel(&self, operation: u64) {
        *self.cancelled.lock().expect("SQLite cancellation lock") = operation;
        self.cancelling.notify_all();
    }

    fn cancelled(&self, operation: u64) -> bool {
        *self.cancelled.lock().expect("SQLite cancellation lock") == operation
    }

    /// Sleep for `pause`, at most until `operation` is cancelled: is it?
    fn pause(&self, operation: u64, pause: Duration) -> bool {
        let cancelled = self.cancelled.lock().expect("SQLite cancellation lock");
        let (cancelled, _) =
            self.cancelling.wait_timeout_while(cancelled, pause, |cancelled| *cancelled != operation).expect("SQLite cancellation lock");
        *cancelled == operation
    }
}

/// #1522: how a connection waits for a lock. SQLite's own busy handler (`sqlite3_busy_timeout`) sleeps through
/// `sqlite3_interrupt`, so a cancelled operation was answered only when its busy timeout ended.
struct Waits {
    shared: Arc<Shared>,
    /// The operation the worker runs.
    operation: std::cell::Cell<u64>,
    allowed: std::cell::Cell<Duration>,
    started: std::cell::Cell<Instant>,
}

/// SQLite calls it while a lock is held: 1 to try again, 0 to answer SQLITE_BUSY. `tried` counts the calls for one lock.
unsafe extern "C" fn wait_for_lock(user: *mut c_void, tried: c_int) -> c_int {
    // The pauses of SQLite's own handler, in milliseconds.
    const PAUSES: [u64; 12] = [1, 2, 5, 10, 15, 20, 25, 25, 25, 50, 50, 100];
    // SAFETY: allocated apart from the engine, whose `close` ends the connection before it is dropped.
    let waits = unsafe { &*(user as *const Waits) };
    if tried == 0 {
        waits.started.set(Instant::now());
    }
    let left = waits.allowed.get().saturating_sub(waits.started.get().elapsed());
    if left.is_zero() {
        return 0;
    }
    let pause = Duration::from_millis(PAUSES[usize::try_from(tried).unwrap_or(0).min(PAUSES.len() - 1)]);
    c_int::from(!waits.shared.pause(waits.operation.get(), pause.min(left)))
}

struct Engine {
    db: *mut ffi::sqlite3,
    library: Option<Rc<rusqlite::Connection>>,
    classes: HashMap<String, bool>,
    shared: Arc<Shared>,
    options: Options,
    serial: i64,
    cursor: Option<Statement>,
    prepared: Vec<(i64, Statement)>,
    blobs: Vec<(i64, *mut ffi::sqlite3_blob, c_int, bool)>,
    backup: Option<(*mut ffi::sqlite3_backup, *mut ffi::sqlite3, i64)>,
    authorizer: Box<Authorization>,
    waits: Box<Waits>,
}

#[derive(Default)]
struct Authorization {
    control: std::cell::Cell<bool>,
    configuration: std::cell::Cell<bool>,
    dml_seen: std::cell::Cell<bool>,
    ddl_seen: std::cell::Cell<bool>,
}

unsafe extern "C" fn authorize(
    user: *mut c_void,
    action: c_int,
    a: *const c_char,
    _b: *const c_char,
    _database: *const c_char,
    trigger: *const c_char,
) -> c_int {
    // SAFETY: this separately allocated policy lives until the connection
    // closes. Reentrant authorization never aliases a mutable Engine borrow.
    let policy = unsafe { &*(user as *const Authorization) };
    if (action == 22 || action == 32) && !policy.control.get() {
        return 1;
    }
    if (action == 19 || action == 24 || action == 25) && !policy.configuration.get() {
        return 1;
    }
    if SCHEMA_ACTION.contains(&action) {
        policy.ddl_seen.set(true);
    }
    if (action == 9 || action == 18 || action == 23)
        && let Some(table) = c_bytes(a)
            && table != b"sqlite_master" && table != b"sqlite_schema" && trigger.is_null() {
                policy.dml_seen.set(true);
            }
    0
}

/// The DbFailureKind of an SQLite result code (extended codes on) and its
/// message. Kinds follow what PostgreSQL's SQLSTATE classes give for the
/// same failure, so portable code sees one kind on both (`std/db/postgres`,
/// `PgFailureKind`).
fn error_kind(rc: c_int, message: &str) -> &'static str {
    match rc {
        // SQLITE_ERROR_MISSING_COLLSEQ: an unknown collation (42704).
        257 => return "syntax",
        // SQLITE_IOERR_NOMEM (53200).
        3082 => return "resource",
        // Plain SQLITE_ERROR: SQLite has one code for many failures.
        1 => return generic_error_kind(message),
        _ => {}
    }
    match rc & 255 {
        5 | 6 => "busy",
        19 => "constraint",
        9 => "cancelled",
        // SQLITE_NOMEM, SQLITE_FULL (53100 disk full), SQLITE_TOOBIG.
        7 | 13 | 18 => "resource",
        3 | 8 | 23 => "permission",
        14 => "connection",
        20 | 21 | 25 => "data",
        // SQLITE_NOLFS: large files not supported by the host.
        22 => "unsupported",
        _ => "unexpected",
    }
}

/// The kind of a plain SQLITE_ERROR, by SQLite's own message (the wording
/// of the bundled library, pinned by the tests below):
/// - the statement does not compile: a syntax error, or a name SQLite does
///   not know or already has, as PostgreSQL's class 42 → `syntax`;
/// - a configured limit (columns, terms, nesting, recursion), as
///   PostgreSQL's class 54 → `resource`;
/// - arithmetic overflow (22003) → `data`;
/// - anything else ("SQL logic error", a transaction in the wrong state) →
///   `unexpected`.
fn generic_error_kind(message: &str) -> &'static str {
    const SYNTAX_PREFIXES: [&str; 9] = [
        "near \"",
        "incomplete input",
        "unrecognized token",
        "no such ",
        "ambiguous column name",
        "wrong number of arguments",
        "misuse of ",
        "duplicate column name",
        "unknown database",
    ];
    const SYNTAX_PARTS: [&str; 4] =
        [" syntax error", " already exists", " has no column named ", " values were supplied"];
    const LIMIT_PREFIXES: [&str; 4] =
        ["too many ", "parser stack overflow", "Expression tree is too large", "string or blob too big"];
    if SYNTAX_PREFIXES.iter().any(|p| message.starts_with(p)) || SYNTAX_PARTS.iter().any(|p| message.contains(p)) {
        "syntax"
    } else if LIMIT_PREFIXES.iter().any(|p| message.starts_with(p)) {
        "resource"
    } else if message.starts_with("integer overflow") {
        "data"
    } else {
        "unexpected"
    }
}

/// SQLite's message of the failure `rc` on `db`: the connection's own
/// diagnostic when its last error is `rc`, otherwise the library's text for
/// the code (another handle failed, or the message was already replaced).
fn sqlite_message(db: *mut ffi::sqlite3, rc: c_int) -> String {
    // SAFETY: `db` is NULL (then never passed to SQLite) or an open
    // connection of this worker thread; both calls return NUL-terminated
    // strings owned by SQLite, copied at once.
    unsafe {
        let own = !db.is_null() && ffi::sqlite3_extended_errcode(db) == rc;
        let text = if own { ffi::sqlite3_errmsg(db) } else { ffi::sqlite3_errstr(rc) };
        c_bytes(text).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
    }
}

impl Engine {
    fn new(options: Options, shared: Arc<Shared>) -> Self {
        Self {
            db: std::ptr::null_mut(),
            library: None,
            classes: HashMap::new(),
            waits: Box::new(Waits {
                shared: shared.clone(),
                operation: std::cell::Cell::new(UNCANCELLABLE),
                allowed: std::cell::Cell::new(Duration::ZERO),
                started: std::cell::Cell::new(Instant::now()),
            }),
            shared,
            options,
            serial: 0,
            cursor: None,
            prepared: Vec::new(),
            blobs: Vec::new(),
            backup: None,
            authorizer: Box::default(),
        }
    }

    /// Wait up to `allowed` for a lock from now on; without a wait SQLite answers at once.
    fn allow_waiting(&self, allowed: Duration) {
        self.waits.allowed.set(allowed);
        let handler = (!allowed.is_zero()).then_some(wait_for_lock as unsafe extern "C" fn(*mut c_void, c_int) -> c_int);
        // SAFETY: the open connection of this thread; `waits` outlives it, as the authorizer's policy does.
        unsafe { ffi::sqlite3_busy_handler(self.db, handler, (&*self.waits as *const Waits).cast_mut().cast()) };
    }

    fn busy_timeout(&self) -> Duration {
        Duration::from_millis(self.options.busy_ms.max(0) as u64)
    }

    fn cancelled(&self) -> bool {
        self.shared.cancelled(self.waits.operation.get())
    }

    fn autocommit(&self) -> bool {
        // SAFETY: the open connection of this worker thread.
        self.db.is_null() || unsafe { ffi::sqlite3_get_autocommit(self.db) } != 0
    }

    fn raise(&self, kind: &'static str, code: &str) -> Stop {
        Stop::Sqlite {
            kind,
            code: code.into(),
            message: String::new(),
            autocommit: self.autocommit(),
        }
    }

    /// A failure of SQLite on this connection.
    fn error(&self, rc: c_int) -> Stop {
        self.error_on(rc, self.db)
    }

    /// A failure of SQLite reported on `db` (a backup's target, say).
    fn error_on(&self, rc: c_int, db: *mut ffi::sqlite3) -> Stop {
        self.failed(rc, sqlite_message(db, rc))
    }

    fn failed(&self, rc: c_int, message: String) -> Stop {
        Stop::Sqlite {
            kind: error_kind(rc, &message),
            code: format!("SQLITE_{rc}"),
            message,
            autocommit: self.autocommit(),
        }
    }

    fn check(&self, rc: c_int) -> Done<()> {
        if rc != 0 { Err(self.error(rc)) } else { Ok(()) }
    }

    fn library_error(&self, error: rusqlite::Error) -> Stop {
        match error {
            // With bundled (modern) SQLite, prepare failures carry their offset.
            // The reference provider missed this variant and reported syntax
            // errors as "unexpected"; the SQLite code decides the kind here.
            rusqlite::Error::SqliteFailure(error, message) => {
                let rc = error.extended_code;
                self.failed(rc, message.unwrap_or_else(|| sqlite_message(self.db, rc)))
            }
            rusqlite::Error::SqlInputError { error, msg, .. } => self.failed(error.extended_code, msg),
            rusqlite::Error::MultipleStatement => {
                self.raise("syntax", "SQLITE_MULTIPLE_STATEMENTS")
            }
            rusqlite::Error::Utf8Error(..) => self.raise("data", "SQLITE_UTF8"),
            _ => Stop::Unexpected,
        }
    }

    fn open(&mut self) -> Done<()> {
        if rusqlite::version_number() < 3_041_000 {
            return Err(Stop::Sqlite {
                kind: "unsupported",
                code: "SQLITE_VERSION".into(),
                message: String::new(),
                autocommit: true,
            });
        }
        let flags = if self.options.read_only {
            1
        } else {
            2 | if self.options.create { 4 } else { 0 }
        };
        let flags = rusqlite::OpenFlags::from_bits_truncate(flags);
        let library =
            rusqlite::Connection::open_with_flags(&self.options.path, flags).map_err(|error| {
                match error {
                    rusqlite::Error::SqliteFailure(error, message) => Stop::Sqlite {
                        kind: "connection",
                        code: format!("SQLITE_{}", error.extended_code),
                        message: message.unwrap_or_else(|| sqlite_message(std::ptr::null_mut(), error.extended_code)),
                        autocommit: true,
                    },
                    _ => Stop::Unexpected,
                }
            })?;
        library.set_prepared_statement_cache_capacity(64);
        // SAFETY: the raw handle is used only on this thread while `library` lives.
        self.db = unsafe { library.handle() };
        *self.shared.interrupt.lock().expect("SQLite interrupt lock") =
            Some(Arc::new(library.get_interrupt_handle()));
        self.library = Some(Rc::new(library));
        // SAFETY: C API calls on the open connection with valid arguments.
        unsafe {
            ffi::sqlite3_extended_result_codes(self.db, 1);
            let rc = ffi::sqlite3_enable_load_extension(self.db, 0);
            self.check(rc)?;
            for (limit, value) in [(0, 8_388_608), (1, 1_048_576), (2, 1024), (9, 1024)] {
                ffi::sqlite3_limit(self.db, limit, value);
            }
            self.allow_waiting(self.busy_timeout());
            ffi::sqlite3_set_authorizer(
                self.db,
                Some(authorize),
                (&*self.authorizer as *const Authorization)
                    .cast_mut()
                    .cast(),
            );
        }
        self.authorizer.configuration.set(true);
        let configured = (|| -> Done<()> {
            // What `PRAGMA foreign_keys=…` and reading it back did, as one C
            // call instead of two statements to compile (#943).
            let foreign: c_int = if self.options.foreign_keys { 1 } else { 0 };
            let mut seen: c_int = -1;
            // SAFETY: the open connection of this thread; ENABLE_FKEY takes an
            // int and an int pointer.
            let rc = unsafe {
                ffi::sqlite3_db_config(self.db, ffi::SQLITE_DBCONFIG_ENABLE_FKEY, foreign, &mut seen as *mut c_int)
            };
            self.check(rc)?;
            if seen != foreign {
                return Err(self.raise("unsupported", "SQLITE_FOREIGN_KEYS"));
            }
            // "default" (SqliteJournal.default_mode) sets nothing: a new file
            // gets SQLite's rollback journal and an existing one keeps its
            // mode, WAL included (#1505).
            let mode = self.options.journal.clone();
            if mode == "default" {
                return Ok(());
            }
            let actual = if mode == "wal" { self.entered_wal()? } else { self.journal_mode(&mode)? };
            if actual != mode {
                return Err(self.raise("unsupported", "SQLITE_JOURNAL"));
            }
            Ok(())
        })();
        self.authorizer.configuration.set(false);
        if let Err(error) = configured {
            let _ = self.close();
            return Err(error);
        }
        Ok(())
    }

    /// Set the journal mode and return the one SQLite reports.
    fn journal_mode(&mut self, mode: &str) -> Done<String> {
        let reply = self.rows_sql(&format!("PRAGMA journal_mode={mode}"), &[])?;
        let actual = self.fetch(reply.id.unwrap_or(0), 1)?;
        self.release(reply.id.unwrap_or(0))?;
        Ok(first_cell(&actual).to_owned())
    }

    /// `journal_mode("wal")`, repeated while the file is busy, within the busy timeout (#1511). The connections that
    /// open a fresh file at once all switch it to WAL; the switch upgrades a read lock, and SQLite refuses that at once,
    /// without its busy handler. Nothing has been read or written here, so the refused switch can simply run again.
    fn entered_wal(&mut self) -> Done<String> {
        let allowed = self.busy_timeout();
        let started = Instant::now();
        let mut pause = Duration::from_millis(1);
        let outcome = loop {
            let outcome = self.journal_mode("wal");
            let left = allowed.saturating_sub(started.elapsed());
            if !matches!(outcome, Err(Stop::Sqlite { kind: "busy", .. })) || left.is_zero() {
                break outcome;
            }
            if self.shared.pause(self.waits.operation.get(), pause.min(left)) {
                break outcome;
            }
            pause = (pause * 2).min(Duration::from_millis(25));
            // What SQLite itself waits for a lock counts against the same timeout.
            self.allow_waiting(allowed.saturating_sub(started.elapsed()));
        };
        self.allow_waiting(allowed);
        outcome
    }

    fn ready(&self) -> Done<()> {
        if self.db.is_null() {
            return Err(self.raise("connection", "SQLITE_CLOSED"));
        }
        if self.cursor.is_some() {
            return Err(self.raise("busy", "SQLITE_READER_ACTIVE"));
        }
        Ok(())
    }

    fn prepare(&mut self, sql: &str) -> Done<Statement> {
        self.ready()?;
        if sql.len() > 1_048_576 || sql.contains('\0') {
            return Err(self.raise("data", "SQLITE_SQL_LIMIT"));
        }
        let cached = !self.authorizer.control.get() && !self.authorizer.configuration.get();
        let connection = self.library.as_ref().ok_or(Stop::Unexpected)?.clone();
        if cached && self.classes.len() >= 64 && !self.classes.contains_key(sql) {
            self.classes.clear();
            connection.flush_prepared_statement_cache();
        }
        self.authorizer.dml_seen.set(false);
        self.authorizer.ddl_seen.set(false);
        let library = LibraryStatement::new(connection, sql, cached)
            .map_err(|error| self.library_error(error))?;
        if library.metadata().column_count() == 0 && library.metadata().expanded_sql().is_none() {
            return Err(self.raise("syntax", "SQLITE_EMPTY_STATEMENT"));
        }
        let dml = if cached {
            *self.classes.entry(sql.to_string()).or_insert_with(|| {
                self.authorizer.dml_seen.get() && !self.authorizer.ddl_seen.get()
            })
        } else {
            self.authorizer.dml_seen.get() && !self.authorizer.ddl_seen.get()
        };
        let columns = library.metadata().column_count() as c_int;
        Ok(Statement {
            library: Some(library),
            dml,
            columns,
            prepared: 0,
            id: 0,
            verified: false,
            raw_names: Vec::new(),
            raw_declarations: Vec::new(),
            pending_row: None,
        })
    }

    fn bind(&self, statement: &mut Statement, params: &[(&'static str, Param)]) -> Done<()> {
        let Some(library) = &mut statement.library else {
            return Err(Stop::Unexpected);
        };
        use rusqlite::types::ValueRef;
        library.reset();
        if params.len() != library.statement.parameter_count() {
            return Err(self.raise("data", "SQLITE_BIND_COUNT"));
        }
        for (at, (kind, value)) in params.iter().enumerate() {
            let bound = match (*kind, value) {
                ("null_value", _) => ValueRef::Null,
                ("integer" | "boolean", Param::Integer(value)) => ValueRef::Integer(
                    value.ok_or_else(|| self.raise("data", "SQLITE_INTEGER_RANGE"))?,
                ),
                ("integer" | "boolean", Param::Text(value)) => {
                    ValueRef::Integer(self.int64(value)?)
                }
                ("floating", value) => {
                    let value = match value {
                        Param::Floating(v) => *v,
                        // The text of the kind-code path: a number, or refused
                        // as the integer kind refuses its own (#1012), never 0.0.
                        Param::Text(v) => v
                            .trim()
                            .parse::<f64>()
                            .map_err(|_| self.raise("data", "SQLITE_FLOAT_RANGE"))?,
                        _ => return Err(Stop::Unexpected),
                    };
                    if !value.is_finite() {
                        return Err(self.raise("data", "SQLITE_FLOAT_RANGE"));
                    }
                    ValueRef::Real(value)
                }
                ("text" | "decimal", Param::Text(value)) => {
                    if value.len() > 8_388_608 {
                        return Err(self.raise("resource", "SQLITE_VALUE_LIMIT"));
                    }
                    ValueRef::Text(value.as_bytes())
                }
                ("bytes", Param::Bytes(value)) => {
                    if value.len() > 8_388_608 {
                        return Err(self.raise("resource", "SQLITE_VALUE_LIMIT"));
                    }
                    ValueRef::Blob(value)
                }
                _ => return Err(self.raise("data", "SQLITE_VALUE_KIND")),
            };
            library
                .statement
                .raw_bind_parameter(at + 1, rusqlite::types::ToSqlOutput::Borrowed(bound))
                .map_err(|error| self.library_error(error))?;
        }
        Ok(())
    }

    fn execution(
        &mut self,
        sql: &str,
        params: &[(&'static str, Param)],
        control: bool,
    ) -> Done<Data> {
        let previous = self.authorizer.control.get();
        self.authorizer.control.set(control);
        let result = self
            .prepare(sql)
            .and_then(|statement| self.execute(statement, params));
        self.authorizer.control.set(previous);
        result
    }

    fn execute(
        &mut self,
        mut statement: Statement,
        params: &[(&'static str, Param)],
    ) -> Done<Data> {
        let outcome = (|| -> Done<Data> {
            if statement.columns != 0 {
                return Err(self.raise("data", "SQLITE_ROWS_REQUIRED"));
            }
            self.bind(&mut statement, params)?;
            let Some(library) = &mut statement.library else {
                return Err(Stop::Unexpected);
            };
            library
                .statement
                .raw_execute()
                .map_err(|error| self.library_error(error))?;
            Ok(Data {
                // SAFETY: the open connection of this worker thread.
                affected: Some(
                    statement
                        .dml
                        .then(|| unsafe { ffi::sqlite3_changes64(self.db) }.to_string()),
                ),
                autocommit: Some(self.autocommit()),
                ..Data::default()
            })
        })();
        let finished = self.finish(&mut statement);
        if statement.prepared != 0 {
            self.restore(statement);
        }
        let data = outcome?;
        finished?;
        Ok(data)
    }

    /// Return a prepared statement to the table after execution.
    fn restore(&mut self, statement: Statement) {
        if let Some(slot) = self
            .prepared
            .iter_mut()
            .find(|(id, _)| *id == statement.prepared)
        {
            slot.1 = statement;
        }
    }

    fn rows_sql(&mut self, sql: &str, params: &[(&'static str, Param)]) -> Done<Data> {
        let statement = self.prepare(sql)?;
        self.rows(statement, params)
    }

    fn rows(&mut self, mut statement: Statement, params: &[(&'static str, Param)]) -> Done<Data> {
        let outcome = (|| -> Done<(Vec<String>, Vec<String>)> {
            statement.columns = statement
                .library
                .as_ref()
                .ok_or(Stop::Unexpected)?
                .metadata()
                .column_count() as c_int;
            if statement.columns == 0 {
                return Err(self.raise("data", "SQLITE_EXECUTION_REQUIRED"));
            }
            self.bind(&mut statement, params)?;
            let Some(library) = &mut statement.library else {
                return Err(Stop::Unexpected);
            };
            let mut names = Vec::new();
            let mut declarations = Vec::new();
            let mut used = 0usize;
            for column in library.metadata().columns() {
                let name = column.name();
                let declaration = column.decl_type().unwrap_or("");
                used += name.len() + declaration.len();
                if name.len() > 4096 || declaration.len() > 4096 || used > 1_048_576 {
                    return Err(self.raise("resource", "SQLITE_COLUMN_LIMIT"));
                }
                names.push(name.to_owned());
                declarations.push(declaration.to_owned());
            }
            library.start_rows();
            Ok((names, declarations))
        })();
        match outcome {
            Err(error) => {
                let _ = self.finish(&mut statement);
                if statement.prepared != 0 {
                    self.restore(statement);
                }
                Err(error)
            }
            Ok((names, declarations)) => {
                statement.verified = false;
                statement.raw_names = names.clone();
                statement.raw_declarations = declarations.clone();
                self.serial += 1;
                statement.id = self.serial;
                let id = statement.id;
                self.cursor = Some(statement);
                Ok(Data {
                    id: Some(id),
                    names: Some(names),
                    declarations: Some(declarations),
                    ..Data::default()
                })
            }
        }
    }

    /// A program's `rows` request: the cursor and its first page together, so
    /// a query costs one worker round trip instead of two. A failure of that
    /// first step is reported by the first row read, as a separate fetch would.
    fn rows_with_page(&mut self, opened: Done<Data>) -> Done<Data> {
        let mut data = opened?;
        if !PREFETCH_FIRST_PAGE {
            return Ok(data);
        }
        match self.fetch(data.id.unwrap_or(0), 8) {
            Ok(page) => {
                data.rows = page.rows;
                data.eof = page.eof;
                data.autocommit = page.autocommit;
            }
            Err(Stop::Sqlite { kind, code, message, autocommit }) => {
                data.autocommit = Some(autocommit);
                data.deferred = Some((kind.to_owned(), code, message));
            }
            Err(Stop::Unexpected) => {
                data.deferred =
                    Some(("unexpected".to_owned(), "SQLITE_WORKER_FAILURE".to_owned(), String::new()));
            }
        }
        Ok(data)
    }

    fn verify(&self, cursor: &mut Statement) -> Done<()> {
        if cursor.verified {
            return Ok(());
        }
        let Some(library) = &cursor.library else {
            return Err(Stop::Unexpected);
        };
        let columns = library.metadata().columns();
        if columns.len() != cursor.columns as usize
            || columns.enumerate().any(|(index, column)| {
                column.name() != cursor.raw_names[index]
                    || column.decl_type().unwrap_or("") != cursor.raw_declarations[index]
            })
        {
            return Err(self.raise("data", "SQLITE_SCHEMA_CHANGED"));
        }
        cursor.verified = true;
        Ok(())
    }

    fn library_row(&self, row: &rusqlite::Row<'_>, cursor: &Statement) -> Done<(Vec<Cell>, usize)> {
        use rusqlite::types::ValueRef;
        if !cursor.verified {
            let columns = row.as_ref().columns();
            if columns.len() != cursor.columns as usize
                || columns.enumerate().any(|(index, column)| {
                    column.name() != cursor.raw_names[index]
                        || column.decl_type().unwrap_or("") != cursor.raw_declarations[index]
                })
            {
                return Err(self.raise("data", "SQLITE_SCHEMA_CHANGED"));
            }
        }
        let mut values = Vec::with_capacity(cursor.columns as usize);
        let mut used = 0usize;
        for index in 0..cursor.columns as usize {
            let value = row
                .get_ref(index)
                .map_err(|error| self.library_error(error))?;
            let (width, cell) = match value {
                ValueRef::Null => (0, Cell::Null),
                ValueRef::Integer(value) => (value.to_string().len(), Cell::Integer(value)),
                ValueRef::Real(value) => {
                    if !value.is_finite() {
                        return Err(self.raise("data", "SQLITE_FLOAT_RANGE"));
                    }
                    (float_width(value), Cell::Floating(value))
                }
                ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
                    if bytes.len() > 8_388_608 - used.min(8_388_608) {
                        return Err(self.raise("resource", "SQLITE_ROW_LIMIT"));
                    }
                    let cell = if matches!(value, ValueRef::Text(_)) {
                        Cell::Text(
                            std::str::from_utf8(bytes)
                                .map_err(|_| self.raise("data", "SQLITE_UTF8"))?
                                .to_owned(),
                        )
                    } else {
                        Cell::Bytes(bytes.to_vec())
                    };
                    (bytes.len(), cell)
                }
            };
            used += width;
            if used > 8_388_608 {
                return Err(self.raise("resource", "SQLITE_ROW_LIMIT"));
            }
            values.push(cell);
        }
        Ok((values, used))
    }

    fn fetch(&mut self, id: i64, maximum: i64) -> Done<Data> {
        if self.cursor.as_ref().is_none_or(|cursor| cursor.id != id) {
            return Err(self.raise("data", "SQLITE_READER_STALE"));
        }
        if !(1..=64).contains(&maximum) {
            return Err(self.raise("data", "SQLITE_BATCH_LIMIT"));
        }
        let mut cursor = self.cursor.take().expect("cursor");
        let mut rows = Vec::with_capacity(maximum as usize);
        let mut used = 0usize;
        let mut eof = false;
        if let Some((values, bytes)) = cursor.pending_row.take() {
            rows.push(values);
            used = bytes;
        }
        // Take the library handle separately so a Row borrow cannot alias the
        // cursor metadata while its lifetime is checked and values are copied.
        let mut library = cursor.library.take().ok_or(Stop::Unexpected)?;
        let outcome = (|| -> Done<()> {
            while rows.len() < maximum as usize {
                let found = library
                    .rows
                    .as_mut()
                    .ok_or(Stop::Unexpected)?
                    .next()
                    .map_err(|error| self.library_error(error))?;
                let Some(row) = found else {
                    eof = true;
                    break;
                };
                let (values, width) = self.library_row(row, &cursor)?;
                cursor.verified = true;
                if used + width > 8_388_608 {
                    cursor.pending_row = Some((values, width));
                    break;
                }
                used += width;
                rows.push(values);
            }
            Ok(())
        })();
        cursor.library = Some(library);
        let outcome = outcome.and_then(|()| {
            if eof {
                self.verify(&mut cursor)
            } else {
                Ok(())
            }
        });
        self.cursor = Some(cursor);
        if let Err(error) = outcome {
            self.release(id)?;
            return Err(error);
        }
        if eof {
            self.release(id)?;
        }
        Ok(Data {
            rows: Some(rows),
            eof,
            autocommit: Some(self.autocommit()),
            ..Data::default()
        })
    }

    fn release(&mut self, id: i64) -> Done<()> {
        if self.cursor.as_ref().is_none_or(|cursor| cursor.id != id) {
            return Ok(());
        }
        let mut cursor = self.cursor.take().expect("cursor");
        let finished = self.finish(&mut cursor);
        if cursor.prepared != 0 {
            self.restore(cursor);
        }
        finished
    }

    fn finish(&self, statement: &mut Statement) -> Done<()> {
        statement.pending_row = None;
        if let Some(library) = &mut statement.library {
            library.reset();
            if statement.prepared == 0 {
                statement.library.take();
            }
        }
        Ok(())
    }

    fn prepare_statement(&mut self, sql: &str) -> Done<Data> {
        if self.prepared.len() >= 64 {
            return Err(self.raise("resource", "SQLITE_PREPARED_LIMIT"));
        }
        let mut statement = self.prepare(sql)?;
        self.serial += 1;
        let id = self.serial;
        statement.prepared = id;
        self.prepared.push((id, statement));
        Ok(Data {
            id: Some(id),
            ..Data::default()
        })
    }

    /// A prepared statement is taken out of the table for its execution.
    fn take_prepared(&mut self, id: i64) -> Done<Statement> {
        self.ready()?;
        let Some(slot) = self.prepared.iter_mut().find(|(known, _)| *known == id) else {
            return Err(self.raise("data", "SQLITE_PREPARED_STALE"));
        };
        Ok(Statement {
            library: slot.1.library.take(),
            dml: slot.1.dml,
            columns: slot.1.columns,
            prepared: slot.1.prepared,
            id: 0,
            verified: false,
            raw_names: Vec::new(),
            raw_declarations: Vec::new(),
            pending_row: None,
        })
    }

    fn unprepare(&mut self, id: i64) -> Done<Data> {
        let Some(position) = self.prepared.iter().position(|(known, _)| *known == id) else {
            return Ok(Data::default());
        };
        let (_, mut statement) = self.prepared.remove(position);
        if let Some(cursor_id) = self
            .cursor
            .as_ref()
            .filter(|cursor| cursor.prepared == id)
            .map(|cursor| cursor.id)
        {
            self.release(cursor_id)?;
            // release would have returned it to the table: it is removed already.
            self.prepared.retain(|(known, _)| *known != id);
        }
        statement.library.take();
        Ok(Data::default())
    }

    fn identifier(&self, name: &str) -> Done<CString> {
        if name.is_empty() || name.len() > 1024 || name.contains('\0') {
            return Err(self.raise("data", "SQLITE_IDENTIFIER"));
        }
        CString::new(name).map_err(|_| Stop::Unexpected)
    }

    fn int64(&self, value: &str) -> Done<i64> {
        let body = value.strip_prefix('-').unwrap_or(value);
        let canonical = body == "0"
            || (body
                .bytes()
                .next()
                .is_some_and(|b| (b'1'..=b'9').contains(&b))
                && body.bytes().all(|b| b.is_ascii_digit()));
        if !canonical || value.len() > 20 {
            return Err(self.raise("data", "SQLITE_INTEGER_RANGE"));
        }
        value
            .parse::<i64>()
            .map_err(|_| self.raise("data", "SQLITE_INTEGER_RANGE"))
    }

    fn blob_open(
        &mut self,
        database: &str,
        table: &str,
        column: &str,
        row: &str,
        writable: bool,
    ) -> Done<Data> {
        self.ready()?;
        if !self.blobs.is_empty() {
            return Err(self.raise("busy", "SQLITE_BLOB_ACTIVE"));
        }
        let (database, table, column) = (
            self.identifier(database)?,
            self.identifier(table)?,
            self.identifier(column)?,
        );
        let rowid = self.int64(row)?;
        let mut blob: *mut ffi::sqlite3_blob = std::ptr::null_mut();
        // SAFETY: NUL-terminated names and a valid output slot.
        let rc = unsafe {
            ffi::sqlite3_blob_open(
                self.db,
                database.as_ptr(),
                table.as_ptr(),
                column.as_ptr(),
                rowid,
                c_int::from(writable),
                &mut blob,
            )
        };
        if rc != 0 {
            if !blob.is_null() {
                // SAFETY: SQLite may return a handle that must still be closed.
                unsafe { ffi::sqlite3_blob_close(blob) };
            }
            return Err(self.error(rc));
        }
        self.serial += 1;
        let id = self.serial;
        // SAFETY: the BLOB handle opened above.
        let size = unsafe { ffi::sqlite3_blob_bytes(blob) };
        self.blobs.push((id, blob, size, writable));
        Ok(Data {
            id: Some(id),
            size: Some(i64::from(size)),
            ..Data::default()
        })
    }

    fn blob(
        &self,
        id: i64,
        offset: &str,
        length: i64,
    ) -> Done<(*mut ffi::sqlite3_blob, c_int, bool)> {
        let Some(&(_, blob, size, writable)) = self.blobs.iter().find(|(known, ..)| *known == id)
        else {
            return Err(self.raise("data", "SQLITE_BLOB_STALE"));
        };
        let valid =
            !offset.is_empty() && offset.bytes().all(|b| b.is_ascii_digit()) && offset.len() <= 10;
        let at = if valid {
            offset.parse::<i64>().unwrap_or(i64::MAX)
        } else {
            -1
        };
        if !valid
            || !(0..=65536).contains(&length)
            || at > i64::from(size)
            || length > i64::from(size) - at
        {
            return Err(self.raise("data", "SQLITE_BLOB_BOUNDS"));
        }
        Ok((blob, at as c_int, writable))
    }

    fn blob_read(&self, id: i64, offset: &str, length: i64) -> Done<Data> {
        if length <= 0 {
            return Err(self.raise("data", "SQLITE_BLOB_BOUNDS"));
        }
        let (blob, at, _) = self.blob(id, offset, length)?;
        let mut buffer = vec![0u8; length as usize];
        // SAFETY: the buffer holds `length` bytes.
        self.check(unsafe {
            ffi::sqlite3_blob_read(blob, buffer.as_mut_ptr().cast(), length as c_int, at)
        })?;
        Ok(Data {
            bytes: Some(buffer),
            ..Data::default()
        })
    }

    fn blob_write(&self, id: i64, offset: &str, data: &[u8]) -> Done<Data> {
        let (blob, at, writable) = self.blob(id, offset, data.len() as i64)?;
        if !writable {
            return Err(self.raise("permission", "SQLITE_BLOB_READ_ONLY"));
        }
        let buffer = if data.is_empty() {
            vec![0u8]
        } else {
            data.to_vec()
        };
        // SAFETY: the buffer holds at least `data.len()` bytes.
        self.check(unsafe {
            ffi::sqlite3_blob_write(blob, buffer.as_ptr().cast(), data.len() as c_int, at)
        })?;
        Ok(Data::default())
    }

    fn blob_close(&mut self, id: i64) -> Done<Data> {
        if let Some(position) = self.blobs.iter().position(|(known, ..)| *known == id) {
            let (_, blob, ..) = self.blobs.remove(position);
            // SAFETY: an open BLOB, closed exactly once.
            self.check(unsafe { ffi::sqlite3_blob_close(blob) })?;
        }
        Ok(Data {
            autocommit: Some(self.autocommit()),
            ..Data::default()
        })
    }

    fn same_file(&self, left: &str, right: &str) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let (Ok(a), Ok(b)) = (std::fs::metadata(left), std::fs::metadata(right)) else {
                return false;
            };
            a.dev() == b.dev() && a.ino() == b.ino()
        }
        #[cfg(not(unix))]
        {
            left == right
        }
    }

    fn backup_open(&mut self, path: &str) -> Done<Data> {
        self.ready()?;
        if self.backup.is_some() {
            return Err(self.raise("busy", "SQLITE_BACKUP_ACTIVE"));
        }
        if !self.autocommit() {
            return Err(self.raise("busy", "SQLITE_BACKUP_TRANSACTION"));
        }
        if path.is_empty() || path.len() > 4096 || path.contains('\0') || path == ":memory:" {
            return Err(self.raise("data", "SQLITE_BACKUP_PATH"));
        }
        if path == self.options.path || self.same_file(&self.options.path, path) {
            return Err(self.raise("data", "SQLITE_BACKUP_SAME_FILE"));
        }
        let target_path = CString::new(path).map_err(|_| Stop::Unexpected)?;
        let mut target: *mut ffi::sqlite3 = std::ptr::null_mut();
        // SAFETY: C API with a NUL-terminated path and a valid output slot.
        let rc =
            unsafe { ffi::sqlite3_open_v2(target_path.as_ptr(), &mut target, 6, std::ptr::null()) };
        if rc != 0 {
            let error = self.error_on(rc, target);
            if !target.is_null() {
                // SAFETY: a failed open still returns a handle to close.
                unsafe { ffi::sqlite3_close(target) };
            }
            return Err(error);
        }
        let main = c"main";
        // SAFETY: both connections are open; names are NUL-terminated.
        let pointer =
            unsafe { ffi::sqlite3_backup_init(target, main.as_ptr(), self.db, main.as_ptr()) };
        if pointer.is_null() {
            // SAFETY: the target connection opened above.
            let code = unsafe { ffi::sqlite3_extended_errcode(target) };
            let error = self.error_on(code, target);
            // SAFETY: the target opened above has no backup or statement, and
            // is closed here once; nothing keeps the pointer afterwards.
            unsafe { ffi::sqlite3_close(target) };
            return Err(error);
        }
        self.serial += 1;
        let id = self.serial;
        self.backup = Some((pointer, target, id));
        Ok(Data {
            id: Some(id),
            ..Data::default()
        })
    }

    fn backup_step(&self, id: i64, pages: i64) -> Done<Data> {
        let Some((pointer, target, _)) = self.backup.filter(|(_, _, known)| *known == id) else {
            return Err(self.raise("data", "SQLITE_BACKUP_STALE"));
        };
        if !(1..=256).contains(&pages) {
            return Err(self.raise("data", "SQLITE_BACKUP_PAGES"));
        }
        if self.cancelled() {
            return Err(self.raise("cancelled", "SQLITE_9"));
        }
        // SAFETY: the open backup of this connection.
        let rc = unsafe { ffi::sqlite3_backup_step(pointer, pages as c_int) };
        if !matches!(rc, 0 | 101 | 5 | 6) {
            // A backup reports its failures on the target connection.
            return Err(self.error_on(rc, target));
        }
        // SAFETY: the same open backup, after its step; both only read it.
        let total = unsafe { ffi::sqlite3_backup_pagecount(pointer) };
        // SAFETY: as above.
        let remaining = unsafe { ffi::sqlite3_backup_remaining(pointer) };
        Ok(Data {
            done: rc == 101,
            busy: rc == 5 || rc == 6,
            total: Some(i64::from(total)),
            copies: Some(i64::from(total - remaining)),
            ..Data::default()
        })
    }

    fn backup_close(&mut self, id: i64) -> Done<Data> {
        let Some((pointer, target, _)) = self.backup.filter(|(_, _, known)| *known == id) else {
            return Ok(Data::default());
        };
        self.backup = None;
        // SAFETY: the backup and its target are finished/closed exactly once.
        let rc = unsafe { ffi::sqlite3_backup_finish(pointer) };
        // Read before the target closes: a backup reports on its target.
        let finished = (rc != 0).then(|| self.error_on(rc, target));
        // SAFETY: the target's only user, the backup, finished just above;
        // `self.backup` no longer holds the pointer.
        let closed = unsafe { ffi::sqlite3_close(target) };
        if let Some(error) = finished {
            return Err(error);
        }
        if closed != 0 {
            return Err(self.failed(closed, sqlite_message(std::ptr::null_mut(), closed)));
        }
        Ok(Data::default())
    }

    fn script(&mut self, sql: &str) -> Done<Data> {
        use fallible_iterator::FallibleIterator;
        self.ready()?;
        if sql.len() > 1_048_576 || sql.contains('\0') {
            return Err(self.raise("data", "SQLITE_SQL_LIMIT"));
        }
        let connection = self.library.as_ref().ok_or(Stop::Unexpected)?.clone();
        let mut batch = rusqlite::Batch::new(&connection, sql);
        let mut results = Vec::new();
        loop {
            self.authorizer.dml_seen.set(false);
            self.authorizer.ddl_seen.set(false);
            let Some(statement) = batch.next().map_err(|error| self.library_error(error))? else {
                break;
            };
            if results.len() >= 256 {
                return Err(self.raise("resource", "SQLITE_SCRIPT_COUNT"));
            }
            let columns = statement.column_count() as c_int;
            // SAFETY: Batch was constructed on this same retained connection.
            let library =
                unsafe { LibraryStatement::from_statement(connection.clone(), statement) };
            let statement = Statement {
                library: Some(library),
                dml: self.authorizer.dml_seen.get() && !self.authorizer.ddl_seen.get(),
                columns,
                prepared: 0,
                id: 0,
                verified: false,
                raw_names: Vec::new(),
                raw_declarations: Vec::new(),
                pending_row: None,
            };
            results.push(self.execute(statement, &[])?.affected.flatten());
        }
        Ok(Data {
            executions: Some(results),
            autocommit: Some(self.autocommit()),
            ..Data::default()
        })
    }

    fn rollback(&mut self) -> Done<Data> {
        let ids: Vec<i64> = self.blobs.iter().map(|(id, ..)| *id).collect();
        for id in ids {
            self.blob_close(id)?;
        }
        if let Some(id) = self.cursor.as_ref().map(|cursor| cursor.id) {
            self.release(id)?;
        }
        if self.autocommit() {
            return Ok(Data {
                autocommit: Some(true),
                ..Data::default()
            });
        }
        self.execution("ROLLBACK", &[], true)
    }

    fn close(&mut self) -> Done<()> {
        if self.db.is_null() {
            return Ok(());
        }
        if let Some((_, _, id)) = self.backup {
            self.backup_close(id)?;
        }
        let ids: Vec<i64> = self.blobs.iter().map(|(id, ..)| *id).collect();
        for id in ids {
            self.blob_close(id)?;
        }
        if let Some(id) = self.cursor.as_ref().map(|cursor| cursor.id) {
            self.release(id)?;
        }
        let ids: Vec<i64> = self.prepared.iter().map(|(id, _)| *id).collect();
        for id in ids {
            self.unprepare(id)?;
        }
        self.db = std::ptr::null_mut();
        self.shared
            .interrupt
            .lock()
            .expect("SQLite interrupt lock")
            .take();
        self.classes.clear();
        if let Some(library) = self.library.take() {
            let library = Rc::try_unwrap(library).map_err(|_| Stop::Unexpected)?;
            library
                .close()
                .map_err(|(_, error)| self.library_error(error))?;
        }
        Ok(())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // Queue loss and unwinding must release cursors/BLOBs/backups too.
        let _ = self.close();
    }
}

fn first_cell(reply: &Data) -> String {
    match reply
        .rows
        .as_ref()
        .and_then(|rows| rows.first())
        .and_then(|row| row.first())
    {
        Some(Cell::Integer(value)) => value.to_string(),
        Some(Cell::Floating(value)) => crate::scalar::float_text(*value),
        Some(Cell::Text(value)) => value.clone(),
        Some(Cell::Null) | None => String::new(),
        Some(Cell::Bytes(bytes)) => format!("{bytes:?}"),
    }
}

#[derive(Debug, Clone)]
enum Param {
    Integer(Option<i64>),
    Floating(f64),
    Text(String),
    Bytes(Vec<u8>),
}

// ---- connection ----

type Job = Box<dyn FnOnce(&mut Engine) + Send>;
type Operation = Box<dyn FnOnce(&mut Engine) -> Done<Data> + Send>;

/// Process-local A/B settings, read on first SQLite use, never per parameter.
fn compact_jobs() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::env_switch::enabled_or("SPARROW_CORE_SQLITE_COMPACT_JOBS", true))
}

fn integer_widths() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::env_switch::enabled_or("SPARROW_CORE_SQLITE_INTEGER_WIDTH", true))
}

fn integer_width(value: i64) -> usize {
    if integer_widths() { decimal_width(value) } else { value.to_string().len() }
}

fn decimal_width(value: i64) -> usize {
    let magnitude = value.unsigned_abs();
    (if magnitude == 0 { 1 } else { magnitude.ilog10() as usize + 1 }) + usize::from(value < 0)
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteShared")
            .field("autocommit", &self.autocommit)
            .field("broken", &self.broken)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct Worker {
    /// None once close was queued: the worker exits after closing.
    jobs: Option<mpsc::Sender<Job>>,
    exited: tokio::sync::watch::Receiver<bool>,
}

#[derive(Debug)]
pub(crate) struct Connection {
    options: Options,
    stopped: bool,
    handle_closed: bool,
    worker: Option<Worker>,
    shared: Arc<Shared>,
}
type ConnectionRef = Rc<RefCell<Connection>>;

impl Connection {
    fn broken(&self) -> bool {
        self.shared.broken.load(Ordering::SeqCst)
    }
    fn jobs(&self) -> Option<mpsc::Sender<Job>> {
        self.worker.as_ref().and_then(|w| w.jobs.clone())
    }
}

/// What a worker thread serves: one connection's queue, from its first job to
/// its close.
struct Assignment {
    queue: mpsc::Receiver<Job>,
    exit: tokio::sync::watch::Sender<bool>,
    options: Options,
    shared: Arc<Shared>,
}

/// Worker threads waiting for their next connection (#943). Starting a thread
/// for every connection cost more than opening an in-memory database, so a
/// worker whose connection closed waits here a while for another. An entry is
/// taken and handed its assignment under the lock, so a worker that gives up
/// waiting can tell whether someone already chose it.
struct Pool {
    idle: Mutex<Vec<(u64, mpsc::Sender<Assignment>)>>,
    /// How many workers wait at most, and for how long.
    limit: usize,
    wait: std::time::Duration,
    serial: AtomicU64,
}

static WORKERS: Pool = Pool::new(4, std::time::Duration::from_secs(2));

/// The Engine is created on, and never leaves, its worker thread; each
/// connection gets a fresh one there.
fn spawn_worker(connection: &mut Connection) -> std::io::Result<()> {
    let (jobs, exited) = WORKERS.assign(connection.options.clone(), connection.shared.clone())?;
    connection.worker = Some(Worker {
        jobs: Some(jobs),
        exited,
    });
    Ok(())
}

impl Pool {
    const fn new(limit: usize, wait: std::time::Duration) -> Self {
        Self { idle: Mutex::new(Vec::new()), limit, wait, serial: AtomicU64::new(0) }
    }

    /// A worker for a new connection: a waiting one, else a new thread.
    fn assign(
        &'static self,
        options: Options,
        shared: Arc<Shared>,
    ) -> std::io::Result<(mpsc::Sender<Job>, tokio::sync::watch::Receiver<bool>)> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let (exit, exited) = tokio::sync::watch::channel(false);
        let assignment = Assignment { queue, exit, options, shared };
        if let Some(assignment) = self.hand_to_idle(assignment) {
            std::thread::Builder::new()
                .name("okkama-sqlite".into())
                .spawn(move || self.serve(assignment))?;
        }
        Ok((jobs, exited))
    }

    /// Gives the assignment to a waiting worker; back when none waits.
    fn hand_to_idle(&self, mut assignment: Assignment) -> Option<Assignment> {
        let mut idle = self.idle.lock().expect("SQLite worker list");
        while let Some((_, worker)) = idle.pop() {
            match worker.send(assignment) {
                Ok(()) => return None,
                Err(mpsc::SendError(back)) => assignment = back,
            }
        }
        Some(assignment)
    }

    fn serve(&self, first: Assignment) {
        let serial = self.serial.fetch_add(1, Ordering::Relaxed);
        let (offer, offered) = mpsc::channel::<Assignment>();
        let mut current = Some(first);
        while let Some(assignment) = current.take() {
            let mut engine = Engine::new(assignment.options, assignment.shared);
            // Requests of a session come in bursts (a query is two of them):
            // spin briefly for the next one before the channel puts this
            // thread to sleep, whose wake-up costs more than the work.
            while let Some(job) = next_job(&assignment.queue) {
                job(&mut engine);
            }
            drop(engine);
            let _ = assignment.exit.send(true);
            {
                let mut idle = self.idle.lock().expect("SQLite worker list");
                if idle.len() >= self.limit {
                    return;
                }
                idle.push((serial, offer.clone()));
            }
            // A program that closes a connection often opens the next one at
            // once: spin briefly before sleeping, as next_job does.
            current = match spin_for(&offered).map_or_else(|| offered.recv_timeout(self.wait), Ok) {
                Ok(next) => Some(next),
                Err(_) => self.give_up(serial, &offered),
            };
        }
    }

    /// A worker that waited in vain leaves the list, unless someone chose it
    /// meanwhile: then its assignment is already in the channel (it was sent
    /// under the lock) and it serves that.
    fn give_up(&self, serial: u64, offered: &mpsc::Receiver<Assignment>) -> Option<Assignment> {
        let mut idle = self.idle.lock().expect("SQLite worker list");
        match idle.iter().position(|(id, _)| *id == serial) {
            Some(at) => {
                idle.remove(at);
                None
            }
            None => offered.try_recv().ok(),
        }
    }
}

/// What arrives on queue within about 50 µs of spinning, if anything; without
/// a spin (`crate::io::spins`), what is there already.
fn spin_for<T>(queue: &mpsc::Receiver<T>) -> Option<T> {
    if !crate::io::spins() {
        return queue.try_recv().ok();
    }
    let spin = std::time::Instant::now();
    let mut turns = 0u32;
    loop {
        match queue.try_recv() {
            Ok(item) => return Some(item),
            Err(mpsc::TryRecvError::Disconnected) => return None,
            Err(mpsc::TryRecvError::Empty) => {
                std::hint::spin_loop();
                turns += 1;
                if turns.is_multiple_of(64) && spin.elapsed() >= std::time::Duration::from_micros(50) {
                    return None;
                }
            }
        }
    }
}

fn next_job<T>(queue: &mpsc::Receiver<T>) -> Option<T> {
    let spin = std::time::Instant::now();
    let mut turns = 0u32;
    loop {
        match queue.try_recv() {
            Ok(job) => {
                okkama_devtrace::count!("runtime", if turns == 0 { "sqlite queue ready" } else { "sqlite spin hit" });
                return Some(job);
            },
            Err(mpsc::TryRecvError::Disconnected) => return None,
            Err(mpsc::TryRecvError::Empty) => {
                std::hint::spin_loop();
                turns += 1;
                // Reading the clock costs more than a turn; look every 64.
                if !crate::io::spins()
                    || (turns.is_multiple_of(64) && spin.elapsed() >= std::time::Duration::from_micros(50))
                {
                    okkama_devtrace::count!("runtime", "sqlite recv entered");
                    let job = queue.recv().ok();
                    if job.is_some() {
                        okkama_devtrace::count!("runtime", "sqlite recv job");
                    }
                    return job;
                }
            }
        }
    }
}

/// Run an operation, `number` from `Shared::submit` (or `UNCANCELLABLE`).
fn perform(engine: &mut Engine, number: u64, operation: impl FnOnce(&mut Engine) -> Done<Data>) -> (bool, Data) {
    let _audit = crate::sqlite_audit::enter(9);
    okkama_devtrace::count!("runtime", "sqlite jobs performed");
    engine.waits.operation.set(number);
    let outcome = operation(engine);
    let (ok, data) = match outcome {
        Ok(data) => (true, data),
        // #1522: the cancellation ended the wait for a lock, which SQLite reports as busy.
        Err(Stop::Sqlite { kind: "busy", autocommit, .. }) if engine.cancelled() => (
            false,
            Data {
                kind: Some("cancelled".into()),
                code: Some("SQLITE_9".into()),
                message: Some(sqlite_message(std::ptr::null_mut(), 9)),
                autocommit: Some(autocommit),
                ..Data::default()
            },
        ),
        Err(Stop::Sqlite {
            kind,
            code,
            message,
            autocommit,
        }) => (
            false,
            Data {
                kind: Some(kind.into()),
                code: Some(code),
                message: Some(message),
                autocommit: Some(autocommit),
                ..Data::default()
            },
        ),
        Err(Stop::Unexpected) => (
            false,
            Data {
                kind: Some("unexpected".into()),
                code: Some("SQLITE_WORKER_FAILURE".into()),
                ..Data::default()
            },
        ),
    };
    engine.waits.operation.set(UNCANCELLABLE);
    if let Some(autocommit) = data.autocommit {
        engine.shared.autocommit.store(autocommit, Ordering::SeqCst);
    }
    (ok, data)
}

/// Queue an owned service operation without awaiting it, using the selected job representation.
/// An operation or queue-send failure marks the connection broken; an already stopped connection is left alone.
fn maintenance_owned<F>(state: &ConnectionRef, operation: F) -> bool
where F: FnOnce(&mut Engine) -> Done<Data> + Send + 'static,
{
    if compact_jobs() {
        maintenance_inner(state, operation)
    } else {
        let operation = {
            let _audit = crate::sqlite_audit::enter(3);
            Box::new(operation) as Operation
        };
        maintenance(state, operation)
    }
}

fn maintenance(state: &ConnectionRef, operation: Operation) -> bool {
    maintenance_inner(state, operation)
}

fn maintenance_inner<F>(state: &ConnectionRef, operation: F) -> bool
where F: FnOnce(&mut Engine) -> Done<Data> + Send + 'static,
{
    let connection = state.borrow();
    if connection.stopped {
        return true;
    }
    let Some(jobs) = connection.jobs() else {
        return true;
    };
    let shared = connection.shared.clone();
    okkama_devtrace::count!("runtime", "sqlite maintenance queued");
    let job: Job = {
        let _audit = crate::sqlite_audit::enter(4);
        Box::new(move |engine| {
            if !perform(engine, UNCANCELLABLE, operation).0 {
                shared.broken.store(true, Ordering::SeqCst);
            }
        })
    };
    if jobs.send(job).is_err() {
        connection.shared.broken.store(true, Ordering::SeqCst);
    }
    true
}

/// A cancelled operation that still succeeded releases what it acquired.
fn cleanup_cancelled(state: &ConnectionRef, op: &str, data: &Data) {
    let Some(id) = data.id else {
        return;
    };
    let operation: Operation = match op {
        "rows" | "prepared_rows" => {
            Box::new(move |engine| engine.release(id).map(|()| Data::default()))
        }
        "prepare" => Box::new(move |engine| engine.unprepare(id)),
        "blob_open" => Box::new(move |engine| engine.blob_close(id)),
        "backup_open" => Box::new(move |engine| engine.backup_close(id)),
        _ => return,
    };
    maintenance(state, operation);
}

struct ReplyOutput(bool, Data);
impl Output for ReplyOutput {
    fn publish(self: Box<Self>, heap: &mut Heap) -> Result<Slot, crate::natives::Refusal> {
        let _audit = crate::sqlite_audit::enter(10);
        let reply = Rc::new(Reply {
            ok: self.0,
            data: RefCell::new(self.1),
            closed: std::cell::Cell::new(false),
        });
        Ok(Slot {
            tag: HANDLE,
            bits: heap.handles.allocate(Handle::SqliteReply(reply))?,
        })
    }
}
struct Flag(bool);
impl Output for Flag {
    fn publish(self: Box<Self>, _heap: &mut Heap) -> Result<Slot, crate::natives::Refusal> {
        Ok(Slot::boolean(self.0))
    }
}

const KINDS: [&str; 7] = [
    "null_value",
    "boolean",
    "integer",
    "floating",
    "decimal",
    "text",
    "bytes",
];

pub(crate) fn handles(native: Native) -> bool {
    native.symbol().starts_with("runtime/database@1::sqlite_")
}

impl Heap {
    pub(crate) fn native_sqlite(&mut self, n: Native, a: &[Slot]) -> Result<Outcome, Error> {
        #[cfg(feature = "sqlite-audit")]
        let _audit = crate::sqlite_audit::enter(if n.symbol().contains("::sqlite_reply_") { 11 } else { 2 });
        match self.sqlite_execute(n, a) {
            Ok(value) => Ok(Outcome::Value(value)),
            Err(ProviderError::Engine(error)) => Err(error),
            Err(ProviderError::Native(error)) => {
                let payload = self.native_failure_new(error)?;
                self.failure_new(crate::host::FailureKind::Native(payload))
                    .map(Outcome::Failure)
            }
        }
    }

    fn sqlite_state(&self, n: Native, v: Slot) -> Result<ConnectionRef, ProviderError> {
        if v.kind() == HANDLE
            && let Handle::Sqlite(state) = self.handles.get(v.bits)? {
                return Ok(state.clone());
            }
        Err(ProviderError::Native(fail(
            n,
            "invalid_input",
            "Invalid SQLite state",
        )))
    }

    fn sqlite_connection(&self, n: Native, v: Slot) -> Result<ConnectionRef, ProviderError> {
        let state = self.sqlite_state(n, v)?;
        if state.borrow().handle_closed {
            return Err(ProviderError::Native(fail(
                n,
                "already_closed",
                "Native handle is already closed",
            )));
        }
        Ok(state)
    }

    fn sqlite_reply(&self, n: Native, v: Slot) -> Result<Rc<Reply>, ProviderError> {
        let reply = if v.kind() == HANDLE {
            match self.handles.get(v.bits)? {
                Handle::SqliteReply(reply) => Some(reply.clone()),
                _ => None,
            }
        } else {
            None
        };
        let reply = reply.ok_or_else(|| {
            ProviderError::Native(fail(n, "invalid_input", "Invalid SQLite reply"))
        })?;
        if reply.closed.get() {
            return Err(ProviderError::Native(fail(
                n,
                "already_closed",
                "Native handle is already closed",
            )));
        }
        Ok(reply)
    }

    fn sqlite_failed(&mut self, failure: NativeFailure) -> Result<Slot, Error> {
        self.native_io(async move { Err::<Flag, _>(failure) })
    }

    fn sqlite_ready(&mut self, value: bool) -> Result<Slot, Error> {
        self.native_io(async move { Ok(Flag(value)) })
    }

    /// An operation on the connection worker, delivered as a native I/O Future.
    /// Cancellation interrupts SQLite and waits for the worker's reply; a reply
    /// that still succeeded releases its cursor, statement, BLOB or backup.
    fn sqlite_request_owned<F>(
        &mut self, n: Native, state: &ConnectionRef, op: &'static str, operation: F,
    ) -> Result<Slot, Error>
    where F: FnOnce(&mut Engine) -> Done<Data> + Send + 'static,
    {
        if compact_jobs() {
            self.sqlite_request_inner(n, state, op, operation)
        } else {
            let operation = {
                let _audit = crate::sqlite_audit::enter(3);
                Box::new(operation) as Operation
            };
            self.sqlite_request(n, state, op, operation)
        }
    }

    fn sqlite_request(
        &mut self,
        n: Native,
        state: &ConnectionRef,
        op: &'static str,
        operation: Operation,
    ) -> Result<Slot, Error> {
        self.sqlite_request_inner(n, state, op, operation)
    }

    fn sqlite_request_inner<F>(
        &mut self, n: Native, state: &ConnectionRef, op: &'static str, operation: F,
    ) -> Result<Slot, Error>
    where F: FnOnce(&mut Engine) -> Done<Data> + Send + 'static,
    {
        let (jobs, shared) = {
            let connection = state.borrow();
            if connection.stopped || connection.broken() {
                drop(connection);
                return self.sqlite_failed(fail(
                    n,
                    "already_closed",
                    "SQLite connection is closed",
                ));
            }
            if connection.worker.is_none() {
                drop(connection);
                return self.sqlite_failed(fail(
                    n,
                    "invalid_input",
                    "SQLite connection is not acquired",
                ));
            }
            (connection.jobs(), connection.shared.clone())
        };
        okkama_devtrace::count!("runtime", format!("sqlite request {op}"));
        let (reply, receiver) = {
            let _audit = crate::sqlite_audit::enter(5);
            tokio::sync::oneshot::channel::<(bool, Data)>()
        };
        let number = shared.submit();
        let job: Job = {
            let _audit = crate::sqlite_audit::enter(4);
            Box::new(move |engine| {
                let result = perform(engine, number, operation);
                let _audit = crate::sqlite_audit::enter(14);
                okkama_devtrace::count!("runtime", "sqlite replies posted");
                let _ = reply.send(result);
            })
        };
        if jobs.is_none_or(|jobs| jobs.send(job).is_err()) {
            return self.sqlite_failed(fail(n, "already_closed", "SQLite connection is closed"));
        }
        let receiver = {
            let _audit = crate::sqlite_audit::enter(6);
            Rc::new(RefCell::new(Some(receiver)))
        };
        let body = {
            let receiver = receiver.clone();
            let shared = shared.clone();
            async move {
                let delivered = std::future::poll_fn(|cx| match receiver.borrow_mut().as_mut() {
                    Some(receiver) => {
                        let result = std::pin::Pin::new(receiver).poll(cx);
                        if result.is_pending() {
                            okkama_devtrace::count!("runtime", "sqlite reply pending polls");
                        }
                        result.map(Result::ok)
                    },
                    None => std::task::Poll::Ready(None),
                })
                .await;
                match delivered {
                    Some((ok, data)) => {
                        okkama_devtrace::count!("runtime", "sqlite replies received");
                        Ok(ReplyOutput(ok, data))
                    },
                    None => {
                        shared.broken.store(true, Ordering::SeqCst);
                        Err(fail(n, "connection_reset", "SQLite worker lost"))
                    }
                }
            }
        };
        let state = state.clone();
        let _cancel_audit = crate::sqlite_audit::enter(7);
        let cancel: CancelHook = Box::new(move || {
            Box::pin(async move {
                shared.cancel(number);
                let handle = shared
                    .interrupt
                    .lock()
                    .expect("SQLite interrupt lock")
                    .clone();
                if let Some(handle) = handle {
                    // rusqlite synchronizes interruption with connection closure.
                    handle.interrupt();
                }
                let pending = receiver.borrow_mut().take();
                if let Some(pending) = pending {
                    match pending.await {
                        Ok((true, data)) => cleanup_cancelled(&state, op, &data),
                        Ok((false, _)) => {}
                        Err(_) => shared.broken.store(true, Ordering::SeqCst),
                    }
                }
                Ok(())
            })
        });
        drop(_cancel_audit);
        self.native_io_threaded(body, Some(cancel))
    }

    fn sqlite_settled(&mut self, state: ConnectionRef) -> Result<Slot, Error> {
        let (jobs, mut exited, stopped) = {
            let mut connection = state.borrow_mut();
            if connection.handle_closed {
                drop(connection);
                return self.sqlite_ready(true);
            }
            let Some(worker) = &connection.worker else {
                if connection.stopped {
                    connection.handle_closed = true;
                }
                drop(connection);
                return self.sqlite_ready(true);
            };
            (
                worker.jobs.clone(),
                worker.exited.clone(),
                connection.stopped,
            )
        };
        if !stopped
            && let Some(jobs) = jobs {
                // A FIFO barrier behind every previously queued operation.
                let (done, barrier) = tokio::sync::oneshot::channel::<()>();
                let _ = jobs.send(Box::new(move |_engine| {
                    let _ = done.send(());
                }));
                return self.native_io_threaded(async move {
                    let _ = barrier.await;
                    let mut connection = state.borrow_mut();
                    if connection.stopped {
                        connection.handle_closed = true;
                    }
                    Ok(Flag(true))
                }, None);
            }
        self.native_io(async move {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                exited.wait_for(|done| *done),
            )
            .await;
            let mut connection = state.borrow_mut();
            if connection.stopped {
                connection.handle_closed = true;
            }
            Ok(Flag(true))
        })
    }

    fn sqlite_int(&self, n: Native, v: Slot) -> Result<i64, ProviderError> {
        self.int64(v)?.ok_or_else(|| {
            ProviderError::Native(fail(n, "invalid_input", "Invalid SQLite integer"))
        })
    }

    fn sqlite_text(&self, n: Native, v: Slot, path: bool) -> Result<String, ProviderError> {
        let data = self.native_bytes(v)?;
        let text = strict(&data)
            .filter(|text| {
                !text.contains('\0') && data.len() <= if path { 4096 } else { 1_048_576 }
            })
            .ok_or_else(|| {
                ProviderError::Native(fail(n, "invalid_input", "Invalid SQLite text"))
            })?;
        Ok(text)
    }

    fn sqlite_path(&mut self, text: &str) -> Result<String, Error> {
        let path = std::path::PathBuf::from(text);
        let path = if path.is_absolute() {
            path
        } else {
            self.working_directory()?.join(path)
        };
        Ok(path.to_string_lossy().into_owned())
    }

    /// The kind-code parameters of `sqlite_execution`, `sqlite_rows` and their
    /// prepared twins. No std module calls these since 42f88cd21 (std binds
    /// with `*_cells`); they stay as declared in `runtime/database` (#1012).
    fn sqlite_params(
        &self,
        n: Native,
        tags: Slot,
        payloads: Slot,
    ) -> Result<Vec<(&'static str, Param)>, NativeFailure> {
        let invalid = |message: &str| fail(n, "invalid_input", message);
        let tags = self
            .elements(tags)
            .map_err(|_| invalid("Invalid SQLite bindings"))?;
        let payloads = self
            .elements(payloads)
            .map_err(|_| invalid("Invalid SQLite bindings"))?;
        if tags.len() != payloads.len() || tags.len() > 1024 {
            return Err(invalid("Invalid SQLite bindings"));
        }
        let mut out = Vec::with_capacity(tags.len());
        let mut used = 0usize;
        for (tag, payload) in tags.into_iter().zip(payloads) {
            let Some(tag) = self
                .integer(tag)
                .ok()
                .and_then(|t| t.to_i64())
                .filter(|tag| (0..=6).contains(tag))
            else {
                return Err(invalid("Invalid SQLite binding kind"));
            };
            let data = self
                .native_bytes(payload)
                .map_err(|_| invalid("Invalid SQLite bindings"))?;
            used += data.len();
            if used > 8_388_608 {
                return Err(fail(n, "resource_exhausted", "SQLite binding byte budget"));
            }
            let value = if tag == 6 {
                Param::Bytes(data)
            } else {
                Param::Text(
                    strict(&data).ok_or_else(|| invalid("Invalid SQLite binding encoding"))?,
                )
            };
            out.push((KINDS[tag as usize], value));
        }
        Ok(out)
    }

    /// Copy only owned typed payloads to the worker; no VM value crosses threads.
    fn sqlite_cell_params(
        &self,
        n: Native,
        value: Slot,
    ) -> Result<Vec<(&'static str, Param)>, NativeFailure> {
        use crate::host::native_db::Cell as DbCell;
        let _audit = crate::sqlite_audit::enter(1);
        let invalid = || fail(n, "invalid_input", "Invalid SQLite bindings");
        let cells = self.elements(value).map_err(|_| invalid())?;
        if cells.len() > 1024 {
            return Err(invalid());
        }
        let mut used = 0usize;
        let mut params = Vec::with_capacity(cells.len());
        for value in cells {
            let cell = self.db_cell(value).map_err(|_| invalid())?;
            let (width, payload) = match cell {
                DbCell::Null => (0, Param::Text(String::new())),
                DbCell::Boolean(value) => (1, Param::Integer(Some(i64::from(*value)))),
                DbCell::Integer(value) => {
                    let integer = value.to_i64();
                    let width = if integer_widths() {
                        integer.map_or_else(|| value.to_string().len(), decimal_width)
                    } else { value.to_string().len() };
                    (width, Param::Integer(integer))
                },
                DbCell::Floating(value) => (float_width(*value), Param::Floating(*value)),
                DbCell::Decimal(value) | DbCell::Text(value) => {
                    (value.len(), Param::Text(value.to_string()))
                }
                DbCell::Bytes(value) => (value.len(), Param::Bytes(value.to_vec())),
            };
            used += width;
            if used > 8_388_608 {
                return Err(fail(n, "resource_exhausted", "SQLite binding byte budget"));
            }
            params.push((KINDS[cell.kind() as usize], payload));
        }
        Ok(params)
    }

    fn sqlite_texts(&mut self, values: impl IntoIterator<Item = String>) -> Result<Slot, Error> {
        let values = values
            .into_iter()
            .map(|s| self.allocate_text(s))
            .collect::<Result<Vec<_>, _>>()?;
        self.allocate_array(values)
    }

    fn sqlite_execute(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        use Native::*;
        let yes = Slot::boolean(true);
        // Asynchronous operations report argument failures through their Future.
        macro_rules! future {
            ($body:expr) => {
                match (|| -> Result<Slot, ProviderError> { $body })() {
                    Err(ProviderError::Native(failure)) => Ok(self.sqlite_failed(failure)?),
                    other => other,
                }
            };
        }
        match n {
            DatabaseSqliteCreate => {
                let path = self.native_bytes(a[0])?;
                let (read_only, create, foreign) = (a[1].bits != 0, a[2].bits != 0, a[3].bits != 0);
                let busy = self
                    .int64(a[4])?
                    .filter(|b| (0..=60000).contains(b));
                let journal = self.text(a[5])?.to_owned();
                let memory = a[6].bits != 0;
                let invalid = path.len() > 4096
                    || path.contains(&0)
                    || busy.is_none()
                    || (read_only && create)
                    || !matches!(journal.as_str(), "default" | "delete" | "wal" | "memory");
                if invalid {
                    return Err(ProviderError::Native(fail(
                        n,
                        "invalid_input",
                        "Invalid SQLite options",
                    )));
                }
                let Some(text) = strict(&path).filter(|text| memory || !text.is_empty()) else {
                    return Err(ProviderError::Native(fail(
                        n,
                        "invalid_input",
                        "SQLite path must be UTF8",
                    )));
                };
                let path = if memory {
                    ":memory:".into()
                } else {
                    self.sqlite_path(&text)?
                };
                let connection = Connection {
                    options: Options {
                        path,
                        read_only,
                        create,
                        foreign_keys: foreign,
                        busy_ms: busy.unwrap_or(0) as c_int,
                        journal,
                    },
                    stopped: false,
                    handle_closed: false,
                    worker: None,
                    shared: Arc::new(Shared {
                        autocommit: AtomicBool::new(true),
                        ..Shared::default()
                    }),
                };
                Ok(Slot {
                    tag: HANDLE,
                    bits: self
                        .handles
                        .allocate(Handle::Sqlite(Rc::new(RefCell::new(connection))))?,
                })
            }
            DatabaseSqliteConnect => future!({
                let state = self.sqlite_connection(n, a[0])?;
                if state.borrow().worker.is_some() {
                    return Err(ProviderError::Native(fail(
                        n,
                        "invalid_input",
                        "SQLite connection already acquired",
                    )));
                }
                spawn_worker(&mut state.borrow_mut()).map_err(|_| {
                    ProviderError::Native(fail(
                        n,
                        "resource_exhausted",
                        "SQLite worker unavailable",
                    ))
                })?;
                Ok(self.sqlite_request(
                    n,
                    &state,
                    "open",
                    Box::new(|engine| {
                        engine.open()?;
                        Ok(Data {
                            autocommit: Some(true),
                            ..Data::default()
                        })
                    }),
                )?)
            }),
            DatabaseSqliteExecution | DatabaseSqliteRows => future!({
                let rows = n == DatabaseSqliteRows;
                let state = self.sqlite_connection(n, a[0])?;
                let sql = self.sqlite_text(n, a[1], false)?;
                if sql.is_empty() {
                    return Err(ProviderError::Native(fail(
                        n,
                        "invalid_input",
                        "Invalid SQLite SQL",
                    )));
                }
                let params = self
                    .sqlite_params(n, a[2], a[3])
                    .map_err(ProviderError::Native)?;
                let operation: Operation = if rows {
                    Box::new(move |engine| {
                        let opened = engine.rows_sql(&sql, &params);
                        engine.rows_with_page(opened)
                    })
                } else {
                    Box::new(move |engine| engine.execution(&sql, &params, false))
                };
                Ok(self.sqlite_request(
                    n,
                    &state,
                    if rows { "rows" } else { "execution" },
                    operation,
                )?)
            }),
            DatabaseSqliteExecutionCells
            | DatabaseSqliteRowsCells
            | DatabaseSqlitePreparedExecutionCells
            | DatabaseSqlitePreparedRowsCells => future!({
                let rows = matches!(n, DatabaseSqliteRowsCells | DatabaseSqlitePreparedRowsCells);
                let prepared = matches!(
                    n,
                    DatabaseSqlitePreparedExecutionCells | DatabaseSqlitePreparedRowsCells
                );
                let state = self.sqlite_connection(n, a[0])?;
                let params = self
                    .sqlite_cell_params(n, a[2])
                    .map_err(ProviderError::Native)?;
                let op = match (prepared, rows) {
                    (false, false) => "execution", (false, true) => "rows",
                    (true, false) => "prepared_execution", (true, true) => "prepared_rows",
                };
                if prepared {
                    let id = self
                        .int64(a[1])?
                        .filter(|id| *id >= 1)
                        .ok_or_else(|| {
                            ProviderError::Native(fail(
                                n,
                                "invalid_input",
                                "Invalid SQLite statement",
                            ))
                        })?;
                    Ok(self.sqlite_request_owned(n, &state, op, move |engine| {
                        let statement = engine.take_prepared(id)?;
                        if rows {
                            let opened = engine.rows(statement, &params);
                            engine.rows_with_page(opened)
                        } else {
                            engine.execute(statement, &params)
                        }
                    })?)
                } else {
                    let sql = self.text(a[1])?.to_owned();
                    if sql.is_empty() || sql.contains('\0') || sql.len() > 1_048_576 {
                        return Err(ProviderError::Native(fail(
                            n,
                            "invalid_input",
                            "Invalid SQLite SQL",
                        )));
                    }
                    Ok(self.sqlite_request_owned(n, &state, op, move |engine| {
                        if rows {
                            {
                                let opened = engine.rows_sql(&sql, &params);
                                engine.rows_with_page(opened)
                            }
                        } else {
                            engine.execution(&sql, &params, false)
                        }
                    })?)
                }
            }),
            DatabaseSqlitePrepare => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let sql = self.sqlite_text(n, a[1], false)?;
                Ok(self.sqlite_request(
                    n,
                    &state,
                    "prepare",
                    Box::new(move |engine| engine.prepare_statement(&sql)),
                )?)
            }),
            DatabaseSqlitePreparedExecution | DatabaseSqlitePreparedRows => future!({
                let rows = n == DatabaseSqlitePreparedRows;
                let state = self.sqlite_connection(n, a[0])?;
                let id = self
                    .int64(a[1])?
                    .filter(|id| *id >= 1)
                    .ok_or_else(|| {
                        ProviderError::Native(fail(n, "invalid_input", "Invalid SQLite bindings"))
                    })?;
                let params = self
                    .sqlite_params(n, a[2], a[3])
                    .map_err(ProviderError::Native)?;
                let operation: Operation = Box::new(move |engine| {
                    let statement = engine.take_prepared(id)?;
                    if rows {
                        let opened = engine.rows(statement, &params);
                        engine.rows_with_page(opened)
                    } else {
                        engine.execute(statement, &params)
                    }
                });
                Ok(self.sqlite_request(
                    n,
                    &state,
                    if rows {
                        "prepared_rows"
                    } else {
                        "prepared_execution"
                    },
                    operation,
                )?)
            }),
            DatabaseSqliteUnprepare
            | DatabaseSqliteRelease
            | DatabaseSqliteBlobClose
            | DatabaseSqliteBackupClose => {
                let id = self.sqlite_int(n, a[1])?;
                let state = self.sqlite_connection(n, a[0])?;
                let operation = move |engine: &mut Engine| match n {
                    DatabaseSqliteUnprepare => engine.unprepare(id),
                    DatabaseSqliteRelease => engine.release(id).map(|()| Data::default()),
                    DatabaseSqliteBlobClose => engine.blob_close(id),
                    _ => engine.backup_close(id),
                };
                Ok(Slot::boolean(maintenance_owned(&state, operation)))
            }
            DatabaseSqliteRollback => {
                let state = self.sqlite_connection(n, a[0])?;
                Ok(Slot::boolean(maintenance(
                    &state,
                    Box::new(|engine| engine.rollback()),
                )))
            }
            DatabaseSqliteBlobOpen => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let (database, table, column, row) = (
                    self.text(a[1])?.to_owned(),
                    self.text(a[2])?.to_owned(),
                    self.text(a[3])?.to_owned(),
                    self.text(a[4])?.to_owned(),
                );
                let writable = a[5].bits != 0;
                Ok(self.sqlite_request(
                    n,
                    &state,
                    "blob_open",
                    Box::new(move |engine| {
                        engine.blob_open(&database, &table, &column, &row, writable)
                    }),
                )?)
            }),
            DatabaseSqliteBlobRead => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let blob = self.sqlite_int(n, a[1])?;
                let offset = self.text(a[2])?.to_owned();
                let size = self
                    .int64(a[3])?
                    .filter(|size| i32::try_from(*size).is_ok())
                    .unwrap_or(-1);
                Ok(self.sqlite_request(
                    n,
                    &state,
                    "blob_read",
                    Box::new(move |engine| engine.blob_read(blob, &offset, size)),
                )?)
            }),
            DatabaseSqliteBlobWrite => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let data = self.native_bytes(a[3])?;
                if data.len() > 65536 {
                    return Err(ProviderError::Native(fail(
                        n,
                        "resource_exhausted",
                        "SQLite blob byte budget",
                    )));
                }
                let blob = self.int64(a[1])?.unwrap_or(0);
                let offset = self.text(a[2])?.to_owned();
                Ok(self.sqlite_request(
                    n,
                    &state,
                    "blob_write",
                    Box::new(move |engine| engine.blob_write(blob, &offset, &data)),
                )?)
            }),
            DatabaseSqliteBackupOpen => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let path = self.sqlite_text(n, a[1], true)?;
                let path = self.sqlite_path(&path)?;
                Ok(self.sqlite_request(
                    n,
                    &state,
                    "backup_open",
                    Box::new(move |engine| engine.backup_open(&path)),
                )?)
            }),
            DatabaseSqliteBackupStep => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let backup = self.sqlite_int(n, a[1])?;
                let pages = self
                    .int64(a[2])?
                    .filter(|pages| i32::try_from(*pages).is_ok())
                    .unwrap_or(-1);
                Ok(self.sqlite_request(
                    n,
                    &state,
                    "backup_step",
                    Box::new(move |engine| engine.backup_step(backup, pages)),
                )?)
            }),
            DatabaseSqliteScript | DatabaseSqliteControl => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let sql = self.sqlite_text(n, a[1], false)?;
                let script = n == DatabaseSqliteScript;
                let operation: Operation = if script {
                    Box::new(move |engine| engine.script(&sql))
                } else {
                    Box::new(move |engine| {
                        let allowed = matches!(
                            sql.as_str(),
                            "BEGIN DEFERRED"
                                | "BEGIN IMMEDIATE"
                                | "BEGIN EXCLUSIVE"
                                | "COMMIT"
                                | "ROLLBACK"
                        );
                        if !allowed {
                            return Err(Stop::Unexpected);
                        }
                        engine.execution(&sql, &[], true)
                    })
                };
                Ok(self.sqlite_request(
                    n,
                    &state,
                    if script { "script" } else { "control" },
                    operation,
                )?)
            }),
            DatabaseSqliteFetch => future!({
                let state = self.sqlite_connection(n, a[0])?;
                let invalid = || {
                    ProviderError::Native(fail(
                        n,
                        "invalid_input",
                        "Invalid SQLite fetch coordinates",
                    ))
                };
                let id = self
                    .int64(a[1])?
                    .filter(|id| *id >= 1)
                    .ok_or_else(invalid)?;
                let maximum = self
                    .int64(a[2])?
                    .filter(|m| (1..=64).contains(m))
                    .ok_or_else(invalid)?;
                Ok(self.sqlite_request_owned(
                    n,
                    &state,
                    "fetch",
                    move |engine| engine.fetch(id, maximum),
                )?)
            }),
            DatabaseSqliteClose => {
                let state = self.sqlite_state(n, a[0])?;
                let mut connection = state.borrow_mut();
                if connection.handle_closed || connection.stopped {
                    return Ok(yes);
                }
                connection.stopped = true;
                if let Some(worker) = &mut connection.worker
                    && let Some(jobs) = worker.jobs.take() {
                        // Closing at shutdown: a refusal is no longer observable.
                        let _ = jobs.send(Box::new(|engine| {
                            let _ = engine.close();
                        }));
                        // Dropping the queue lets the worker exit after closing.
                    }
                Ok(yes)
            }
            DatabaseSqliteClosed => {
                let state = self.sqlite_state(n, a[0])?;
                let connection = state.borrow();
                Ok(Slot::boolean(
                    connection.handle_closed || connection.stopped || connection.broken(),
                ))
            }
            DatabaseSqliteSettled => {
                let state = self.sqlite_state(n, a[0])?;
                Ok(self.sqlite_settled(state)?)
            }
            DatabaseSqliteAutocommit => {
                let state = self.sqlite_connection(n, a[0])?;
                let autocommit = state.borrow().shared.autocommit.load(Ordering::SeqCst);
                Ok(Slot::boolean(autocommit))
            }
            DatabaseSqliteReplyOk => Ok(Slot::boolean(self.sqlite_reply(n, a[0])?.ok)),
            DatabaseSqliteReplyId => {
                let reply = self.sqlite_reply(n, a[0])?;
                let id = reply.data.borrow().id.unwrap_or(0);
                Ok(Slot::small(id))
            }
            DatabaseSqliteReplyEof => {
                Ok(Slot::boolean(self.sqlite_reply(n, a[0])?.data.borrow().eof))
            }
            DatabaseSqliteReplyCount => {
                let reply = self.sqlite_reply(n, a[0])?;
                let count = reply.data.borrow().rows.as_ref().map_or(0, Vec::len);
                Ok(Slot::small(count as i64))
            }
            // A result page as flat columns (row-major): kinds, then per cell an
            // integer value or the ordinal of the cell in its typed array.
            DatabaseSqliteReplyKinds
            | DatabaseSqliteReplyValues
            | DatabaseSqliteReplyFloats
            | DatabaseSqliteReplyTexts
            | DatabaseSqliteReplyBlobs
            | DatabaseSqliteReplyRowBytes => {
                let reply = self.sqlite_reply(n, a[0])?;
                let data = reply.data.borrow();
                let rows: &[Vec<Cell>] = if reply.ok { data.rows.as_deref().unwrap_or(&[]) } else { &[] };
                let cells = rows.iter().flatten();
                let value = match n {
                    DatabaseSqliteReplyKinds => {
                        let kinds = cells
                            .map(|cell| {
                                Slot::small(match cell {
                                    Cell::Null => 0,
                                    Cell::Integer(_) => 2,
                                    Cell::Floating(_) => 3,
                                    Cell::Text(_) => 5,
                                    Cell::Bytes(_) => 6,
                                })
                            })
                            .collect();
                        self.allocate_array(kinds)?
                    }
                    DatabaseSqliteReplyValues => {
                        let (mut floats, mut texts, mut blobs) = (0, 0, 0);
                        let values = cells
                            .map(|cell| {
                                let ordinal = |n: &mut i64| {
                                    *n += 1;
                                    *n - 1
                                };
                                Slot::small(match cell {
                                    Cell::Null => 0,
                                    Cell::Integer(v) => *v,
                                    Cell::Floating(_) => ordinal(&mut floats),
                                    Cell::Text(_) => ordinal(&mut texts),
                                    Cell::Bytes(_) => ordinal(&mut blobs),
                                })
                            })
                            .collect();
                        self.allocate_array(values)?
                    }
                    DatabaseSqliteReplyFloats => {
                        let floats = cells
                            .filter_map(|cell| match cell {
                                Cell::Floating(v) => Some(Slot { tag: FLOAT, bits: v.to_bits() }),
                                _ => None,
                            })
                            .collect();
                        self.allocate_array(floats)?
                    }
                    DatabaseSqliteReplyTexts => {
                        let texts: Vec<String> = cells
                            .filter_map(|cell| match cell {
                                Cell::Text(v) => Some(v.clone()),
                                _ => None,
                            })
                            .collect();
                        drop(data);
                        let slots = texts.into_iter().map(|t| self.allocate_text(t)).collect::<Result<_, _>>()?;
                        return Ok(self.allocate_array(slots)?);
                    }
                    DatabaseSqliteReplyBlobs => {
                        let blobs: Vec<Vec<u8>> = cells
                            .filter_map(|cell| match cell {
                                Cell::Bytes(v) => Some(v.clone()),
                                _ => None,
                            })
                            .collect();
                        drop(data);
                        let slots = blobs.into_iter().map(|b| self.native_byte_array(b)).collect::<Result<_, _>>()?;
                        return Ok(self.allocate_array(slots)?);
                    }
                    _ => {
                        // The widest row in the bytes `db_cells_bytes` counts.
                        let widest = rows
                            .iter()
                            .map(|row| {
                                row.iter()
                                    .map(|cell| match cell {
                                        Cell::Null => 0,
                                        Cell::Integer(v) => integer_width(*v),
                                        Cell::Floating(v) => float_width(*v),
                                        Cell::Text(v) => v.len(),
                                        Cell::Bytes(v) => v.len(),
                                    })
                                    .sum::<usize>()
                            })
                            .max()
                            .unwrap_or(0);
                        Slot::small(widest as i64)
                    }
                };
                Ok(value)
            }
            // [kind, code, message] of a failed first page, or empty (see
            // `rows_with_page`).
            DatabaseSqliteReplyDeferred => {
                let reply = self.sqlite_reply(n, a[0])?;
                let deferred = reply.data.borrow().deferred.clone();
                let slots = match deferred {
                    Some((kind, code, message)) => vec![
                        self.allocate_text(kind)?,
                        self.allocate_text(code)?,
                        self.allocate_text(message)?,
                    ],
                    None => Vec::new(),
                };
                Ok(self.allocate_array(slots)?)
            }
            DatabaseSqliteReplyAffectedKnown => {
                let reply = self.sqlite_reply(n, a[0])?;
                let known = matches!(reply.data.borrow().affected, Some(Some(_)));
                Ok(Slot::boolean(known))
            }
            DatabaseSqliteReplyAffected => {
                let reply = self.sqlite_reply(n, a[0])?;
                let affected = reply
                    .data
                    .borrow()
                    .affected
                    .clone()
                    .flatten()
                    .unwrap_or_else(|| "0".into());
                Ok(self.allocate_text(affected)?)
            }
            DatabaseSqliteReplyInfo => {
                let reply = self.sqlite_reply(n, a[0])?;
                let flag = |value: bool| if value { "1" } else { "0" }.to_string();
                let entries = {
                    let data = reply.data.borrow();
                    [
                        ("ok", flag(reply.ok)),
                        ("code", data.code.clone().unwrap_or_default()),
                        ("kind", data.kind.clone().unwrap_or_default()),
                        ("message", data.message.clone().unwrap_or_default()),
                        (
                            "affected_known",
                            flag(matches!(data.affected, Some(Some(_)))),
                        ),
                        (
                            "affected",
                            data.affected
                                .clone()
                                .flatten()
                                .unwrap_or_else(|| "0".into()),
                        ),
                        ("id", data.id.unwrap_or(0).to_string()),
                        ("eof", flag(data.eof)),
                        ("rows", data.rows.as_ref().map_or(0, Vec::len).to_string()),
                        ("autocommit", flag(data.autocommit.unwrap_or(true))),
                        ("size", data.size.unwrap_or(0).to_string()),
                        ("done", flag(data.done)),
                        ("busy", flag(data.busy)),
                        ("copies", data.copies.unwrap_or(0).to_string()),
                        ("total", data.total.unwrap_or(0).to_string()),
                        ("deferred_kind", data.deferred.as_ref().map_or_else(String::new, |d| d.0.clone())),
                        ("deferred_code", data.deferred.as_ref().map_or_else(String::new, |d| d.1.clone())),
                        ("deferred_message", data.deferred.as_ref().map_or_else(String::new, |d| d.2.clone())),
                    ]
                };
                let mut slots = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    slots.push((self.allocate_text(key.into())?, self.allocate_text(value)?));
                }
                Ok(self.map_new(slots.into_iter())?)
            }
            DatabaseSqliteReplyNames | DatabaseSqliteReplyDeclarations => {
                let reply = self.sqlite_reply(n, a[0])?;
                let values = if !reply.ok {
                    None
                } else if n == DatabaseSqliteReplyNames {
                    reply.data.borrow().names.clone()
                } else {
                    reply.data.borrow().declarations.clone()
                };
                Ok(self.sqlite_texts(values.unwrap_or_default())?)
            }
            DatabaseSqliteReplyCells => {
                use crate::host::native_db::Cell as DbCell;
                let reply = self.sqlite_reply(n, a[0])?;
                let at = self.int64(a[1])?;
                let cells: Vec<DbCell> = {
                    let data = reply.data.borrow();
                    let rows = data.rows.as_ref().filter(|_| reply.ok).ok_or_else(|| {
                        ProviderError::Native(fail(n, "invalid_input", "missing SQLite rows"))
                    })?;
                    let at = at
                        .and_then(|i| usize::try_from(i).ok())
                        .filter(|i| *i < rows.len())
                        .ok_or_else(|| {
                            ProviderError::Native(fail(
                                n,
                                "invalid_input",
                                "SQLite row outside bounds",
                            ))
                        })?;
                    rows[at]
                        .iter()
                        .map(|cell| match cell {
                            Cell::Null => DbCell::Null,
                            Cell::Integer(v) => DbCell::Integer(Rc::new((*v).into())),
                            Cell::Floating(v) => DbCell::Floating(*v),
                            Cell::Text(v) => DbCell::Text(Rc::from(v.as_str())),
                            Cell::Bytes(v) => DbCell::Bytes(Rc::from(v.as_slice())),
                        })
                        .collect()
                };
                let values = cells
                    .into_iter()
                    .map(|cell| self.db_cell_new(cell))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(self.allocate_array(values)?)
            }
            DatabaseSqliteReplyKind | DatabaseSqliteReplyText | DatabaseSqliteReplyBytes => {
                let reply = self.sqlite_reply(n, a[0])?;
                let (row, column) = (self.int64(a[1])?, self.int64(a[2])?);
                let cell = {
                    let data = reply.data.borrow();
                    let rows: &[Vec<Cell>] = if reply.ok {
                        data.rows.as_deref().unwrap_or(&[])
                    } else {
                        &[]
                    };
                    let outside = || {
                        ProviderError::Native(fail(
                            n,
                            "invalid_input",
                            "SQLite reply cell outside bounds",
                        ))
                    };
                    let row = row
                        .and_then(|r| usize::try_from(r).ok())
                        .filter(|r| *r < rows.len())
                        .ok_or_else(outside)?;
                    let column = column
                        .and_then(|c| usize::try_from(c).ok())
                        .filter(|c| *c < rows[row].len())
                        .ok_or_else(outside)?;
                    rows[row][column].clone()
                };
                match n {
                    // This native's own codes (`runtime/database`), not the db
                    // cell codes of `sqlite_reply_kinds`.
                    DatabaseSqliteReplyKind => Ok(Slot::small(match cell {
                        Cell::Null => 0,
                        Cell::Integer(_) => 1,
                        Cell::Floating(_) => 2,
                        Cell::Text(_) => 3,
                        Cell::Bytes(_) => 4,
                    })),
                    DatabaseSqliteReplyText => match cell {
                        Cell::Bytes(_) => Err(ProviderError::Native(fail(
                            n,
                            "invalid_input",
                            "SQLite cell is binary",
                        ))),
                        Cell::Null => Ok(self.allocate_text(String::new())?),
                        Cell::Integer(value) => Ok(self.allocate_text(value.to_string())?),
                        Cell::Floating(value) => {
                            Ok(self.allocate_text(crate::scalar::float_text(value))?)
                        }
                        Cell::Text(value) => Ok(self.allocate_text(value)?),
                    },
                    _ => match cell {
                        Cell::Bytes(data) => Ok(self.native_byte_array(data)?),
                        _ => Err(ProviderError::Native(fail(
                            n,
                            "invalid_input",
                            "SQLite cell is not binary",
                        ))),
                    },
                }
            }
            DatabaseSqliteReplyBlobBytes => {
                let reply = self.sqlite_reply(n, a[0])?;
                let data = if reply.ok {
                    reply.data.borrow().bytes.clone().unwrap_or_default()
                } else {
                    Vec::new()
                };
                Ok(self.native_byte_array(data)?)
            }
            DatabaseSqliteReplyExecutions => {
                let reply = self.sqlite_reply(n, a[0])?;
                let entries = if reply.ok {
                    reply.data.borrow().executions.clone().unwrap_or_default()
                } else {
                    Vec::new()
                };
                if entries.len() > 256 {
                    return Err(ProviderError::Native(fail(
                        n,
                        "invalid_data",
                        "SQLite script reply limit",
                    )));
                }
                Ok(self.sqlite_texts(
                    entries
                        .into_iter()
                        .map(|affected| affected.unwrap_or_else(|| "unknown".into())),
                )?)
            }
            DatabaseSqliteReplyClose => {
                let reply = self.sqlite_reply(n, a[0])?;
                reply.closed.set(true);
                // Future outcomes can outlive the handle; closing releases their payload.
                *reply.data.borrow_mut() = Data::default();
                Ok(yes)
            }
            _ => Err(ProviderError::Engine(Error(format!(
                "unsupported native provider {} in new engine",
                n.symbol()
            )))),
        }
    }
}


#[cfg(test)]
mod pool_tests {
    //! Workers serve one connection after another (#943); each connection
    //! still sees a fresh engine, its own interrupt handle, its own
    //! transaction state and the same errors and locks as before.
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn sqlite_decimal_width_matches_wire_budget_at_signed_boundaries() {
        for value in [i64::MIN, i64::MAX, -1, 0, 1] {
            assert_eq!(decimal_width(value), value.to_string().len(), "{value}");
        }
        let mut power = 1i64;
        for _ in 0..19 {
            for delta in [-1, 0, 1] {
                let value = power + delta;
                assert_eq!(decimal_width(value), value.to_string().len(), "{value}");
                assert_eq!(decimal_width(-value), (-value).to_string().len(), "- {value}");
            }
            if let Some(next) = power.checked_mul(10) { power = next; }
        }
    }

    #[test]
    fn sqlite_owned_and_boxed_operations_preserve_error_and_autocommit() {
        for boxed in [false, true] {
            let mut engine = Engine::new(options(":memory:", true), Arc::new(Shared::default()));
            engine.open().map_err(|_| ()).expect("open");
            let sql = String::from("BEGIN IMMEDIATE");
            let operation = move |engine: &mut Engine| engine.execution(&sql, &[], true);
            let (ok, data) = if boxed { perform(&mut engine, UNCANCELLABLE, Box::new(operation) as Operation) }
                             else { perform(&mut engine, UNCANCELLABLE, operation) };
            assert!(ok);
            assert_eq!(data.autocommit, Some(false));
            assert!(!engine.shared.autocommit.load(Ordering::SeqCst));
            let operation = |engine: &mut Engine| engine.execution("SELEC 1", &[], false);
            let (ok, data) = if boxed { perform(&mut engine, UNCANCELLABLE, Box::new(operation) as Operation) }
                             else { perform(&mut engine, UNCANCELLABLE, operation) };
            assert!(!ok);
            assert_eq!((kind(&data), data.code.as_deref(), data.autocommit),
                       ("syntax", Some("SQLITE_1"), Some(false)));
            assert!(!engine.shared.autocommit.load(Ordering::SeqCst));
        }
    }

    /// The instrumentation must count work actually dequeued, and stay off by
    /// default. A child gives devtrace a fresh process-wide configuration.
    #[test]
    fn dequeue_counter_observes_a_ready_job() {
        const CHILD: &str = "OKKAMA_SQLITE_COUNTER_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "host::native_sqlite::pool_tests::dequeue_counter_observes_a_ready_job"])
                .env(CHILD, "1")
                .env("OKKAMA_DEV", "runtime")
                .status().unwrap();
            assert!(status.success());
            return;
        }
        let (send, queue) = mpsc::channel();
        send.send(7).unwrap();
        assert_eq!(next_job(&queue), Some(7));
        drop(send);
        assert_eq!(next_job(&queue), None);
        let summary = okkama_devtrace::summary().unwrap();
        let ready = summary.lines().find(|line| line.contains("sqlite queue ready")).unwrap();
        assert_eq!(ready.split_whitespace().last(), Some("1"));
        assert!(!summary.contains("sqlite recv entered"));
    }

    fn pool(limit: usize, wait: Duration) -> &'static Pool {
        Box::leak(Box::new(Pool::new(limit, wait)))
    }

    fn options(path: &str, foreign_keys: bool) -> Options {
        let journal = if path == ":memory:" { "memory" } else { "delete" };
        Options { path: path.into(), read_only: false, create: true, foreign_keys, busy_ms: 0, journal: journal.into() }
    }

    fn temporary(name: &str) -> String {
        let path = std::env::temp_dir().join(format!("okkama-943-{}-{name}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path.to_string_lossy().into_owned()
    }

    struct Session {
        jobs: Option<mpsc::Sender<Job>>,
        exited: tokio::sync::watch::Receiver<bool>,
        shared: Arc<Shared>,
    }

    impl Session {
        fn open(pool: &'static Pool, options: Options) -> Self {
            let shared = Arc::new(Shared::default());
            let (jobs, exited) = pool.assign(options, shared.clone()).expect("worker");
            let session = Self { jobs: Some(jobs), exited, shared };
            session.run(|engine| engine.open().map_err(|_| ()).expect("open"));
            session
        }

        fn run<R: Send + 'static>(&self, work: impl FnOnce(&mut Engine) -> R + Send + 'static) -> R {
            let (reply, replied) = mpsc::channel();
            let job: Job = Box::new(move |engine| {
                let _ = reply.send(work(engine));
            });
            self.jobs.as_ref().expect("open session").send(job).expect("worker queue");
            replied.recv_timeout(Duration::from_secs(10)).expect("worker reply")
        }

        /// One operation as `sqlite_request` performs it (kind on failure).
        fn perform(&self, operation: impl FnOnce(&mut Engine) -> Done<Data> + Send + 'static) -> (bool, Data) {
            self.run(move |engine| perform(engine, UNCANCELLABLE, Box::new(operation)))
        }

        fn count(&self, sql: &'static str) -> i64 {
            self.run(move |engine| {
                engine.library.as_ref().expect("library").query_row(sql, [], |row| row.get::<_, i64>(0)).expect("count")
            })
        }

        fn thread(&self) -> std::thread::ThreadId {
            self.run(|_| std::thread::current().id())
        }

        /// Close as `DatabaseSqliteClose` does: the queue ends, the worker
        /// drops the engine and reports its exit.
        fn close(mut self) {
            self.jobs = None;
            until(|| *self.exited.borrow(), "worker exit");
        }
    }

    fn until(mut done: impl FnMut() -> bool, what: &str) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn idle(pool: &Pool) -> usize {
        pool.idle.lock().expect("idle list").len()
    }

    fn kind(data: &Data) -> &str {
        data.kind.as_deref().unwrap_or("")
    }

    /// #1012: the kind-code parameter path (`sqlite_execution` and the
    /// like) refuses floating text that is not a number instead of storing
    /// 0.0, as the integer kind refuses its own.
    #[test]
    fn sqlite_floating_text_must_be_a_number() {
        let pool = pool(4, Duration::from_secs(5));
        let session = Session::open(pool, options(":memory:", true));
        session.run(|engine| engine.execution("CREATE TABLE t(x REAL)", &[], false).map(|_| ()).map_err(|_| ()).expect("create"));
        for text in ["abc", "", "1.5x"] {
            let refused = session.run(move |engine| {
                match engine.execution("INSERT INTO t VALUES (?)", &[("floating", Param::Text(text.into()))], false) {
                    Err(Stop::Sqlite { kind, code, .. }) => Some((kind, code)),
                    _ => None,
                }
            });
            assert_eq!(refused, Some(("data", "SQLITE_FLOAT_RANGE".to_owned())), "{text:?}");
        }
        let stored = session.run(|engine| {
            engine.execution("INSERT INTO t VALUES (?)", &[("floating", Param::Text(" 2.5 ".into()))], false).is_ok()
        });
        assert!(stored);
        assert_eq!(session.count("SELECT count(*) FROM t"), 1, "only the number was stored");
        session.close();
    }

    /// #1006: a refusal carries SQLite's own message, and a plain
    /// SQLITE_ERROR gets the kind of what failed instead of `syntax` for all.
    #[test]
    fn sqlite_refusals_carry_the_message_and_a_precise_kind() {
        let mut engine = Engine::new(options(":memory:", true), Arc::new(Shared::default()));
        engine.open().map_err(|_| ()).expect("open");
        engine.execution("CREATE TABLE t(x INTEGER UNIQUE)", &[], false).map_err(|_| ()).expect("create");
        engine.execution("INSERT INTO t(x) VALUES (1)", &[], false).map_err(|_| ()).expect("insert");
        let wide = format!("CREATE TABLE w({})", (0..1100).map(|i| format!("c{i}")).collect::<Vec<_>>().join(", "));
        let cases: [(&str, &str, &str, &str); 7] = [
            ("SELEC 1", "syntax", "SQLITE_1", "near \"SELEC\": syntax error"),
            ("SELECT x FROM absent", "syntax", "SQLITE_1", "no such table: absent"),
            ("SELECT y FROM t", "syntax", "SQLITE_1", "no such column: y"),
            ("CREATE TABLE t(z)", "syntax", "SQLITE_1", "table t already exists"),
            ("SELECT x FROM t ORDER BY x COLLATE nowhere", "syntax", "SQLITE_257", "no such collation sequence: nowhere"),
            (&wide, "resource", "SQLITE_1", "too many columns on w"),
            ("INSERT INTO t(x) VALUES (1)", "constraint", "SQLITE_2067", "UNIQUE constraint failed: t.x"),
        ];
        for (sql, want_kind, want_code, want_message) in cases {
            match engine.execution(sql, &[], false) {
                Err(Stop::Sqlite { kind, code, message, .. }) => {
                    assert_eq!((kind, code.as_str(), message.as_str()), (want_kind, want_code, want_message), "{sql:.40}");
                }
                other => panic!("{sql:.40}: {:?}", other.map(|_| ())),
            }
        }
        // A failure while stepping: the cursor opens, the fetch fails.
        let overflow = engine.rows_sql("SELECT abs(-9223372036854775807 - 1)", &[]).map_err(|_| ()).expect("cursor");
        match engine.fetch(overflow.id.unwrap_or(0), 1) {
            Err(Stop::Sqlite { kind, code, message, .. }) => {
                assert_eq!((kind, code.as_str(), message.as_str()), ("data", "SQLITE_1", "integer overflow"));
            }
            other => panic!("overflow: {:?}", other.map(|_| ())),
        }
        // The provider's own refusals have no SQLite message.
        match engine.execution("SELECT 1; SELECT 2", &[], false) {
            Err(Stop::Sqlite { kind, code, message, .. }) => {
                assert_eq!((kind, code.as_str(), message.as_str()), ("syntax", "SQLITE_MULTIPLE_STATEMENTS", ""));
            }
            other => panic!("two statements: {:?}", other.map(|_| ())),
        }
    }

    /// #1006: the kinds of plain SQLITE_ERROR follow PostgreSQL's classes for
    /// the same failure; what SQLite cannot tell apart stays `unexpected`.
    #[test]
    fn sqlite_generic_error_kinds() {
        for (message, kind) in [
            ("near \"FROM\": syntax error", "syntax"),
            ("incomplete input", "syntax"),
            ("unrecognized token: \"'x\"", "syntax"),
            ("no such table: main.t", "syntax"),
            ("no such column: t.y", "syntax"),
            ("no such function: nope", "syntax"),
            ("index i already exists", "syntax"),
            ("ambiguous column name: id", "syntax"),
            ("wrong number of arguments to function abs()", "syntax"),
            ("misuse of aggregate: count()", "syntax"),
            ("table t has no column named z", "syntax"),
            ("table t has 1 columns but 2 values were supplied", "syntax"),
            ("too many columns in result set", "resource"),
            ("too many terms in compound SELECT", "resource"),
            ("parser stack overflow", "resource"),
            ("Expression tree is too large (maximum depth 1000)", "resource"),
            ("integer overflow", "data"),
            ("SQL logic error", "unexpected"),
            ("cannot commit - no transaction is active", "unexpected"),
            ("cannot start a transaction within a transaction", "unexpected"),
            ("", "unexpected"),
        ] {
            assert_eq!(error_kind(1, message), kind, "{message}");
        }
        // Only plain SQLITE_ERROR is read by its message.
        assert_eq!(error_kind(19, "no such table: t"), "constraint");
        assert_eq!(error_kind(2067, "near \"x\": syntax error"), "constraint");
        assert_eq!(error_kind(13, ""), "resource", "SQLITE_FULL: disk full");
        assert_eq!(error_kind(3082, ""), "resource", "SQLITE_IOERR_NOMEM");
        assert_eq!(error_kind(10, ""), "unexpected", "SQLITE_IOERR");
    }

    #[test]
    fn sqlite_pool_reuses_a_worker_with_a_fresh_engine() {
        let pool = pool(4, Duration::from_secs(5));
        let first = Session::open(pool, options(":memory:", true));
        first.run(|engine| engine.execution("CREATE TABLE t(x INTEGER)", &[], false).map(|_| ()).map_err(|_| ()).expect("create"));
        assert_eq!(first.count("SELECT count(*) FROM sqlite_master"), 1);
        let thread = first.thread();
        first.close();
        until(|| idle(pool) == 1, "worker parked");
        let second = Session::open(pool, options(":memory:", true));
        assert_eq!(second.thread(), thread, "a parked worker serves the next connection");
        assert_eq!(idle(pool), 0);
        assert_eq!(second.count("SELECT count(*) FROM sqlite_master"), 0, "fresh database per connection");
        assert!(second.shared.interrupt.lock().expect("interrupt").is_some());
        second.close();
    }

    #[test]
    fn sqlite_pool_parks_at_most_its_limit() {
        let pool = pool(2, Duration::from_secs(5));
        let sessions: Vec<Session> = (0..5).map(|_| Session::open(pool, options(":memory:", true))).collect();
        let threads: std::collections::HashSet<_> = sessions.iter().map(Session::thread).collect();
        assert_eq!(threads.len(), 5, "open connections never share a worker");
        for session in sessions {
            session.close();
        }
        until(|| idle(pool) == 2, "two workers parked");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(idle(pool), 2);
    }

    #[test]
    fn sqlite_pool_gives_up_unless_chosen_meanwhile() {
        let pool = pool(4, Duration::from_secs(5));
        // Chosen while giving up: the assignment is in the channel already.
        let (offer, offered) = mpsc::channel::<Assignment>();
        pool.idle.lock().expect("idle").push((7, offer));
        let (_jobs, queue) = mpsc::channel::<Job>();
        let (exit, _exited) = tokio::sync::watch::channel(false);
        let assignment = Assignment { queue, exit, options: options(":memory:", true), shared: Arc::new(Shared::default()) };
        assert!(pool.hand_to_idle(assignment).is_none());
        assert!(pool.give_up(7, &offered).is_some(), "the handed assignment is served");
        assert_eq!(idle(pool), 0);
        // Not chosen: the worker leaves the list.
        let (offer, offered) = mpsc::channel::<Assignment>();
        pool.idle.lock().expect("idle").push((8, offer));
        assert!(pool.give_up(8, &offered).is_none());
        assert_eq!(idle(pool), 0, "a leaving worker takes its entry along");
    }

    #[test]
    fn sqlite_pool_workers_leave_and_the_pool_keeps_serving() {
        // Waits of a millisecond put hand-overs right into the give-up window.
        let pool = pool(2, Duration::from_millis(1));
        for round in 0..300u64 {
            let session = Session::open(pool, options(":memory:", true));
            assert_eq!(session.count("SELECT 1"), 1);
            session.close();
            if round % 3 != 0 {
                std::thread::sleep(Duration::from_micros(500 * (round % 4)));
            }
        }
        until(|| idle(pool) == 0, "idle workers leave");
    }

    #[test]
    fn sqlite_foreign_keys_follow_the_option() {
        for enforced in [true, false] {
            let mut engine = Engine::new(options(":memory:", enforced), Arc::new(Shared::default()));
            engine.open().map_err(|_| ()).expect("open");
            engine.execution("CREATE TABLE parent(id INTEGER PRIMARY KEY)", &[], false).map_err(|_| ()).expect("parent");
            engine.execution("CREATE TABLE child(p INTEGER REFERENCES parent(id))", &[], false).map_err(|_| ()).expect("child");
            let orphan = engine.execution("INSERT INTO child(p) VALUES (1)", &[], false);
            match (enforced, orphan) {
                (true, Err(Stop::Sqlite { kind, code, .. })) => {
                    assert_eq!((kind, code.as_str()), ("constraint", "SQLITE_787"));
                }
                (false, Ok(_)) => {}
                (enforced, other) => panic!("foreign_keys={enforced}: {:?}", other.map(|_| ())),
            }
            // What `PRAGMA foreign_keys` reads (programs may not run PRAGMAs).
            engine.authorizer.configuration.set(true);
            let pragma = engine.library.as_ref().expect("library").query_row("PRAGMA foreign_keys", [], |row| row.get::<_, i64>(0));
            engine.authorizer.configuration.set(false);
            assert_eq!(pragma.expect("pragma"), i64::from(enforced));
        }
    }

    #[test]
    fn sqlite_errors_and_transactions_on_a_reused_worker() {
        let pool = pool(4, Duration::from_secs(5));
        let path = temporary("transactions");
        let first = Session::open(pool, options(&path, true));
        first.run(|engine| engine.execution("CREATE TABLE t(x INTEGER)", &[], false).map(|_| ()).map_err(|_| ()).expect("create"));
        let (ok, data) = first.perform(|engine| engine.execution("BEGIN IMMEDIATE", &[], true));
        assert!(ok && data.autocommit == Some(false));
        assert!(!first.shared.autocommit.load(Ordering::SeqCst));
        first.run(|engine| engine.execution("INSERT INTO t(x) VALUES (1)", &[], false).map(|_| ()).map_err(|_| ()).expect("insert"));
        let thread = first.thread();
        // Closing with the transaction open rolls it back.
        first.close();
        until(|| idle(pool) == 1, "worker parked");
        let second = Session::open(pool, options(&path, true));
        assert_eq!(second.thread(), thread);
        assert_eq!(second.count("SELECT count(*) FROM t"), 0, "the open transaction of the closed connection rolled back");
        let (ok, data) = second.perform(|engine| engine.execution("SELEC 1", &[], false));
        assert!(!ok);
        assert_eq!((kind(&data), data.code.as_deref(), data.autocommit), ("syntax", Some("SQLITE_1"), Some(true)));
        assert_eq!(data.message.as_deref(), Some("near \"SELEC\": syntax error"));
        let (ok, _) = second.perform(|engine| engine.execution("BEGIN IMMEDIATE", &[], true));
        assert!(ok && !second.shared.autocommit.load(Ordering::SeqCst));
        let (ok, data) = second.perform(|engine| engine.execution("ROLLBACK", &[], true));
        assert!(ok && data.autocommit == Some(true) && second.shared.autocommit.load(Ordering::SeqCst));
        second.close();
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sqlite_parallel_connections_lock_each_other() {
        let pool = pool(4, Duration::from_secs(5));
        let path = temporary("locks");
        let writer = Session::open(pool, options(&path, true));
        let other = Session::open(pool, options(&path, true));
        assert_ne!(writer.thread(), other.thread());
        let (ok, _) = writer.perform(|engine| engine.execution("BEGIN IMMEDIATE", &[], true));
        assert!(ok);
        let (ok, data) = other.perform(|engine| engine.execution("BEGIN IMMEDIATE", &[], true));
        assert!(!ok);
        assert_eq!((kind(&data), data.code.as_deref()), ("busy", Some("SQLITE_5")));
        let (ok, _) = writer.perform(|engine| engine.execution("COMMIT", &[], true));
        assert!(ok);
        let (ok, _) = other.perform(|engine| engine.execution("BEGIN IMMEDIATE", &[], true));
        assert!(ok, "the lock is free after the commit");
        writer.close();
        other.close();
        let _ = std::fs::remove_file(&path);
    }

    /// #1505: the "default" journal (SqliteJournal.default_mode) sets no
    /// mode: a new file gets SQLite's rollback journal, and a WAL file stays
    /// WAL, also while another connection has it open.
    #[test]
    fn sqlite_default_journal_keeps_the_mode_of_the_file() {
        let pool = pool(4, Duration::from_secs(5));
        let path = temporary("journal");
        let with = |journal: &str| Options { journal: journal.into(), ..options(&path, true) };
        let journal = |session: &Session| {
            session.run(|engine| {
                engine.authorizer.configuration.set(true);
                let mode = engine.library.as_ref().expect("library").query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0));
                engine.authorizer.configuration.set(false);
                mode.expect("journal mode")
            })
        };
        let fresh = Session::open(pool, with("default"));
        assert_eq!(journal(&fresh), "delete", "a new file gets SQLite's default journal");
        fresh.close();
        let wal = Session::open(pool, with("wal"));
        assert_eq!(journal(&wal), "wal");
        let beside = Session::open(pool, with("default"));
        assert_eq!(journal(&beside), "wal", "default leaves an open WAL database in WAL");
        beside.close();
        wal.close();
        let alone = Session::open(pool, with("default"));
        assert_eq!(journal(&alone), "wal", "WAL is stored in the file");
        alone.close();
        let delete = Session::open(pool, with("delete"));
        assert_eq!(journal(&delete), "delete", "an explicit mode still switches it");
        delete.close();
        for file in [path.clone(), format!("{path}-wal"), format!("{path}-shm")] {
            let _ = std::fs::remove_file(file);
        }
    }

    /// #1511: connections that open a fresh file in WAL at once all open it: SQLite refuses the switch to WAL without
    /// calling its busy handler, so `open` repeats it within the busy timeout.
    #[test]
    fn sqlite_concurrent_cold_start_in_wal_waits_within_the_busy_timeout() {
        const CONNECTIONS: usize = 8;
        let pool = pool(CONNECTIONS, Duration::from_secs(5));
        for round in 0..40 {
            let path = temporary(&format!("cold-{round}"));
            let start = Arc::new(std::sync::Barrier::new(CONNECTIONS));
            let sessions: Vec<_> = (0..CONNECTIONS).map(|_| {
                let shared = Arc::new(Shared::default());
                let options = Options { journal: "wal".into(), busy_ms: 5000, ..options(&path, true) };
                let (jobs, exited) = pool.assign(options, shared.clone()).expect("worker");
                let session = Session { jobs: Some(jobs), exited, shared };
                let (reply, replied) = mpsc::channel();
                let start = start.clone();
                let job: Job = Box::new(move |engine| {
                    start.wait();
                    let _ = reply.send(engine.open().map_err(|stop| format!("{stop:?}")));
                });
                session.jobs.as_ref().expect("open session").send(job).expect("worker queue");
                (session, replied)
            }).collect();
            let opened: Vec<_> = sessions.iter().map(|(_, replied)| replied.recv_timeout(Duration::from_secs(20)).expect("reply")).collect();
            for (session, _) in sessions {
                session.close();
            }
            for file in [path.clone(), format!("{path}-wal"), format!("{path}-shm")] {
                let _ = std::fs::remove_file(file);
            }
            assert!(opened.iter().all(Result::is_ok), "round {round}: {opened:?}");
        }
    }

    /// The other side of #1511: a lock that stays held is refused, at once without a busy timeout and after it with one.
    #[test]
    fn sqlite_opening_in_wal_under_a_held_lock_ends_with_the_busy_timeout() {
        let path = temporary("cold-held");
        let holder = rusqlite::Connection::open(&path).expect("holder");
        holder.execute_batch("CREATE TABLE t(x); BEGIN EXCLUSIVE").expect("lock");
        let pool = pool(1, Duration::from_secs(5));
        for (busy_ms, least, most) in [(0, 0, 2000), (300, 250, 2300)] {
            let shared = Arc::new(Shared::default());
            let options = Options { journal: "wal".into(), busy_ms, ..options(&path, true) };
            let (jobs, exited) = pool.assign(options, shared.clone()).expect("worker");
            let session = Session { jobs: Some(jobs), exited, shared };
            let started = Instant::now();
            let refused = session.run(|engine| matches!(engine.open(), Err(Stop::Sqlite { kind: "busy", .. })));
            let took = started.elapsed();
            session.close();
            assert!(refused, "busy timeout {busy_ms} ms");
            assert!((Duration::from_millis(least)..Duration::from_millis(most)).contains(&took), "{took:?} with a busy timeout of {busy_ms} ms");
        }
        drop(holder);
        let _ = std::fs::remove_file(&path);
    }

    /// #1522: a cancelled operation stops waiting for a lock at once, whatever its busy timeout: opening in WAL, a
    /// statement, and an operation cancelled before the worker took it. The connection stays usable, the next operation
    /// waits again, and a late cancellation of a finished operation cancels nothing.
    #[test]
    fn sqlite_cancellation_ends_the_wait_for_a_lock() {
        const TIMEOUT: c_int = 20_000;
        let prompt = Duration::from_secs(5);
        let path = temporary("cancel-wait");
        let holder = rusqlite::Connection::open(&path).expect("holder");
        holder.execute_batch("CREATE TABLE t(x); BEGIN EXCLUSIVE").expect("lock");
        let pool = pool(2, Duration::from_secs(5));
        let started = |journal: &str| {
            let shared = Arc::new(Shared::default());
            let options = Options { journal: journal.into(), busy_ms: TIMEOUT, ..options(&path, true) };
            let (jobs, exited) = pool.assign(options, shared.clone()).expect("worker");
            Session { jobs: Some(jobs), exited, shared }
        };
        // Cancelled `after` (before it starts: `None`).
        let cancelled = |session: &Session, after: Option<Duration>, operation: Operation| {
            let number = session.shared.submit();
            let canceller = match after {
                None => {
                    session.shared.cancel(number);
                    None
                }
                Some(after) => {
                    let shared = session.shared.clone();
                    Some(std::thread::spawn(move || {
                        std::thread::sleep(after);
                        shared.cancel(number);
                    }))
                }
            };
            let start = Instant::now();
            let (ok, data) = session.run(move |engine| perform(engine, number, operation));
            let took = start.elapsed();
            if let Some(canceller) = canceller {
                canceller.join().expect("canceller");
            }
            assert!(!ok);
            assert_eq!((kind(&data), data.code.as_deref(), data.message.as_deref()), ("cancelled", Some("SQLITE_9"), Some("interrupted")));
            assert!(took < prompt, "{took:?}");
            number
        };
        let soon = Some(Duration::from_millis(100));

        let opening = started("wal");
        cancelled(&opening, soon, Box::new(|engine| engine.open().map(|()| Data::default())));
        opening.close();

        let session = started("default");
        session.run(|engine| engine.open().map_err(|_| ()).expect("open"));
        cancelled(&session, soon, Box::new(|engine| engine.execution("INSERT INTO t VALUES (1)", &[], false)));
        let last = cancelled(&session, None, Box::new(|engine| engine.execution("INSERT INTO t VALUES (2)", &[], false)));

        // The next operation waits for the lock again, and gets it; `last` is over, so cancelling it changes nothing.
        let number = session.shared.submit();
        let shared = session.shared.clone();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            shared.cancel(last);
            std::thread::sleep(Duration::from_millis(100));
            holder.execute_batch("COMMIT").expect("unlock");
        });
        let (ok, data) = session.run(move |engine| perform(engine, number, |engine: &mut Engine| engine.execution("INSERT INTO t VALUES (3)", &[], false)));
        releaser.join().expect("releaser");
        assert!(ok, "{:?}", data.message);
        assert_eq!(session.count("SELECT count(*) FROM t"), 1);
        session.close();
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn sqlite_interrupt_reaches_only_its_own_connection() {
        let pool = pool(4, Duration::from_secs(5));
        let first = Session::open(pool, options(":memory:", true));
        let stale = first.shared.interrupt.lock().expect("interrupt").clone().expect("handle");
        let thread = first.thread();
        first.close();
        until(|| idle(pool) == 1, "worker parked");
        let second = Session::open(pool, options(":memory:", true));
        assert_eq!(second.thread(), thread);
        // The closed connection's handle does not reach the new one.
        stale.interrupt();
        assert_eq!(second.count("SELECT 1"), 1);
        // Its own handle interrupts a running statement.
        let handle = second.shared.interrupt.lock().expect("interrupt").clone().expect("handle");
        let interrupter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            handle.interrupt();
        });
        let (ok, data) = second.perform(|engine| {
            let reply = engine.rows_sql("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c", &[])?;
            engine.fetch(reply.id.unwrap_or(0), 1)
        });
        interrupter.join().expect("interrupter");
        assert!(!ok);
        assert_eq!((kind(&data), data.code.as_deref()), ("cancelled", Some("SQLITE_9")));
        assert_eq!(second.count("SELECT 2"), 2, "the connection stays usable");
        second.close();
    }
}
