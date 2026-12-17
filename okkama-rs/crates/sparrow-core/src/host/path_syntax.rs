//! Portable POSIX/Windows path syntax; no filesystem access or VM values.
#[cfg(test)]
mod oracle;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spec {
    Unix,
    Win32,
}

/// A separator of Windows paths.
fn separator(c: char) -> bool {
    matches!(c, '/' | '\\')
}

/// The length of the name at the start of `text`, up to a Windows separator.
fn name_length(text: &str) -> usize {
    text.find(separator).unwrap_or(text.len())
}

fn starts_with_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
}

/// The server's name after two equal separators (`\\server`, `//server`).
fn unc_server(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(r"\\").or_else(|| path.strip_prefix("//"))?;
    let length = name_length(rest);
    (length > 0).then(|| &rest[..length])
}

/// The length of the volume a Windows path starts with, a drive or `\\server\share`; 0 without one.
fn volume_length(path: &str) -> usize {
    if starts_with_drive(path) {
        return 2;
    }
    let Some(server) = unc_server(path) else {
        return 0;
    };
    let share = 2 + server.len() + 1;
    match path.get(share..).map_or(0, name_length) {
        0 => 0,
        length => share + length,
    }
}

/// Splits after the last separator; a final `.` or `..` belongs to the directory.
fn split_file(path: &str, separator: impl Fn(char) -> bool) -> (&str, &str) {
    let start = path.rfind(separator).map_or(0, |at| at + 1);
    match &path[start..] {
        "." | ".." if start > 0 => (path, ""),
        _ => path.split_at(start),
    }
}

/// One separator for several, no `.` segment behind a separator, no `./` at the start, no `..` above the root, no
/// separator at the end.
fn unix_canonpath(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut segments = path.split('/');
    // The first segment has no separator before it: a path of `.` alone stays.
    out.push_str(segments.next().unwrap_or_default());
    for segment in segments {
        if !out.ends_with('/') {
            out.push('/');
        }
        if segment != "." {
            out.push_str(segment);
        }
    }
    let mut path = out.as_str();
    if path != "./" {
        path = path.strip_prefix("./").unwrap_or(path);
    }
    if path.starts_with('/') {
        while let Some(rest) = path.strip_prefix("/..").filter(|rest| rest.is_empty() || rest.starts_with('/')) {
            path = if rest.is_empty() { "/" } else { rest };
        }
    }
    if path != "/" {
        path = path.strip_suffix('/').unwrap_or(path);
    }
    path.to_string()
}

fn win32_canon_cat(parts: &[String]) -> String {
    let first = parts[0].as_str();
    let (volume, rest) = if starts_with_drive(first) {
        let letter = first[..1].to_ascii_uppercase();
        match first[2..].strip_prefix(separator) {
            Some(rest) => (format!("{letter}:\\"), rest),
            None => (format!("{letter}:"), &first[2..]),
        }
    } else if let Some(server) = unc_server(first) {
        let mut volume = format!(r"\\{server}");
        let mut rest = &first[2 + server.len()..];
        let share = rest.get(1..).map_or(0, name_length);
        if share > 0 {
            volume.push('\\');
            volume.push_str(&rest[1..=share]);
            rest = &rest[1 + share..];
        }
        volume.push('\\');
        (volume, rest.strip_prefix(separator).unwrap_or(rest))
    } else if let Some(rest) = first.strip_prefix(separator) {
        ("\\".to_string(), rest)
    } else {
        (String::new(), first)
    };
    let rooted = volume.ends_with('\\');
    let mut names: Vec<&str> = Vec::new();
    for name in rest.split(separator).chain(parts[1..].iter().flat_map(|part| part.split(separator))) {
        match name {
            "" | "." => {}
            ".." if names.last().is_some_and(|last| *last != "..") => {
                names.pop();
            }
            // Nothing is above a root.
            ".." if rooted => {}
            _ => names.push(name),
        }
    }
    let path = names.join("\\");
    if path.is_empty() && volume.starts_with(r"\\") {
        return volume[..volume.len() - 1].to_string();
    }
    if path.is_empty() && volume.is_empty() {
        return ".".to_string();
    }
    volume + &path
}

impl Spec {
    pub(crate) fn canonpath(self, path: &str) -> String {
        match self {
            Spec::Unix => unix_canonpath(path),
            Spec::Win32 => {
                if path.is_empty() {
                    String::new()
                } else {
                    win32_canon_cat(&[path.to_string()])
                }
            }
        }
    }

    fn win32_cat(parts: &[String]) -> String {
        let mut list = parts.to_vec();
        if list[0].is_empty() {
            list[0] = "/".into();
        } else if list[0].len() == 2 && starts_with_drive(&list[0]) {
            list[0].push('\\');
        }
        win32_canon_cat(&list)
    }

    fn catdir(self, parts: &[String]) -> String {
        match self {
            Spec::Unix => {
                let joined: String = parts.iter().map(|part| format!("{part}/")).collect();
                unix_canonpath(&joined)
            }
            Spec::Win32 => {
                if parts.is_empty() {
                    String::new()
                } else {
                    Self::win32_cat(parts)
                }
            }
        }
    }

