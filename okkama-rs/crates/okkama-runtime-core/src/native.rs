//! Native providers Sparrow does not implement itself. The only entry is
//! [`execute`], called by Sparrow's bridge (`sparrow-core/src/host/native_origin.rs`)
//! for the natives its host routes to `ORIGIN`; every other native has a
//! Sparrow provider and never reaches this crate (#1016). A native without a
//! provider here is an explicit [`Error::Unsupported`]. `fs` also
//! holds the few items Sparrow's own providers call directly, as do
//! [`rfc3339_text`] and [`display_invalid_index`]. Native identifiers
//! and signatures live in runtime-abi.
use crate::{
    Value, ValueError,
    abi::{Native, NativeFailure},
    heap::ArrayHeap,
};
// The host's providers (feature `host`, #1124); the rest are pure (`providers`).
#[cfg(feature = "host")]
pub(crate) mod application;
#[cfg(feature = "host")]
pub use application::terminal_columns;
pub(crate) mod cldr;
#[cfg(feature = "host")]
pub(crate) mod collation;
pub(crate) mod compression;
pub(crate) mod formats;
#[cfg(feature = "host")]
pub mod fs;
#[cfg(feature = "host")]
pub(crate) mod host;
// IDNA and the public suffixes here serve the name checks of `x509` only.
#[cfg(feature = "host")]
pub(crate) mod idna;
pub(crate) mod json;
pub(crate) mod json_split;
pub(crate) mod math;
pub(crate) mod misc;
#[cfg(feature = "host")]
pub(crate) mod net;
#[cfg(feature = "crypto")]
pub(crate) mod secure;
#[cfg(feature = "host")]
pub(crate) mod signal;
pub(crate) mod text;
pub(crate) mod time;
pub(crate) mod unicode;
pub(crate) mod value;
#[cfg(feature = "host")]
pub(crate) mod x509;

pub(crate) mod inspect;
pub(crate) mod support;

#[cfg(feature = "host")]
pub use signal::keep as keep_signals;
/// Two text helpers of every log line that Sparrow's text provider calls
/// directly (#1180): the bridge cost more than their work.
pub use time::rfc3339_text;
pub use unicode::display_invalid_index;

/// Provider state belongs to one execution, not a process-global VM singleton.
#[derive(Debug, Default)]
pub struct Context {
    /// Имена enum программы без модуля и их case (`debug.data_dump`).
    pub enums: Vec<(String, Vec<String>)>,
    /// Имена объектов программы и их полей по порядку (`debug/dumper`).
    pub objects: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidState(String),
    /// No provider for this native here: Sparrow provides it itself.
    Unsupported(String),
    Trap(String),
    Failure(NativeFailure),
}
impl From<ValueError> for Error {
    fn from(error: ValueError) -> Self {
        Self::InvalidState(error.message)
    }
}

pub fn execute(
    native: Native,
    args: &[Value],
    arrays: &mut ArrayHeap,
    context: &mut Context,
) -> Result<Value, Error> {
    if args.len() != native.parameters().len() {
        return Err(Error::InvalidState(
            "native argument count does not match ABI".into(),
        ));
    }
    match provider(native) {
        Some(Provider::Misc) => misc::execute(native, args, context),
        Some(Provider::Json) => json::execute(native, args, arrays),
        Some(Provider::Math) => math::execute(native, args, context),
        #[cfg(feature = "host")]
        Some(Provider::Host) => host::execute(native, args),
        Some(Provider::Value) => value::execute(native, args),
        Some(Provider::Unicode) => unicode::execute(native, args),
        #[cfg(feature = "host")]
        Some(Provider::X509) => x509::execute(native, args),
        #[cfg(feature = "host")]
        Some(Provider::Application) => application::execute(native, args),
        #[cfg(feature = "host")]
        Some(Provider::Collation) => collation::execute(native, args),
        Some(Provider::Time) => time::execute(native, args),
        Some(Provider::Formats) => formats::execute(native, args),
        Some(Provider::Text) => text::execute(native, args),
        Some(Provider::Compression) => compression::execute(native, args, arrays),
        #[cfg(feature = "host")]
        Some(Provider::Signal) => signal::execute(native, args),
        Some(Provider::Cldr) => cldr::execute(native, args),
        #[cfg(feature = "crypto")]
        Some(Provider::Secure) => secure::execute(native, args),
        None => Err(not_provided(native)),
    }
}

/// #1234: what the widths and precisions of a `runtime/format::sprintf_values` pattern add to its text at most, in
/// bytes: an engine measures it against a memory budget before the call builds it.
pub fn sprintf_field_bytes(pattern: &str) -> u64 {
    math::field_bytes(pattern)
}

/// Whether [`execute`] has a provider for `native`; the others are refused
/// with [`Error::Unsupported`]. Sparrow checks its `ORIGIN` routes against it.
pub fn provides(native: Native) -> bool {
    provider(native).is_some()
}

/// The CLDR files and their families (#1125: what a program that reads CLDR needs, in a build without them).
pub use cldr::FILES as CLDR_FILES;

/// Give the CLDR family of `file` (`cldr-dates.dat`: gzip text, as in `data/`) to a build without the tables
/// (feature `cldr` off); a family already there stays. The playground fetches the files a program needs first.
pub fn provide_cldr(file: &str, gzip: &[u8]) -> Result<(), String> {
    cldr::provide(file, gzip)
}

/// The refusal for a native Sparrow provides itself (#1016).
fn not_provided(native: Native) -> Error {
    Error::Unsupported(format!(
        "native is not provided by runtime-core: {}",
        native.symbol()
    ))
}

