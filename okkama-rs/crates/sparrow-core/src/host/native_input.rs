//! Standard input retains unread bytes across raw/line calls.
use crate::host::{
    Error,
    {Outcome, ProviderError},
    *,
};
use okkama_runtime_abi::{Native, NativeFailure};
use std::{collections::VecDeque, io::Read};
#[derive(Debug, Default)]
pub(crate) struct Stdin {
    bytes: VecDeque<u8>,
    eof: bool,
    /// An embedding's standard input (#1125: the playground's field, given before the run), read instead of the
    /// process's; after it, end of input.
    buffer: Option<std::io::Cursor<Vec<u8>>>,
}
fn fail(n: Native, code: &str, message: &str) -> ProviderError {
    ProviderError::Native(NativeFailure {
        domain: "core.stdio".into(),
        code: code.into(),
        operation: n.symbol().into(),
        message: message.into(),
    })
}
pub(crate) fn handles(n: Native) -> bool {
    matches!(n, Native::StdinRead | Native::StdinReadLine)
}
impl Stdin {
    fn fill(&mut self, n: Native, input: &mut dyn Read, size: usize) -> Result<(), ProviderError> {
        let mut bytes = vec![0; size];
        let size = loop {
            match input.read(&mut bytes) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Ok(size) => break size,
                Err(e) => {
                    return Err(fail(
                        n,
                        crate::host::io_code(e.kind()),
                        "Cannot read standard input",
                    ));
                }
            }
        };
        if size == 0 {
            self.eof = true;
        }
        self.bytes.extend(&bytes[..size]);
        Ok(())
    }
    fn read(
        &mut self,
        n: Native,
        input: &mut dyn Read,
        count: usize,
    ) -> Result<Vec<u8>, ProviderError> {
        if n == Native::StdinRead {
            if self.bytes.is_empty() && !self.eof {
                self.fill(n, input, count)?;
            }
            return Ok(self.bytes.drain(..count.min(self.bytes.len())).collect());
        }
        let mut scanned = 0;
        loop {
            if let Some(at) = self.bytes.iter().skip(scanned).position(|b| *b == b'\n') {
                return Ok(self.bytes.drain(..scanned + at + 1).collect());
            }
            if self.eof {
                return Ok(self.bytes.drain(..).collect());
            }
            scanned = self.bytes.len();
            self.fill(n, input, 4096)?;
        }
    }
}
impl Heap {
    /// Standard input is `bytes`, then end of input (#1125).
    pub(crate) fn set_stdin(&mut self, bytes: Vec<u8>) {
        self.stdin = Some(Box::new(Stdin { buffer: Some(std::io::Cursor::new(bytes)), ..Stdin::default() }));
    }

    pub(crate) fn native_input(&mut self, n: Native, a: &[Slot]) -> Result<Outcome, Error> {
        match self.input_execute(n, a) {
            Ok(v) => Ok(Outcome::Value(v)),
            Err(ProviderError::Engine(e)) => Err(e),
            Err(ProviderError::Native(e)) => {
                let p = self.native_failure_new(e)?;
                self.failure_new(crate::host::FailureKind::Native(p))
                    .map(Outcome::Failure)
            }
        }
    }
    fn input_execute(&mut self, n: Native, a: &[Slot]) -> Result<Slot, ProviderError> {
        use Native::*;
        // A prompt on a terminal shows before the program waits (#132).
        let _ = okkama_runtime_core::stdout::before_input();
        let count = if n == StdinRead {
            use num_traits::ToPrimitive;
            let limit = self.bigint(a[0])?.into_owned();
            if limit <= 0.into() {
                return Err(fail(
                    n,
                    "invalid_input",
                    "Standard input read size must be positive",
                ));
            }
            limit.to_i64().unwrap_or(i64::MAX).min(65536) as usize
        } else {
            0
        };
        let state = self.stdin.get_or_insert_with(Default::default);
        let mut buffer = state.buffer.take();
        let bytes = match buffer.as_mut() {
            Some(buffer) => state.read(n, buffer, count),
            None => state.read(n, &mut std::io::stdin().lock(), count),
        };
        state.buffer = buffer;
        let bytes = bytes?;
        Ok(self.native_byte_array(bytes)?)
    }
}
