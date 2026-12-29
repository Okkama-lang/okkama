//! Host paths and directory snapshots, scoped to each VM's working directory.
use crate::host::{
    Error,
    ProviderError,
    native_fs::{fail, host},
    *,
};
use okkama_runtime_abi::Native;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::{fs, path::Path};
/// What an entry is, as `runtime/fs` numbers it.
#[cfg(unix)]
fn kind(kind: fs::FileType) -> i64 {
    use std::os::unix::fs::FileTypeExt;
    if kind.is_file() {
        1
    } else if kind.is_dir() {
        2
    } else if kind.is_symlink() {
        3
    } else if kind.is_block_device() {
        4
    } else if kind.is_char_device() {
        5
    } else if kind.is_fifo() {
        6
    } else if kind.is_socket() {
        7
    } else {
        0
    }
}
#[cfg(not(unix))]
fn kind(kind: fs::FileType) -> i64 {
    if kind.is_file() { 1 } else if kind.is_dir() { 2 } else if kind.is_symlink() { 3 } else { 0 }
}
fn metadata(path: &Path, follow: bool) -> std::io::Result<fs::Metadata> {
    if follow { fs::metadata(path) } else { fs::symlink_metadata(path) }
}
/// The names of a directory with their kinds, sorted. The kind comes with the name where the file system has it.
fn kinds(path: &Path) -> std::io::Result<Vec<(String, i64)>> {
    let mut out = fs::read_dir(path)?
        .map(|entry| {
            let entry = entry?;
            // An entry that went away meanwhile is `other`.
            let kind = entry.file_type().map_or(0, kind);
            Ok((entry.file_name().to_string_lossy().into_owned(), kind))
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    out.sort_unstable();
    Ok(out)
}
/// Kind, size, permission bits, the four times in nanoseconds, device and inode; [`NO_TIME`] where the file system has
/// no creation time.
#[cfg(unix)]
pub(crate) fn facts(meta: &fs::Metadata) -> [i64; 9] {
    let time = |seconds: i64, nanoseconds: i64| seconds.saturating_mul(1_000_000_000).saturating_add(nanoseconds);
    let created = meta.created().ok().and_then(|at| match at.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_nanos()).ok(),
        Err(before) => i64::try_from(before.duration().as_nanos()).ok().map(|n| -n),
    });
    [
        kind(meta.file_type()),
        meta.size() as i64,
        i64::from(meta.mode() & 0o7777),
        time(meta.atime(), meta.atime_nsec()),
        time(meta.mtime(), meta.mtime_nsec()),
        time(meta.ctime(), meta.ctime_nsec()),
        created.unwrap_or(NO_TIME),
        meta.dev() as i64,
        meta.ino() as i64,
    ]
}
#[cfg(unix)]
const NO_TIME: i64 = i64::MIN;

pub(crate) fn handles(n: Native) -> bool {
    use Native::*;
    matches!(
        n,
        FsCwd
            | FsMkdir
            | FsMkdirAll
            | FsRmdir
            | FsUnlink
            | FsRename
            | FsRenameNoreplace
            | FsCopyFile
            | FsLink
            | FsSymlink
            | FsReadlink
            | FsChmod
            | FsDirectoryRemoveTree
            | FsFileContent
            | FsDirectorySync
            | FsPathKind
            | FsPathFacts
            | FsFileText
            | FsFilePut
            | FsDirectoryKinds
    )
}
/// fsync of the directory at `path`, so that a name made or replaced in it
/// survives a crash (#122). The directory is opened with O_DIRECTORY, so a
/// file is refused; `sync_all` is F_FULLFSYNC on macOS. Hosts without POSIX
/// directories answer `Unsupported`.
fn sync_directory(path: &Path) -> std::io::Result<()> {
    crate::host::native_fs::injected_fault("directory_sync")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(path)?
            .sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}
