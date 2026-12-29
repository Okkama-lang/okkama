//! `import "DIR/*";`: a folder as one module (#1534).
//!
//! The rule: a name of `"DIR/*"` means what the import of the one file that declares it would make it mean. So the
//! graph walk turns a folder's import into imports of the files whose names the importing file uses, each found as an
//! exact import finds it ([`ModuleLoader::folder`]); no other file of the folder is parsed. Which names a file
//! declares is read from its tokens, and only when its text contains a name that is looked for.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::modules::ModuleLoader;
use crate::syntax::lexer;
use crate::syntax::token::TokenKind;

/// What a declaration is, for an editor's list of a folder's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameKind {
    Object,
    Role,
    Enum,
    Native,
    Const,
}

/// The names a file declares at module level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub public: Vec<(String, NameKind)>,
    pub hidden: HashSet<String>,
}

impl Names {
    /// The names of `text`. A file in the middle of an edit gives those that can be told.
    pub fn of(text: &str) -> Names {
        let mut names = Names::default();
        let tokens = lexer::lex(text).tokens;
        let mut depth = 0usize;
        let mut hidden = false;
        let mut at = 0;
        while let Some(token) = tokens.get(at) {
            at += 1;
            let kind = match token.kind {
                TokenKind::LeftBrace | TokenKind::LeftParen | TokenKind::LeftBracket => {
                    depth += 1;
                    continue;
                }
                TokenKind::RightBrace | TokenKind::RightParen | TokenKind::RightBracket => {
                    depth = depth.saturating_sub(1);
                    hidden &= depth > 0;
                    continue;
                }
                _ if depth > 0 => continue,
                TokenKind::Identifier if &text[token.span.range()] == "hidden" => {
                    hidden = true;
                    continue;
                }
                TokenKind::Semicolon => {
                    hidden = false;
                    continue;
                }
                TokenKind::Object => NameKind::Object,
                TokenKind::Role => NameKind::Role,
                TokenKind::Enum => NameKind::Enum,
                TokenKind::Const => NameKind::Const,
                TokenKind::Native => {
                    while tokens.get(at).is_some_and(|next| matches!(next.kind, TokenKind::Async | TokenKind::Object)) {
                        at += 1;
                    }
                    if tokens.get(at.wrapping_sub(1)).is_some_and(|last| last.kind == TokenKind::Object) {
                        NameKind::Object
                    } else {
                        NameKind::Native
                    }
                }
                _ => continue,
            };
            let Some(name) = tokens.get(at) else { break };
            let text = text[name.span.range()].to_string();
            at += 1;
            if std::mem::take(&mut hidden) {
                names.hidden.insert(text);
            } else {
                names.public.push((text, kind));
            }
        }
        names
    }

    fn declares(&self, name: &str) -> bool {
        self.public.iter().any(|(public, _)| public == name)
    }
}

/// A file of a folder: the path an exact import names it by, its id, its text.
struct File {
    path: String,
    id: String,
    text: Rc<str>,
}

/// The folders' files read so far, by id.
#[derive(Default)]
pub(super) struct Folders {
    texts: HashMap<String, Option<Rc<str>>>,
    names: HashMap<String, Rc<Names>>,
}

impl Folders {
    /// The files of `folder` as `importer` sees them; `None` when no import root has the folder.
    fn files(&mut self, folder: &str, importer: &str, skip: &HashSet<String>, loader: &mut dyn ModuleLoader) -> Option<Vec<File>> {
        let mut files = Vec::new();
        for (name, id) in loader.folder(folder, importer)? {
            if skip.contains(&id) {
                continue;
            }
            let text = self.texts.entry(id.clone()).or_insert_with(|| loader.read(&id).map(Rc::from));
            if let Some(text) = text.clone() {
                files.push(File { path: format!("{folder}/{name}"), id, text });
            }
        }
        Some(files)
    }

    fn names_of(&mut self, file: &File) -> Rc<Names> {
        self.names.entry(file.id.clone()).or_insert_with(|| Rc::new(Names::of(&file.text))).clone()
    }