    fn catfile(self, parts: &[String]) -> String {
        match self {
            Spec::Unix => {
                let file = unix_canonpath(parts.last().expect("parts"));
                if parts.len() == 1 {
                    return file;
                }
                let mut dir = self.catdir(&parts[..parts.len() - 1]);
                if !dir.ends_with('/') {
                    dir.push('/');
                }
                dir + &file
            }
            Spec::Win32 => {
                if parts.is_empty() {
                    win32_canon_cat(&["/".to_string()])
                } else {
                    Self::win32_cat(parts)
                }
            }
        }
    }

    pub(crate) fn absolute(self, path: &str) -> bool {
        match self {
            Spec::Unix => path.starts_with('/'),
            Spec::Win32 => {
                let root = if starts_with_drive(path) { 2 } else { 0 };
                path[root..].starts_with(separator)
            }
        }
    }

    fn splitpath(self, path: &str) -> [String; 3] {
        match self {
            Spec::Unix => {
                let (directory, file) = split_file(path, |c| c == '/');
                [String::new(), directory.to_string(), file.to_string()]
            }
            Spec::Win32 => {
                let (volume, rest) = path.split_at(volume_length(path));
                let (directory, file) = split_file(rest, separator);
                [volume.to_string(), directory.to_string(), file.to_string()]
            }
        }
    }

    fn splitdir(self, directories: &str) -> Vec<String> {
        if directories.is_empty() {
            return Vec::new();
        }
        match self {
            Spec::Unix => directories.split('/').map(str::to_string).collect(),
            Spec::Win32 => directories.split(separator).map(str::to_string).collect(),
        }
    }

    fn catpath(self, volume: &str, directory: &str, file: &str) -> String {
        match self {
            Spec::Unix => {
                if !directory.is_empty()
                    && !file.is_empty()
                    && !directory.ends_with('/')
                    && !file.starts_with('/')
                {
                    format!("{directory}/{file}")
                } else {
                    format!("{directory}{file}")
                }
            }
            Spec::Win32 => {
                let mut volume = volume.to_string();
                // Two separators, the server, a separator and the share, and nothing behind them.
                let names: Vec<&str> = volume.split(separator).collect();
                if let ["", "", server, share] = names[..]
                    && !server.is_empty()
                    && !share.is_empty()
                    && directory.starts_with(|c| !separator(c))
                {
                    let first = if volume.starts_with('/') { '/' } else { '\\' };
                    volume.push(first);
                }
                volume.push_str(directory);
                if !(volume.len() == 2 && starts_with_drive(&volume))
                    && volume.ends_with(|c| !separator(c))
                    && file.contains(|c| !separator(c))
                {
                    let used = volume.chars().find(|c| separator(*c)).unwrap_or('\\');
                    volume.push(used);
                }
                volume + file
            }
        }
    }

    fn rootdir(self) -> &'static str {
        match self {
            Spec::Unix => "/",
            Spec::Win32 => "\\",
        }
    }
}

/// The anchor of a path (its volume and root, `""` for a relative path), then
/// its names: `.` and repeated separators go away, `..` stays (#124).
pub(crate) fn path_parts(spec: Spec, path: &str) -> Vec<String> {
    let canonical = spec.canonpath(path);
    let [volume, directory, file] = spec.splitpath(&canonical);
    let rooted = directory.starts_with('/') || (matches!(spec, Spec::Win32) && directory.starts_with('\\'));
    let mut parts = vec![format!("{volume}{}", if rooted { spec.rootdir() } else { "" })];
    parts.extend(spec.splitdir(&directory).into_iter().filter(|name| !name.is_empty() && name != "."));
    if !file.is_empty() && file != "." {
        parts.push(file);
    }
    parts
}

pub(crate) fn joined(spec: Spec, parts: &[String]) -> String {
    let mut joined = parts[0].clone();
    for part in &parts[1..] {
        joined = if spec.absolute(part) {
            part.clone()
        } else {
            spec.catfile(&[joined, part.clone()])
        };
    }
    joined
}

pub(crate) fn path_parent(spec: Spec, path: &str) -> String {
    let split = spec.splitpath(path);
    if !split[2].is_empty() {
        let parent = spec.catpath(&split[0], &split[1], "");
        return spec.canonpath(if parent.is_empty() { "." } else { &parent });
    }
    let mut segments = spec.splitdir(&split[1]);
    let rooted = segments.len() > 1 && segments[0].is_empty();
    while segments.len() > 1 && segments.last().is_some_and(String::is_empty) {
        segments.pop();
    }
    segments.pop();
    // The parent of a root is the root itself, also behind a volume (`C:\`).
    let directory = if segments.is_empty() {
        if rooted { spec.rootdir().to_string() } else { String::new() }
    } else {
        spec.catdir(&segments)
    };
    let mut parent = spec.catpath(&split[0], &directory, "");
    if parent.is_empty() && spec.absolute(path) {
        parent = spec.rootdir().to_string();
    }
    if parent.is_empty() {
        parent = ".".into();
    }
    spec.canonpath(&parent)
}