impl Heap {
    /// The natives that take a path as text (#1725).
    fn path_execute(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        use Native::*;
        let text = self.text(a[0])?;
        if text.is_empty() || text.contains('\0') {
            return Err(fail(n, "invalid_input", "Invalid filesystem path"));
        }
        let path = Path::new(text);
        let path = if path.is_absolute() { path.to_path_buf() } else { okkama_runtime_core::host::cwd().join(path) };
        match n {
            FsPathKind => match metadata(&path, a[1].bits != 0) {
                Ok(meta) => Ok(Slot::small(kind(meta.file_type()))),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {
                    Ok(Slot::small(-1))
                }
                Err(e) => Err(host(n, e)),
            },
            #[cfg(unix)]
            FsPathFacts => {
                let facts = facts(&metadata(&path, a[1].bits != 0).map_err(|e| host(n, e))?);
                Ok(self.allocate_array(facts.into_iter().map(Slot::small).collect())?)
            }
            FsFileText => {
                let bytes = fs::read(path).map_err(|e| host(n, e))?;
                let text = String::from_utf8(bytes).map_err(|_| fail(n, "invalid_data", "The file is not UTF-8"))?;
                Ok(self.allocate_text(text)?)
            }
            FsFilePut => {
                let append = a[2].bits != 0;
                let bytes = self.byte_slice(a[1])?;
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .write(!append)
                    .truncate(!append)
                    .append(append)
                    .open(path)
                    .map_err(|e| host(n, e))?;
                crate::host::native_fs::write_all_or_fault(&mut file, &bytes).map_err(|e| host(n, e))?;
                Ok(Slot::boolean(true))
            }
            FsDirectoryKinds => {
                let kinds = kinds(&path).map_err(|e| host(n, e))?;
                let entries = kinds
                    .into_iter()
                    .map(|(name, kind)| Ok((self.allocate_text(name)?, Slot::small(kind))))
                    .collect::<Result<Vec<_>, Error>>()?;
                Ok(self.map_new(entries.into_iter())?)
            }
            _ => Err(fail(n, "unsupported", "POSIX metadata unavailable")),
        }
    }
    pub(crate) fn directory_execute(
        &mut self,
        n: Native,
        a: &[Slot],
    ) -> Result<Slot, ProviderError> {
        use Native::*;
        let yes = Slot::boolean(true);
        if n == FsCwd {
            let path = self.working_directory()?;
            return Ok(self.native_byte_array(path.to_string_lossy().as_bytes().to_vec())?);
        }
        if matches!(n, FsPathKind | FsPathFacts | FsFileText | FsFilePut | FsDirectoryKinds) {
            return self.path_execute(n, a);
        }
        let path = self.fs_path(n, a[0])?;
        match n {
            FsMkdir | FsMkdirAll | FsChmod => {
                let mode = self
                    .int64(a[1])?
                    .filter(|v| (0..=0o777).contains(v))
                    .ok_or_else(|| fail(n, "invalid_input", "Invalid permission mode"))?
                    as u32;
                #[cfg(unix)]
                {
                    if n == FsMkdir || n == FsMkdirAll {
                        // mkdir_all makes every missing parent; an existing
                        // directory is then no failure (#125).
                        fs::DirBuilder::new().recursive(n == FsMkdirAll).mode(mode).create(path)
                    } else {
                        fs::set_permissions(path, fs::Permissions::from_mode(mode))
                    }
                    .map_err(|e| host(n, e))?;
                }
                #[cfg(not(unix))]
                {
                    let _ = (mode, path);
                    return Err(fail(
                        n,
                        "unsupported",
                        "Filesystem permission mode unavailable",
                    ));
                }
            }
            FsRmdir => {
                if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_dir()) {
                    return Err(fail(n, "invalid_input", "Not a directory"));
                }
                fs::remove_dir(path).map_err(|e| host(n, e))?;
            }
            FsUnlink => {
                if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
                    return Err(fail(n, "permission_denied", "Cannot unlink directory"));
                }
                fs::remove_file(path).map_err(|e| host(n, e))?;
            }
            FsRename | FsRenameNoreplace | FsLink => {
                let target = self.fs_path(n, a[1])?;
                if n == FsRename {
                    fs::rename(path, target)
                } else if n == FsRenameNoreplace {
                    okkama_runtime_core::native::fs::rename_noreplace(&path, &target)
                } else {
                    fs::hard_link(path, target)
                }
                .map_err(|e| host(n, e))?;
            }
            FsCopyFile => {
                let target = self.fs_path(n, a[1])?;
                okkama_runtime_core::native::fs::copy_file(&path, &target, a[2].bits != 0)
                    .map_err(|e| host(n, e))?;
            }
            FsSymlink => {
                let raw = self.native_bytes(a[0])?;
                let target = String::from_utf8_lossy(&raw);
                let link = self.fs_path(n, a[1])?;
                #[cfg(unix)]
                std::os::unix::fs::symlink(target.as_ref(), link).map_err(|e| host(n, e))?;
                #[cfg(not(unix))]
                {
                    let _ = (target, link);
                    return Err(fail(n, "unsupported", "Symlink creation unavailable"));
                }
            }
            FsReadlink => {
                let target = fs::read_link(path).map_err(|e| host(n, e))?;
                return Ok(self.native_byte_array(target.to_string_lossy().as_bytes().to_vec())?);
            }
            FsDirectoryRemoveTree => {
                let meta = fs::symlink_metadata(&path).map_err(|e| host(n, e))?;
                if !meta.is_dir() {
                    return Err(fail(n, "invalid_input", "Tree root must be a directory"));
                }
                fs::remove_dir_all(path).map_err(|e| host(n, e))?;
            }
            FsDirectorySync => sync_directory(&path).map_err(|e| host(n, e))?,
            FsFileContent => {
                return Ok(self.native_byte_array(fs::read(path).map_err(|e| host(n, e))?)?);
            }
            _ => return Err(Error("unsupported directory native".into()).into()),
        }
        Ok(yes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #122: a directory is synchronized; a file or a missing path is
    /// refused with the host's failure.
    #[test]
    fn sync_directory_takes_a_directory_only() {
        let root = std::env::temp_dir().join(format!("sparrow-directory-sync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        fs::write(root.join("file"), b"x").unwrap();
        sync_directory(&root).unwrap();
        let file = sync_directory(&root.join("file")).unwrap_err();
        assert_eq!(file.kind(), std::io::ErrorKind::NotADirectory);
        let missing = sync_directory(&root.join("missing")).unwrap_err();
        assert_eq!(missing.kind(), std::io::ErrorKind::NotFound);
        fs::remove_dir_all(&root).unwrap();
    }
}
