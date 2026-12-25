//! The files `okkama lsp` and `okkama lint` analyse with a file as one module (#1399, #1640).
//!
//! A module spans the files `okkama check` is given or `blade.toml` lists
//! (§19.1), and the editor shows one file. In a blade project (the nearest
//! `blade.toml` above the file) `[build] entry` decides: a listed file is
//! analysed with every listed file, any other one alone, as `blade build`
//! builds it. Outside a project, the file's own directory is read, at most
//! [`DIRECTORY_FILES`] `.ok` files of at most [`FILE_BYTES`] each, and a file
//! of the same module joins by need (`ide::needed_siblings`); so does a file
//! named beside it on the command line, wherever it is. An open file's
//! unsaved text is used, a closed one's is read from disk; a closed file's
//! header is kept while its size and modification time are the same.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use blade::{manifest, project::Apps};
use okkama_compiler::SourceFile;
use okkama_compiler::ide::{self, FileHeader};

/// A directory with more `.ok` files is not read for siblings: it is not one module's.
pub const DIRECTORY_FILES: usize = 64;
/// A larger file is not read as a sibling.
pub const FILE_BYTES: u64 = 1 << 20;
/// The most files of a `[build] entry` list taken.
pub const LISTED_FILES: usize = 256;

/// The headers of closed files, by canonical path.
#[derive(Default)]
pub struct Headers {
    cache: HashMap<PathBuf, Closed>,
}

/// A closed file as last read: its size and modification time, text and header.
struct Closed {
    stamp: (u64, Option<SystemTime>),
    text: Rc<str>,
    header: Option<Rc<FileHeader>>,
}

impl Headers {
    /// The text and header of `file`: an open file's from `open`, a closed one's from disk (cached by stamp).
    /// `None`: not readable, larger than [`FILE_BYTES`] or not UTF-8.
    fn read(&mut self, file: &Path, open: &HashMap<PathBuf, Rc<str>>) -> Option<(Rc<str>, Option<Rc<FileHeader>>)> {
        if let Some(text) = open.get(file) {
            return Some((Rc::clone(text), header(file, text).map(Rc::new)));
        }
        let metadata = std::fs::metadata(file).ok().filter(|found| found.is_file() && found.len() <= FILE_BYTES)?;
        let stamp = (metadata.len(), metadata.modified().ok());
        if let Some(closed) = self.cache.get(file).filter(|closed| closed.stamp == stamp) {
            return Some((Rc::clone(&closed.text), closed.header.clone()));
        }
        let text: Rc<str> = Rc::from(std::fs::read_to_string(file).ok()?);
        let found = header(file, &text).map(Rc::new);
        self.cache.insert(file.to_path_buf(), Closed { stamp, text: Rc::clone(&text), header: found.clone() });
        Some((text, found))
    }

    /// Forget files that are gone or changed: their next read refreshes them anyway.
    pub fn forget(&mut self, file: &Path) {
        self.cache.remove(file);
    }
}

fn header(file: &Path, text: &str) -> Option<FileHeader> {
    ide::file_header(&SourceFile::new(file.display().to_string(), text.to_string()).ok()?)
}

/// The canonical name of `path` (the file itself when it cannot be resolved).
pub fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The files of `file`'s module (canonical paths and texts), in name order, `file` (with `text`) among them.
/// `open` holds the open documents' texts by canonical path; `beside` the other files given with it, canonical.
pub fn source_set(
    file: &Path,
    text: &Rc<str>,
    open: &HashMap<PathBuf, Rc<str>>,
    beside: &[PathBuf],
    headers: &mut Headers,
) -> Vec<(PathBuf, Rc<str>)> {
    let file = canonical(file);
    let mut set = vec![(file.clone(), Rc::clone(text))];
    if let Some(package) = manifest::package_root(&file) {
        // A project lists its module's files: a file it does not list is a module of its own. A project with apps
        // lists each app's (#1406): the app whose entry holds the file.
        let Ok(apps) = Apps::read(&package) else {
            return set;
        };
        let listed: Vec<PathBuf> = apps
            .programs
            .iter()
            .map(|program| program.entry.iter().take(LISTED_FILES).map(|entry| canonical(&package.join(entry))).collect::<Vec<_>>())
            .find(|listed| listed.contains(&file))
            .unwrap_or_default();
        if !listed.contains(&file) {
            return set;
        }
        for other in listed.into_iter().filter(|other| *other != file) {
            if let Some((text, _)) = headers.read(&other, open)
                && !set.iter().any(|(seen, _)| *seen == other)
            {
                set.push((other, text));
            }
        }
    } else {
        let Some(checked) = header(&file, text) else {
            return set;
        };
        let mut others = neighbours(&file);
        others.extend(beside.iter().filter(|other| **other != file).cloned());
        others.sort();
        others.dedup();
        let mut texts = Vec::new();
        let mut found = Vec::new();
        for other in others {
            if let Some((text, Some(header))) = headers.read(&other, open) {
                texts.push((other, text));
                found.push((*header).clone());
            }
        }
        for joined in ide::needed_siblings(&checked, &found) {
            set.push(texts[joined].clone());
        }
    }
    set.sort_by(|a, b| a.0.cmp(&b.0));
    set
}

/// The other `.ok` files of `file`'s directory; none when it has more than [`DIRECTORY_FILES`].
fn neighbours(file: &Path) -> Vec<PathBuf> {
    let Some(entries) = file.parent().and_then(|directory| std::fs::read_dir(directory).ok()) else {
        return Vec::new();
    };
    let found: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "ok") && path != file)
        .take(DIRECTORY_FILES)
        .collect();
    if found.len() == DIRECTORY_FILES { Vec::new() } else { found }
}
