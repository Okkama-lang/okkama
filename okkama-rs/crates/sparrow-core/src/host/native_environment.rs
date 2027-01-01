//! The program's environment is the run's host session
//! (`okkama_runtime_core::host`, #40), shared with the bridged origin natives;
//! the process environment is never changed.
use crate::host::{
    Error,
    {Outcome, ProviderError},
    *,
};
use okkama_runtime_abi::{Native, NativeFailure};
use okkama_runtime_core::host;
use std::collections::BTreeMap;

pub(crate) fn handles(n: Native) -> bool {
    n.symbol().starts_with("runtime/environment@1::")
}
fn failed(n: Native, code: &str, message: &str) -> ProviderError {
    ProviderError::Native(NativeFailure {
        domain: "core.environment".into(),
        code: code.into(),
        operation: n.symbol().into(),
        message: message.into(),
    })
}
fn name(n: Native, s: &str) -> Result<String, ProviderError> {
    if s.is_empty() {
        return Err(failed(
            n,
            "invalid_input",
            "Environment name must not be empty",
        ));
    }
    if s.contains('\0') {
        return Err(failed(
            n,
            "invalid_input",
            "Environment name contains a zero byte",
        ));
    }
    if s.contains('=') {
        return Err(failed(
            n,
            "invalid_input",
            "Environment name contains \"=\"",
        ));
    }
    Ok(spelled(s))
}
/// A name as the host tells names apart.
fn spelled(s: &str) -> String {
    if cfg!(windows) {
        s.to_uppercase()
    } else {
        s.into()
    }
}
fn value(n: Native, s: &str) -> Result<String, ProviderError> {
    if s.contains('\0') {
        return Err(failed(
            n,
            "invalid_input",
            "Environment value contains a zero byte",
        ));
    }
    Ok(s.into())
}
/// The file that a command called `program` runs with `path` as its PATH, or "".
#[cfg(all(unix, feature = "host"))]
fn program_file(path: Option<&str>, program: &str) -> String {
    crate::host::process_host::program_file(&host::cwd(), path, program)
        .map(|found| found.to_string_lossy().into_owned())
        .unwrap_or_default()
}
#[cfg(not(all(unix, feature = "host")))]
fn program_file(_path: Option<&str>, _program: &str) -> String {
    String::new()
}
impl Heap {
    fn environment_map(
        &self,
        n: Native,
        slot: Slot,
    ) -> Result<BTreeMap<String, String>, ProviderError> {
        if slot.kind() != MAP {
            return Err(Error("expected environment map".into()).into());
        }
        let mut out = BTreeMap::new();
        for (key, content) in self.map_entries(slot)? {
            let name = name(n, self.text(key)?)?;
            let content = value(n, self.text(content)?)?;
            if out.insert(name, content).is_some() {
                return Err(failed(
                    n,
                    "invalid_input",
                    "Environment contains names that collide on this platform",
                ));
            }
        }
        Ok(out)
    }
    fn environment_publish(&mut self, values: BTreeMap<String, String>) -> Result<Slot, Error> {
        let mut entries = Vec::with_capacity(values.len());
        for (key, value) in values {
            entries.push((self.allocate_text(key)?, self.allocate_text(value)?));
        }
        self.map_new(entries.into_iter())
    }
    pub(crate) fn native_environment(&mut self, n: Native, a: &[Slot]) -> Result<Outcome, Error> {
        match self.environment_execute(n, a) {
            Ok(v) => Ok(Outcome::Value(v)),
            Err(ProviderError::Engine(e)) => Err(e),
            Err(ProviderError::Native(e)) => {
                let payload = self.native_failure_new(e)?;
                self.failure_new(crate::host::FailureKind::Native(payload))
                    .map(Outcome::Failure)
            }
        }
    }
    fn environment_execute(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        use Native::*;
        match n {
            EnvironmentEnvironmentSnapshot => {
                // What the process was started with is not the program's mistake: an entry that no variable can be
                // is left out, as one that is not UTF-8 is (#1467).
                let out = host::environment()
                    .iter()
                    .filter_map(|(key, content)| Some((name(n, key).ok()?, content.clone())))
                    .collect();
                Ok(self.environment_publish(out)?)
            }
            EnvironmentEnvironmentNormalize => {
                let out = self.environment_map(n, a[0])?;
                Ok(self.environment_publish(out)?)
            }
            EnvironmentEnvironmentName => Ok(self.allocate_text(spelled(self.text(a[0])?))?),
            EnvironmentEnvironmentProgram => {
                let found = {
                    let program = self.text(a[1])?;
                    let mut path = None;
                    for (key, content) in self.map_entries(a[0])? {
                        if self.text(key)? == "PATH" {
                            path = Some(self.text(content)?);
                        }
                    }
                    program_file(path, program)
                };
                Ok(self.allocate_text(found)?)
            }
            EnvironmentEnvironmentPathSeparator => {
                Ok(self.allocate_text(if cfg!(windows) { ";" } else { ":" }.into())?)
            }
            _ => Err(Error("unsupported environment native".into()).into()),
        }
    }
}