    /// The files of `folder` that declare `wanted`, as paths of exact imports; `skip` holds the ids of the files that
    /// are the importing module itself. A name that only `hidden` declarations have brings their files: the checker
    /// says it is hidden. A name nothing declares may stand in a file that does not parse: that file's error is the
    /// answer then. `None` when no import root has the folder.
    pub(super) fn needed(
        &mut self,
        folder: &str,
        importer: &str,
        wanted: &[String],
        taken: bool,
        skip: &HashSet<String>,
        loader: &mut dyn ModuleLoader,
    ) -> Result<Option<Vec<String>>, String> {
        let Some(files) = self.files(folder, importer, skip, loader) else { return Ok(None) };
        let mut chosen = vec![false; files.len()];
        for name in wanted {
            let mentioning: Vec<usize> = (0..files.len()).filter(|&at| files[at].text.contains(name.as_str())).collect();
            let mut found = false;
            for &at in &mentioning {
                if self.names_of(&files[at]).declares(name) {
                    chosen[at] = true;
                    found = true;
                }
            }
            if found {
                continue;
            }
            for &at in &mentioning {
                if self.names_of(&files[at]).hidden.contains(name) {
                    chosen[at] = true;
                    found = true;
                }
            }
            // `io.close` may be an action of a local value `io`: only a name that can be nothing else is missing.
            if found || !(taken || name.starts_with(|first: char| first.is_ascii_uppercase())) {
                continue;
            }
            for &at in &mentioning {
                loader.load(&files[at].path, importer)?;
            }
        }
        Ok(Some(files.into_iter().zip(chosen).filter(|(_, chosen)| *chosen).map(|(file, _)| file.path).collect()))
    }

    /// Every public name of `folder` and the path of its file, for an editor.
    pub(super) fn listed(&mut self, folder: &str, importer: &str, loader: &mut dyn ModuleLoader) -> Vec<(String, NameKind, String)> {
        let Some(files) = self.files(folder, importer, &HashSet::new(), loader) else { return Vec::new() };
        let mut listed = Vec::new();
        for file in &files {
            listed.extend(self.names_of(file).public.iter().map(|(name, kind)| (name.clone(), *kind, file.path.clone())));
        }
        listed
    }
}

/// The public names of `"FOLDER/*"` as the file `importer` sees them, with the path of each one's file.
pub fn folder_names(folder: &str, importer: &str, loader: &mut dyn ModuleLoader) -> Vec<(String, NameKind, String)> {
    Folders::default().listed(folder, importer, loader)
}

#[cfg(test)]
mod tests {
    use super::{NameKind, Names};

    #[test]
    fn names_are_the_module_level_declarations() {
        let names = Names::of(
            "module m;\nimport \"io/*\" take Stdout;\n// object Comment {}\nobject A<T> does R { B(); inner() is void { let object_like = \"object S {}\"; } }\n\
             hidden object H {}\nhidden role HR {}\nrole R { test \"t\" {} }\nenum E is Error = (one(text is string), two);\n\
             hidden const SECRET = [1, 2];\nconst LIMIT = 10;\nnative async sleep_ms(duration is int) is void;\nnative object Handle;\n\
             shows A::Reader { }\ntest \"x\" { let a = 1; }\nmain() is int { 0; }\n",
        );
        let public: Vec<(&str, NameKind)> = names.public.iter().map(|(name, kind)| (name.as_str(), *kind)).collect();
        assert_eq!(
            public,
            [
                ("A", NameKind::Object),
                ("R", NameKind::Role),
                ("E", NameKind::Enum),
                ("LIMIT", NameKind::Const),
                ("sleep_ms", NameKind::Native),
                ("Handle", NameKind::Object),
            ]
        );
        let mut hidden: Vec<&str> = names.hidden.iter().map(String::as_str).collect();
        hidden.sort_unstable();
        assert_eq!(hidden, ["H", "HR", "SECRET"]);
    }
}