/// Provider, исполняющий native.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Provider {
    Misc,
    Json,
    Math,
    #[cfg(feature = "host")]
    Host,
    Value,
    Unicode,
    #[cfg(feature = "host")]
    X509,
    #[cfg(feature = "host")]
    Application,
    #[cfg(feature = "host")]
    Collation,
    Time,
    Formats,
    Text,
    Compression,
    #[cfg(feature = "host")]
    Signal,
    Cldr,
    #[cfg(feature = "crypto")]
    Secure,
}

/// Provider native по таблице, заполненной один раз [`route`]: при вызове —
/// индекс, а не сравнение строк модуля.
fn provider(native: Native) -> Option<Provider> {
    static PROVIDERS: std::sync::OnceLock<Vec<Option<Provider>>> = std::sync::OnceLock::new();
    PROVIDERS.get_or_init(|| {
        let mut providers = Vec::new();
        for native in Native::ALL {
            let at = *native as usize;
            if providers.len() <= at {
                providers.resize(at + 1, None);
            }
            providers[at] = route(*native);
        }
        providers
    })[native as usize]
}

/// Providers по модулю символа (`runtime/x509@1::…` → `runtime/x509`): only
/// the natives Sparrow's host routes to `ORIGIN` (`sparrow-core/src/host/mod.rs`,
/// `classify`). The rest are `None`.
fn route(native: Native) -> Option<Provider> {
    if matches!(native, Native::UnicodeCharacterDisplayInvalidIndex | Native::TimeZoneRfc3339Text) {
        return None;
    }
    let name = native.name();
    Some(match native.module() {
        #[cfg(feature = "crypto")]
        "runtime/crypto" => Provider::Misc,
        "runtime/debug" | "runtime/diff" | "runtime/math_aggregate" | "runtime/layout" => Provider::Misc,
        "runtime/json" if name.starts_with("json_split_") => Provider::Json,
        "runtime/format" | "runtime/statistics" | "runtime/random_distribution" => Provider::Math,
        "runtime/random" => Provider::Math,
        #[cfg(feature = "crypto")]
        "runtime/system" if name.starts_with("secure_") => Provider::Secure,
        #[cfg(feature = "host")]
        "runtime/system"
            if !matches!(
                native,
                Native::SystemSystemPlatform
                    | Native::SystemSystemArchitecture
                    | Native::SystemSystemByteOrder
            ) =>
        {
            Provider::Host
        }
        "runtime/uuid" | "runtime/unicode_normalization" => Provider::Value,
        "runtime/unicode_character" => Provider::Unicode,
        #[cfg(feature = "host")]
        "runtime/x509" => Provider::X509,
        #[cfg(feature = "host")]
        "runtime/application" | "runtime/account" => Provider::Application,
        #[cfg(feature = "host")]
        "runtime/collation" | "runtime/locale" => Provider::Collation,
        "runtime/time_zone" => Provider::Time,
        "runtime/io_decorators" | "runtime/pem" | "runtime/template" => Provider::Formats,
        "runtime/hpack" | "runtime/collections" => Provider::Text,
        "runtime/number_text" if name.starts_with("float_parse") => Provider::Text,
        _ if compression::handles(native) => Provider::Compression,
        #[cfg(feature = "host")]
        _ if signal::handles(native) => Provider::Signal,
        _ if cldr::handles(native) => Provider::Cldr,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1016: a native Sparrow provides itself is refused by name, not run by
    /// a twin provider; the routed ones still reach theirs.
    #[test]
    fn natives_without_a_provider_here_are_refused_explicitly() {
        let mut context = Context::default();
        for native in [Native::Utf8Encode, Native::StdoutFlush, Native::SystemSystemPlatform] {
            let args = vec![Value::Str("x".into()); native.parameters().len()];
            assert_eq!(provider(native), None, "{}", native.symbol());
            let refused = execute(native, &args, &mut ArrayHeap, &mut context).err();
            assert_eq!(refused, Some(not_provided(native)), "{}", native.symbol());
        }
        #[cfg(feature = "host")]
        {
            let routed = execute(Native::SystemSystemCpuCount, &[], &mut ArrayHeap, &mut context);
            assert!(matches!(routed, Ok(Value::Int(_))), "{routed:?}");
            assert_eq!(provider(Native::X509SystemCertificates), Some(Provider::X509));
        }
        assert_eq!(provider(Native::JsonJsonSplitState), Some(Provider::Json));
        assert_eq!(provider(Native::JsonJsonParseState), None);
    }

    /// #1124: a build without the host (wasm32) has no provider for the host's natives and refuses them by name,
    /// as it refuses Sparrow's own; the pure providers still answer.
    #[cfg(not(feature = "host"))]
    #[test]
    fn a_build_without_the_host_refuses_its_natives_by_name() {
        let mut context = Context::default();
        for native in [
            Native::SystemSystemCpuCount,
            Native::X509SystemCertificates,
            Native::CollationCollationKey,
            Native::AccountAccountCurrentUser,
        ] {
            assert!(!provides(native), "{}", native.symbol());
            let args = vec![Value::Str("x".into()); native.parameters().len()];
            let refused = execute(native, &args, &mut ArrayHeap, &mut context).err();
            assert_eq!(refused, Some(not_provided(native)), "{}", native.symbol());
        }
        assert!(provides(Native::JsonJsonSplitState) && provides(Native::LayoutDedent));
        let crypto = cfg!(feature = "crypto");
        assert_eq!(provides(Native::CryptoDigest), crypto);
    }
}
