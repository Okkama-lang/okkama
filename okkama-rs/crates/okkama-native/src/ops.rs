//! Операции хостовой криптографии над байтами (без unsafe; исключение — один
//! тест #1026 в конце файла, `drop_in_place` для проверки обнуления сида
//! Ed25519, #1097). Каждая операция —
//! имя и список байтовых аргументов; целые передаются десятичным ASCII.
//! Случайность: аргумент-зерно (энтропию выбирает вызывающий), явная операция
//! `random`, а у RSA — `SystemRandom` aws-lc.

use std::fmt;

use aes_gcm::aead::{Aead, AeadInOut, KeyInit, Payload};
use blake2::digest::consts::{U16, U20, U28, U32, U48, U64};
use hmac::Mac;
use sha2::Digest;
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

/// Отказ операции: категория для переносимого кода отказа и текст.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Неверные аргументы: длины, ключи, параметры, кодировки.
    Invalid(String),
    /// Проверка подлинности не прошла (AEAD-тег, общий секрет из малой подгруппы).
    Authentication(String),
    /// Алгоритм или операция не поддерживаются.
    Unsupported(String),
    /// Сбой провайдера.
    Failed(String),
}

impl Error {
    pub fn message(&self) -> &str {
        match self {
            Error::Invalid(text)
            | Error::Authentication(text)
            | Error::Unsupported(text)
            | Error::Failed(text) => text,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

fn invalid(text: impl Into<String>) -> Error {
    Error::Invalid(text.into())
}

fn arity(args: &[&[u8]], count: usize, op: &str) -> Result<()> {
    if args.len() == count {
        Ok(())
    } else {
        let plural = if count == 1 { "" } else { "s" };
        Err(invalid(format!("{op} takes {count} argument{plural}")))
    }
}

fn number(bytes: &[u8], what: &str) -> Result<u64> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| invalid(format!("{what} is not a decimal integer")))?;
    if text.is_empty() || text.len() > 19 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid(format!("{what} is not a decimal integer")));
    }
    text.parse()
        .map_err(|_| invalid(format!("{what} is not a decimal integer")))
}

fn fixed<const N: usize>(bytes: &[u8], what: &str) -> Result<[u8; N]> {
    bytes
        .try_into()
        .map_err(|_| invalid(format!("{what} must be {N} bytes")))
}

/// A fixed-size secret, zeroed when dropped (#1015): seeds and private keys
/// copied out of the arguments.
fn secret<const N: usize>(bytes: &[u8], what: &str) -> Result<zeroize::Zeroizing<[u8; N]>> {
    fixed::<N>(bytes, what).map(zeroize::Zeroizing::new)
}

fn truth(value: bool) -> Vec<u8> {
    vec![u8::from(value)]
}

// ---- дайджесты с состоянием ----

/// Состояние дайджеста или MAC; клон — независимая ветвь (неизменяемые
/// successor-объекты std).
#[derive(Clone)]
pub enum Hasher {
    Sha224(sha2::Sha224),
    Sha256(sha2::Sha256),
    Sha384(sha2::Sha384),
    Sha512(sha2::Sha512),
    Sha512_256(sha2::Sha512_256),
    Sha3_224(sha3::Sha3_224),
    Sha3_256(sha3::Sha3_256),
    Sha3_384(sha3::Sha3_384),
    Sha3_512(sha3::Sha3_512),
    Shake128(shake::Shake128),
    Shake256(shake::Shake256),
    Blake2b16(blake2::Blake2b<U16>),
    Blake2b20(blake2::Blake2b<U20>),
    Blake2b28(blake2::Blake2b<U28>),
    Blake2b32(blake2::Blake2b<U32>),
    Blake2b48(blake2::Blake2b<U48>),
    Blake2b64(blake2::Blake2b<U64>),
    Blake2s16(blake2::Blake2s<U16>),
    Blake2s20(blake2::Blake2s<U20>),
    Blake2s28(blake2::Blake2s<U28>),
    Blake2s32(blake2::Blake2s<U32>),
    Blake2bMac(blake2::Blake2bMac512),
    Blake2sMac(blake2::Blake2sMac256),
    HmacSha224(hmac::Hmac<sha2::Sha224>),
    HmacSha256(hmac::Hmac<sha2::Sha256>),
    HmacSha384(hmac::Hmac<sha2::Sha384>),
    HmacSha512(hmac::Hmac<sha2::Sha512>),
    HmacSha3_256(hmac::SimpleHmac<sha3::Sha3_256>),
    HmacSha3_512(hmac::SimpleHmac<sha3::Sha3_512>),
}

impl fmt::Debug for Hasher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hasher")
    }
}

fn hmac_key<M: hmac::digest::KeyInit>(key: &[u8]) -> Result<M> {
    M::new_from_slice(key).map_err(|_| invalid("invalid MAC key length"))
}

impl Hasher {
    /// Новое состояние: `algorithm` — имя алгоритма; `key` — ключ MAC
    /// (пустой у бесключевых); `length` — длина вывода BLAKE2.
    pub fn new(algorithm: &str, key: &[u8], length: usize) -> Result<Self> {
        let keyless = |hasher: Hasher| {
            if key.is_empty() {
                Ok(hasher)
            } else {
                Err(invalid(format!("{algorithm} takes no key")))
            }
        };
        match algorithm {
            "sha224" => keyless(Hasher::Sha224(sha2::Sha224::new())),
            "sha256" => keyless(Hasher::Sha256(sha2::Sha256::new())),
            "sha384" => keyless(Hasher::Sha384(sha2::Sha384::new())),
            "sha512" => keyless(Hasher::Sha512(sha2::Sha512::new())),
            "sha512-256" => keyless(Hasher::Sha512_256(sha2::Sha512_256::new())),
            "sha3-224" => keyless(Hasher::Sha3_224(sha3::Sha3_224::new())),
            "sha3-256" => keyless(Hasher::Sha3_256(sha3::Sha3_256::new())),
            "sha3-384" => keyless(Hasher::Sha3_384(sha3::Sha3_384::new())),
            "sha3-512" => keyless(Hasher::Sha3_512(sha3::Sha3_512::new())),
            "shake128" => keyless(Hasher::Shake128(shake::Shake128::default())),
            "shake256" => keyless(Hasher::Shake256(shake::Shake256::default())),
            "blake2b" => keyless(match length {
                16 => Hasher::Blake2b16(Default::default()),
                20 => Hasher::Blake2b20(Default::default()),
                28 => Hasher::Blake2b28(Default::default()),
                32 => Hasher::Blake2b32(Default::default()),
                48 => Hasher::Blake2b48(Default::default()),
                64 => Hasher::Blake2b64(Default::default()),
                _ => {
                    return Err(invalid(
                        "BLAKE2b output length must be 16, 20, 28, 32, 48 or 64",
                    ));
                }
            }),
            "blake2s" => keyless(match length {
                16 => Hasher::Blake2s16(Default::default()),
                20 => Hasher::Blake2s20(Default::default()),
                28 => Hasher::Blake2s28(Default::default()),
                32 => Hasher::Blake2s32(Default::default()),
                _ => return Err(invalid("BLAKE2s output length must be 16, 20, 28 or 32")),
            }),
            "blake2b-mac" => {
                if key.is_empty() || key.len() > 64 {
                    return Err(invalid("BLAKE2b key must be 1..64 bytes"));
                }
                Ok(Hasher::Blake2bMac(hmac_key(key)?))
            }
            "blake2s-mac" => {
                if key.is_empty() || key.len() > 32 {
                    return Err(invalid("BLAKE2s key must be 1..32 bytes"));
                }
                Ok(Hasher::Blake2sMac(hmac_key(key)?))
            }
            "hmac-sha224" => Ok(Hasher::HmacSha224(hmac_key(key)?)),
            "hmac-sha256" => Ok(Hasher::HmacSha256(hmac_key(key)?)),
            "hmac-sha384" => Ok(Hasher::HmacSha384(hmac_key(key)?)),
            "hmac-sha512" => Ok(Hasher::HmacSha512(hmac_key(key)?)),
            "hmac-sha3-256" => Ok(Hasher::HmacSha3_256(hmac_key(key)?)),
            "hmac-sha3-512" => Ok(Hasher::HmacSha3_512(hmac_key(key)?)),
            other => Err(Error::Unsupported(format!(
                "unknown digest algorithm {other}"
            ))),
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        use shake::Update;
        match self {
            Hasher::Sha224(state) => Digest::update(state, data),
            Hasher::Sha256(state) => Digest::update(state, data),
            Hasher::Sha384(state) => Digest::update(state, data),
            Hasher::Sha512(state) => Digest::update(state, data),
            Hasher::Sha512_256(state) => Digest::update(state, data),
            Hasher::Sha3_224(state) => Digest::update(state, data),
            Hasher::Sha3_256(state) => Digest::update(state, data),
            Hasher::Sha3_384(state) => Digest::update(state, data),
            Hasher::Sha3_512(state) => Digest::update(state, data),
            Hasher::Shake128(state) => Update::update(state, data),
            Hasher::Shake256(state) => Update::update(state, data),
            Hasher::Blake2b16(state) => Digest::update(state, data),
            Hasher::Blake2b20(state) => Digest::update(state, data),
            Hasher::Blake2b28(state) => Digest::update(state, data),
            Hasher::Blake2b32(state) => Digest::update(state, data),
            Hasher::Blake2b48(state) => Digest::update(state, data),
            Hasher::Blake2b64(state) => Digest::update(state, data),
            Hasher::Blake2s16(state) => Digest::update(state, data),
            Hasher::Blake2s20(state) => Digest::update(state, data),
            Hasher::Blake2s28(state) => Digest::update(state, data),
            Hasher::Blake2s32(state) => Digest::update(state, data),
            Hasher::Blake2bMac(state) => Mac::update(state, data),
            Hasher::Blake2sMac(state) => Mac::update(state, data),
            Hasher::HmacSha224(state) => Mac::update(state, data),
            Hasher::HmacSha256(state) => Mac::update(state, data),
            Hasher::HmacSha384(state) => Mac::update(state, data),
            Hasher::HmacSha512(state) => Mac::update(state, data),
            Hasher::HmacSha3_256(state) => Mac::update(state, data),
            Hasher::HmacSha3_512(state) => Mac::update(state, data),
        }
    }

    /// Результат копии состояния (само состояние не меняется); `length` —
    /// длина вывода XOF (SHAKE), у остальных игнорируется.
    pub fn finish(&self, length: usize) -> Result<Vec<u8>> {
        use shake::{ExtendableOutput, XofReader};
        Ok(match self.clone() {
            Hasher::Sha224(state) => state.finalize().to_vec(),
            Hasher::Sha256(state) => state.finalize().to_vec(),
            Hasher::Sha384(state) => state.finalize().to_vec(),
            Hasher::Sha512(state) => state.finalize().to_vec(),
            Hasher::Sha512_256(state) => state.finalize().to_vec(),
            Hasher::Sha3_224(state) => state.finalize().to_vec(),
            Hasher::Sha3_256(state) => state.finalize().to_vec(),
            Hasher::Sha3_384(state) => state.finalize().to_vec(),
            Hasher::Sha3_512(state) => state.finalize().to_vec(),
            Hasher::Shake128(state) => {
                xof_length(length)?;
                let mut out = vec![0; length];
                state.finalize_xof().read(&mut out);
                out
            }
            Hasher::Shake256(state) => {
                xof_length(length)?;
                let mut out = vec![0; length];
                state.finalize_xof().read(&mut out);
                out
            }
            Hasher::Blake2b16(state) => state.finalize().to_vec(),
            Hasher::Blake2b20(state) => state.finalize().to_vec(),
            Hasher::Blake2b28(state) => state.finalize().to_vec(),
            Hasher::Blake2b32(state) => state.finalize().to_vec(),
            Hasher::Blake2b48(state) => state.finalize().to_vec(),
            Hasher::Blake2b64(state) => state.finalize().to_vec(),
            Hasher::Blake2s16(state) => state.finalize().to_vec(),
            Hasher::Blake2s20(state) => state.finalize().to_vec(),
            Hasher::Blake2s28(state) => state.finalize().to_vec(),
            Hasher::Blake2s32(state) => state.finalize().to_vec(),
            Hasher::Blake2bMac(state) => state.finalize().into_bytes().to_vec(),
            Hasher::Blake2sMac(state) => state.finalize().into_bytes().to_vec(),
            Hasher::HmacSha224(state) => state.finalize().into_bytes().to_vec(),
            Hasher::HmacSha256(state) => state.finalize().into_bytes().to_vec(),
            Hasher::HmacSha384(state) => state.finalize().into_bytes().to_vec(),
            Hasher::HmacSha512(state) => state.finalize().into_bytes().to_vec(),
            Hasher::HmacSha3_256(state) => state.finalize().into_bytes().to_vec(),
            Hasher::HmacSha3_512(state) => state.finalize().into_bytes().to_vec(),
        })
    }
}

fn xof_length(length: usize) -> Result<()> {
    if (1..=1 << 20).contains(&length) {
        Ok(())
    } else {
        Err(invalid("XOF output length must be 1..1048576"))
    }
}

/// Одноразовый дайджест (для операций, принимающих имя хеша). BLAKE2 и SHAKE
/// берут свою полную длину (64/32 байта; SHAKE — 32 и 64, по уровню
/// стойкости), а не нулевую, на которой они всегда отказывали (#1015).
fn digest(algorithm: &str, data: &[u8]) -> Result<Vec<u8>> {
    let length = match algorithm {
        "blake2b" | "shake256" => 64,
        "blake2s" | "shake128" => 32,
        _ => 0,
    };
    let mut hasher = Hasher::new(algorithm, &[], length)?;
    hasher.update(data);
    hasher.finish(length)
}

// ---- операции ----

/// Выполнить операцию `op` над аргументами.
pub fn call(op: &str, args: &[&[u8]]) -> Result<Vec<u8>> {
    match op {
        "random" => {
            arity(args, 1, op)?;
            let size = number(args[0], "size")?;
            if size > 1 << 24 {
                return Err(invalid("random size exceeds 16777216"));
            }
            let mut out = vec![0; size as usize];
            crate::secure::fill(&mut out)?;
            Ok(out)
        }
        "ct-equal" => {
            arity(args, 2, op)?;
            Ok(truth(
                args[0].len() == args[1].len() && bool::from(args[0].ct_eq(args[1])),
            ))
        }
        "digest" => {
            arity(args, 2, op)?;
            let algorithm = std::str::from_utf8(args[0]).map_err(|_| invalid("algorithm name"))?;
            digest(algorithm, args[1])
        }
        _ if op.starts_with("hkdf-") => hkdf(&op[5..], args),
        _ if op.starts_with("pbkdf2-") => pbkdf2(&op[7..], args),
        "argon2" => argon2_raw(args),
        "argon2-phc" => argon2_phc(args),
        "argon2-verify" => argon2_verify(args),
        _ if op.starts_with("aead-seal:") => aead(&op[10..], args, Sealing::Seal),
        _ if op.starts_with("aead-open:") => aead(&op[10..], args, Sealing::Open),
        _ if op.starts_with("aead-seal-front:") => aead(&op[16..], args, Sealing::SealFront),
        _ if op.starts_with("aead-open-front:") => aead(&op[16..], args, Sealing::OpenFront),
        _ if op.starts_with("ed25519-") => ed25519(&op[8..], args),
        _ if op.starts_with("x25519-") => x25519(&op[7..], args),
        _ if op.starts_with("ecdsa-") => ecdsa(&op[6..], args),
        _ if op.starts_with("rsa-") => rsa_op(&op[4..], args),
        "pkcs8-algorithm" => {
            arity(args, 1, op)?;
            pkcs8_algorithm(args[0])
        }
        "spki-algorithm" => {
            arity(args, 1, op)?;
            spki_algorithm(args[0])
        }
        #[cfg(feature = "aws-lc")]
        "x509-key" => {
            arity(args, 1, op)?;
            Ok(crate::x509::key(args[0])?.into_bytes())
        }
        #[cfg(feature = "aws-lc")]
        "x509-verify" => {
            arity(args, 4, op)?;
            Ok(truth(crate::x509::verify(args[0], args[1], args[2], args[3])?))
        }
        #[cfg(not(feature = "aws-lc"))]
        "x509-key" | "x509-verify" => Err(without_aws_lc(op)),
        other => Err(Error::Unsupported(format!(
            "unknown crypto operation {other}"
        ))),
    }
}

fn hkdf(hash: &str, args: &[&[u8]]) -> Result<Vec<u8>> {
    arity(args, 4, "hkdf")?;
    let (ikm, salt, info) = (args[0], args[1], args[2]);
    let length = number(args[3], "length")? as usize;
    let salt = if salt.is_empty() { None } else { Some(salt) };
    match hash {
        "sha224" => hkdf_expanded::<hmac::Hmac<sha2::Sha224>>(salt, ikm, info, length),
        "sha256" => hkdf_expanded::<hmac::Hmac<sha2::Sha256>>(salt, ikm, info, length),
        "sha384" => hkdf_expanded::<hmac::Hmac<sha2::Sha384>>(salt, ikm, info, length),
        "sha512" => hkdf_expanded::<hmac::Hmac<sha2::Sha512>>(salt, ikm, info, length),
        "sha3-256" => hkdf_expanded::<hmac::SimpleHmac<sha3::Sha3_256>>(salt, ikm, info, length),
        "sha3-512" => hkdf_expanded::<hmac::SimpleHmac<sha3::Sha3_512>>(salt, ikm, info, length),
        other => Err(Error::Unsupported(format!("unknown HKDF hash {other}"))),
    }
}

/// HKDF extract and expand over the HMAC `M`.
fn hkdf_expanded<M: hkdf::HmacImpl>(salt: Option<&[u8]>, ikm: &[u8], info: &[u8], length: usize) -> Result<Vec<u8>> {
    // RFC 5869: at most 255 hash lengths. Checked before the buffer is
    // allocated, or a huge length aborts the process (#1015).
    let refused = || invalid("HKDF output length must be 1..255 hash lengths");
    if length == 0 || length > 255 * <M as hmac::digest::OutputSizeUser>::output_size() {
        return Err(refused());
    }
    let mut out = vec![0; length];
    hkdf::GenericHkdf::<M>::new(salt, ikm).expand(info, &mut out).map_err(|_| refused())?;
    Ok(out)
}

/// Rounds between two looks at the interrupt flag (#238): a round is one
/// HMAC, well under a microsecond.
const PBKDF2_POLL: u32 = 4096;

/// PBKDF2 (RFC 8018 §5.2) over the keyed MAC `M`, as `pbkdf2::pbkdf2_hmac`
/// computes it, but up to 2^32 rounds can take minutes: between rounds it
/// gives up once the run's interrupt flag is raised (see [`interruptible`]).
fn pbkdf2_rounds<M: Mac + hmac::digest::KeyInit + Clone>(
    password: &[u8],
    salt: &[u8],
    rounds: u32,
    out: &mut [u8],
) -> Result<()> {
    let prf: M = hmac_key(password)?;
    let size = <M as hmac::digest::OutputSizeUser>::output_size();
    for (index, block) in out.chunks_mut(size).enumerate() {
        let mut mac = prf.clone();
        mac.update(salt);
        mac.update(&(index as u32 + 1).to_be_bytes());
        let mut chained = mac.finalize().into_bytes();
        let mut sum = chained.clone();
        for round in 1..rounds {
            if round.is_multiple_of(PBKDF2_POLL) && interrupted() {
                chained.as_mut_slice().zeroize();
                sum.as_mut_slice().zeroize();
                return Err(Error::Failed("PBKDF2 interrupted".into()));
            }
            let mut mac = prf.clone();
            mac.update(&chained);
            chained = mac.finalize().into_bytes();
            for (total, byte) in sum.iter_mut().zip(chained.iter()) {
                *total ^= byte;
            }
        }
        block.copy_from_slice(&sum[..block.len()]);
        // The intermediate PRF outputs are key material (#1015).
        chained.as_mut_slice().zeroize();
        sum.as_mut_slice().zeroize();
    }
    Ok(())
}

thread_local! {
    /// The interrupt flag of the run a host operation serves (#238).
    static INTERRUPT: std::cell::RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `body` with long operations watching the run's interrupt `flag`
/// (#238): PBKDF2 gives up between rounds once it is raised, with an error
/// the caller replaces by the run's interruption.
pub fn interruptible<R>(flag: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>, body: impl FnOnce() -> R) -> R {
    struct Restore(Option<std::sync::Arc<std::sync::atomic::AtomicBool>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            INTERRUPT.with(|slot| *slot.borrow_mut() = previous);
        }
    }
    let _restore = Restore(INTERRUPT.with(|slot| slot.replace(flag)));
    body()
}

fn interrupted() -> bool {
    INTERRUPT.with(|slot| {
        slot.borrow().as_ref().is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
    })
}

fn pbkdf2(hash: &str, args: &[&[u8]]) -> Result<Vec<u8>> {
    arity(args, 4, "pbkdf2")?;
    let (password, salt) = (args[0], args[1]);
    let rounds = number(args[2], "iterations")?;
    let length = number(args[3], "length")? as usize;
    if rounds == 0 || rounds > u64::from(u32::MAX) {
        return Err(invalid("PBKDF2 iterations must be 1..4294967295"));
    }
    if !(1..=1 << 16).contains(&length) {
        return Err(invalid("PBKDF2 output length must be 1..65536"));
    }
    let rounds = rounds as u32;
    let mut out = vec![0; length];
    match hash {
        "sha224" => pbkdf2_rounds::<hmac::Hmac<sha2::Sha224>>(password, salt, rounds, &mut out)?,
        "sha256" => pbkdf2_rounds::<hmac::Hmac<sha2::Sha256>>(password, salt, rounds, &mut out)?,
        "sha384" => pbkdf2_rounds::<hmac::Hmac<sha2::Sha384>>(password, salt, rounds, &mut out)?,
        "sha512" => pbkdf2_rounds::<hmac::Hmac<sha2::Sha512>>(password, salt, rounds, &mut out)?,
        "sha3-256" => pbkdf2_rounds::<hmac::SimpleHmac<sha3::Sha3_256>>(password, salt, rounds, &mut out)?,
        "sha3-512" => pbkdf2_rounds::<hmac::SimpleHmac<sha3::Sha3_512>>(password, salt, rounds, &mut out)?,
        "sha1" => {
            return Err(Error::Unsupported(
                "PBKDF2-HMAC-SHA1 is not provided".into(),
            ));
        }
        other => return Err(Error::Unsupported(format!("unknown PBKDF2 hash {other}"))),
    }
    Ok(out)
}

fn argon2_params(args: &[&[u8]], length: Option<usize>) -> Result<argon2::Params> {
    let memory = number(args[0], "memory")?;
    let time = number(args[1], "iterations")?;
    let lanes = number(args[2], "parallelism")?;
    let params = argon2::Params::new(
        u32::try_from(memory).map_err(|_| invalid("Argon2 memory"))?,
        u32::try_from(time).map_err(|_| invalid("Argon2 iterations"))?,
        u32::try_from(lanes).map_err(|_| invalid("Argon2 parallelism"))?,
        length,
    )
    .map_err(|error| invalid(format!("invalid Argon2 parameters: {error}")))?;
    Ok(params)
}

/// Argon2id, version 0x13 unless a stored hash names another.
fn argon2id(version: argon2::Version, params: argon2::Params) -> argon2::Argon2<'static> {
    argon2::Argon2::new(argon2::Algorithm::Argon2id, version, params)
}

/// Argon2 of `password` and `salt` into `out`, its memory blocks (derived from
/// the password) in a buffer zeroed before it is freed (#1026). The crate's own
/// `hash_password_into` frees them unzeroed, `zeroize` feature or not.
fn argon2_into(hasher: &argon2::Argon2<'_>, password: &[u8], salt: &[u8], out: &mut [u8]) -> argon2::Result<()> {
    argon2_into_with(hasher, password, salt, out, |_| {})
}

/// [`argon2_into`], with `inspect` shown the blocks after they are zeroed (tests).
fn argon2_into_with(
    hasher: &argon2::Argon2<'_>,
    password: &[u8],
    salt: &[u8],
    out: &mut [u8],
    inspect: impl FnOnce(&[argon2::Block]),
) -> argon2::Result<()> {
    let count = hasher.params().block_count();
    let mut blocks: Vec<argon2::Block> = Vec::new();
    blocks.try_reserve_exact(count).map_err(|_| argon2::Error::OutOfMemory)?;
    blocks.resize(count, argon2::Block::default());
    let result = hasher.hash_password_into_with_memory(password, salt, out, &mut blocks[..]);
    blocks.iter_mut().for_each(Zeroize::zeroize);
    inspect(&blocks);
    result
}

/// A PHC hash of `password` with `salt`, as `PasswordHasher::hash_password_with_salt`
/// makes it, through [`argon2_into`].
fn argon2_hash(
    version: argon2::Version,
    params: argon2::Params,
    password: &[u8],
    salt: &[u8],
) -> argon2::password_hash::Result<argon2::PasswordHash> {
    use argon2::password_hash::phc::{Output, ParamsString, Salt};
    let salt = Salt::new(salt)?;
    let hasher = argon2id(version, params);
    let params = hasher.params();
    let mut buffer = [0u8; Output::MAX_LENGTH];
    let out = buffer
        .get_mut(..params.output_len().unwrap_or(argon2::Params::DEFAULT_OUTPUT_LEN))
        .ok_or(argon2::password_hash::Error::OutputSize)?;
    argon2_into(&hasher, password, &salt, out)?;
    Ok(argon2::PasswordHash {
        algorithm: argon2::Algorithm::Argon2id.ident(),
        version: Some(version.into()),
        params: ParamsString::try_from(params)?,
        salt: Some(salt),
        hash: Some(Output::new(out)?),
    })
}

/// `argon2(password, salt, memory_kib, iterations, parallelism, length)` — сырой вывод Argon2id.
fn argon2_raw(args: &[&[u8]]) -> Result<Vec<u8>> {
    arity(args, 6, "argon2")?;
    let length = number(args[5], "length")? as usize;
    let hasher = argon2id(argon2::Version::V0x13, argon2_params(&args[2..5], Some(length))?);
    let mut out = vec![0; length];
    argon2_into(&hasher, args[0], args[1], &mut out).map_err(|error| invalid(format!("Argon2: {error}")))?;
    Ok(out)
}

/// `argon2-phc(password, salt, memory_kib, iterations, parallelism)` — строка PHC.
fn argon2_phc(args: &[&[u8]]) -> Result<Vec<u8>> {
    arity(args, 5, "argon2-phc")?;
    let params = argon2_params(&args[2..5], None)?;
    let hash = argon2_hash(argon2::Version::V0x13, params, args[0], args[1]).map_err(|error| invalid(format!("Argon2: {error}")))?;
    Ok(hash.to_string().into_bytes())
}

/// The largest Argon2 cost a stored hash may ask for: std's `Argon2Policy`
/// bounds (memory 4 GiB in KiB, 1000 iterations, 255 lanes).
const ARGON2_MAX_MEMORY_KIB: u32 = 4_194_304;
const ARGON2_MAX_ITERATIONS: u32 = 1000;
const ARGON2_MAX_PARALLELISM: u32 = 255;

/// `argon2-verify(phc, password)` — `[1]`/`[0]`.
fn argon2_verify(args: &[&[u8]]) -> Result<Vec<u8>> {
    arity(args, 2, "argon2-verify")?;
    let text = std::str::from_utf8(args[0]).map_err(|_| invalid("PHC string is not UTF-8"))?;
    let hash = argon2::password_hash::phc::PasswordHash::new(text)
        .map_err(|error| invalid(format!("invalid PHC string: {error}")))?;
    if hash.algorithm.as_str() != "argon2id" {
        return Err(Error::Unsupported(
            "only argon2id PHC strings are verified".into(),
        ));
    }
    // The cost comes from the stored string: bound it as Argon2Policy does,
    // or a crafted hash costs terabytes or hours to verify (#1015).
    let params = argon2::Params::try_from(&hash)
        .map_err(|error| invalid(format!("invalid PHC string: {error}")))?;
    if params.m_cost() > ARGON2_MAX_MEMORY_KIB
        || params.t_cost() > ARGON2_MAX_ITERATIONS
        || params.p_cost() > ARGON2_MAX_PARALLELISM
    {
        return Err(invalid("Argon2 cost in the PHC string is beyond the policy limits"));
    }
    // As `PasswordVerifier::verify_password` does, through `argon2_hash` (#1026):
    // the hash of the password with the stored salt and parameters, compared
    // in constant time (`Output`'s equality).
    let (Some(salt), Some(expected)) = (&hash.salt, &hash.hash) else {
        return Ok(truth(false));
    };
    let Ok(version) = hash.version.map(argon2::Version::try_from).transpose() else {
        return Ok(truth(false));
    };
    let computed = argon2_hash(version.unwrap_or_default(), params, args[1], salt);
    Ok(truth(computed.is_ok_and(|computed| computed.hash.as_ref() == Some(expected))))
}

/// What an AEAD call does; the `Front` ones keep the nonce in front of the sealed message, written
/// once and never copied: SealFront returns it there, OpenFront reads it there (its nonce argument is
/// empty).
#[derive(Clone, Copy, PartialEq)]
enum Sealing {
    Seal,
    Open,
    SealFront,
    OpenFront,
}

fn aead(algorithm: &str, args: &[&[u8]], sealing: Sealing) -> Result<Vec<u8>> {
    arity(args, 4, "aead")?;
    let (key, nonce, aad, data) = (args[0], args[1], args[2], args[3]);
    let failed = || Error::Authentication("authentication failed".into());
    macro_rules! run {
        ($cipher:ty, $key_len:expr, $nonce_len:expr) => {{
            if key.len() != $key_len {
                return Err(invalid(format!(
                    "{algorithm} key must be {} bytes",
                    $key_len
                )));
            }
            let (nonce, data) = if sealing == Sealing::OpenFront {
                data.split_at_checked($nonce_len).ok_or_else(failed)?
            } else {
                (nonce, data)
            };
            if nonce.len() != $nonce_len {
                return Err(invalid(format!(
                    "{algorithm} nonce must be {} bytes",
                    $nonce_len
                )));
            }
            let cipher = <$cipher>::new_from_slice(key).map_err(|_| invalid("AEAD key"))?;
            let front = nonce;
            let nonce = nonce.try_into().map_err(|_| invalid("AEAD nonce"))?;
            match sealing {
                Sealing::Seal => cipher
                    .encrypt(nonce, Payload { msg: data, aad })
                    .map_err(|_| Error::Failed("AEAD encryption".into())),
                Sealing::SealFront => {
                    let mut sealed = Vec::with_capacity(front.len() + data.len() + 16);
                    sealed.extend_from_slice(front);
                    sealed.extend_from_slice(data);
                    let tag = cipher
                        .encrypt_inout_detached(nonce, aad, (&mut sealed[$nonce_len..]).into())
                        .map_err(|_| Error::Failed("AEAD encryption".into()))?;
                    sealed.extend_from_slice(&tag);
                    Ok(sealed)
                }
                Sealing::Open | Sealing::OpenFront => {
                    cipher.decrypt(nonce, Payload { msg: data, aad }).map_err(|_| failed())
                }
            }
        }};
    }
    match algorithm {
        "aes-128-gcm" => run!(aes_gcm::Aes128Gcm, 16, 12),
        "aes-256-gcm" => run!(aes_gcm::Aes256Gcm, 32, 12),
        "chacha20-poly1305" => run!(chacha20poly1305::ChaCha20Poly1305, 32, 12),
        "xchacha20-poly1305" => run!(chacha20poly1305::XChaCha20Poly1305, 32, 24),
        other => Err(Error::Unsupported(format!("unknown AEAD {other}"))),
    }
}

fn ed25519(op: &str, args: &[&[u8]]) -> Result<Vec<u8>> {
    // The family name in messages: "ed25519-public takes 1 argument" (#1015).
    let name = format!("ed25519-{op}");
    use ed25519_dalek::pkcs8::{
        DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey,
    };
    use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
    let signing = |seed: &[u8]| -> Result<SigningKey> {
        Ok(SigningKey::from_bytes(&*secret::<32>(seed, "Ed25519 seed")?))
    };
    let verifying = |raw: &[u8]| -> Result<VerifyingKey> {
        VerifyingKey::from_bytes(&fixed::<32>(raw, "Ed25519 public key")?)
            .map_err(|_| invalid("invalid Ed25519 public key"))
    };
    match op {
        "public" => {
            arity(args, 1, &name)?;
            Ok(signing(args[0])?.verifying_key().to_bytes().to_vec())
        }
        "sign" => {
            arity(args, 2, &name)?;
            Ok(signing(args[0])?.sign(args[1]).to_bytes().to_vec())
        }
        "verify" => {
            arity(args, 3, &name)?;
            let key = verifying(args[0])?;
            let signature =
                ed25519_dalek::Signature::from_bytes(&fixed::<64>(args[2], "Ed25519 signature")?);
            Ok(truth(key.verify_strict(args[1], &signature).is_ok()))
        }
        "pkcs8" => {
            arity(args, 1, &name)?;
            // PKCS#8 v1 (RFC 8410, 48 байт) без открытого ключа — как OpenSSL.
            let pair = ed25519_dalek::pkcs8::KeypairBytes {
                secret_key: *secret::<32>(args[0], "Ed25519 seed")?,
                public_key: None,
            };
            let der = pair
                .to_pkcs8_der()
                .map_err(|_| Error::Failed("PKCS#8 encoding".into()))?;
            Ok(der.as_bytes().to_vec())
        }
        "from-pkcs8" => {
            arity(args, 1, &name)?;
            let key = SigningKey::from_pkcs8_der(args[0])
                .map_err(|_| invalid("invalid Ed25519 PKCS#8 key"))?;
            Ok(key.to_bytes().to_vec())
        }
        "spki" => {
            arity(args, 1, &name)?;
            let der = verifying(args[0])?
                .to_public_key_der()
                .map_err(|_| Error::Failed("SPKI encoding".into()))?;
            Ok(der.as_bytes().to_vec())
        }
        "from-spki" => {
            arity(args, 1, &name)?;
            let key = VerifyingKey::from_public_key_der(args[0])
                .map_err(|_| invalid("invalid Ed25519 SPKI key"))?;
            Ok(key.to_bytes().to_vec())
        }
        other => Err(Error::Unsupported(format!(
            "unknown Ed25519 operation {other}"
        ))),
    }
}

fn x25519(op: &str, args: &[&[u8]]) -> Result<Vec<u8>> {
    // The family name in messages: "x25519-public takes 1 argument" (#1015).
    let name = format!("x25519-{op}");
    use x25519_dalek::{PublicKey, StaticSecret};
    match op {
        "public" => {
            arity(args, 1, &name)?;
            let secret = StaticSecret::from(*self::secret::<32>(args[0], "X25519 private key")?);
            Ok(PublicKey::from(&secret).as_bytes().to_vec())
        }
        "shared" => {
            arity(args, 2, &name)?;
            let secret = StaticSecret::from(*self::secret::<32>(args[0], "X25519 private key")?);
            let peer = PublicKey::from(fixed::<32>(args[1], "X25519 public key")?);
            let shared = secret.diffie_hellman(&peer);
            if !shared.was_contributory() {
                return Err(Error::Authentication(
                    "X25519 peer key is not contributory".into(),
                ));
            }
            Ok(shared.as_bytes().to_vec())
        }
        other => Err(Error::Unsupported(format!(
            "unknown X25519 operation {other}"
        ))),
    }
}

/// ECDSA verification through RustCrypto (#1142): the path of a build without
/// aws-lc, answering as aws-lc does. The key is DER SubjectPublicKeyInfo of a
/// point on the curve, or the operation fails. The signature is strict DER (a
/// SEQUENCE of two minimally encoded non-negative INTEGERs, definite short
/// lengths, nothing after it) with r and s in [1, n-1]; anything else is a
/// refusal, not a failure. A high S is accepted. With aws-lc only the tests
/// use it, to hold the two paths to the same answers.
#[cfg(any(test, not(feature = "aws-lc")))]
macro_rules! ecdsa_verify_rustcrypto {
    ($curve:ident, $digest:ty, $args:expr) => {{
        use $curve::ecdsa::signature::hazmat::PrehashVerifier;
        use $curve::{ecdsa::VerifyingKey, pkcs8::DecodePublicKey};
        let args: &[&[u8]] = $args;
        arity(args, 3, "ecdsa verify")
            .and_then(|()| VerifyingKey::from_public_key_der(args[0]).map_err(|_| invalid("invalid ECDSA SPKI key")))
            .map(|key| {
                truth(match $curve::ecdsa::Signature::from_der(args[2]) {
                    Ok(signature) => key.verify_prehash(&<$digest as sha2::Digest>::digest(args[1]), &signature).is_ok(),
                    Err(_) => false,
                })
            })
    }};
}

/// ECDSA on one curve (#943). Signing stays on RustCrypto for the RFC 6979
/// deterministic nonces the std module promises, from the secret scalar alone
/// (a `SigningKey` would derive the public key a second time); verification
/// runs on aws-lc, five times faster, and on RustCrypto in a build without it
/// (#1142). All accept a high S, as the curves do not normalize it.
macro_rules! ecdsa_curve {
    ($curve:ident, $point:ty, $digest:ty, $verifying:expr, $op:expr, $args:expr) => {{
        use $curve::ecdsa::SigningKey;
        use $curve::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey};
        let args = $args;
        match $op {
            // Скаляр из байт энтропии: вне диапазона — повтор с новыми байтами у вызывающего.
            "from-scalar" => {
                arity(args, 1, "ecdsa from-scalar")?;
                let secret = $curve::SecretKey::from_slice(args[0]).map_err(|_| invalid("scalar out of range"))?;
                let der = secret.to_pkcs8_der().map_err(|_| Error::Failed("PKCS#8 encoding".into()))?;
                Ok(der.as_bytes().to_vec())
            }
            "public" => {
                arity(args, 1, "ecdsa public")?;
                let key = SigningKey::from_pkcs8_der(args[0]).map_err(|_| invalid("invalid ECDSA PKCS#8 key"))?;
                let der = key.verifying_key().to_public_key_der().map_err(|_| Error::Failed("SPKI encoding".into()))?;
                Ok(der.as_bytes().to_vec())
            }
            "sign" => {
                arity(args, 2, "ecdsa sign")?;
                // Decoding checks an embedded public key against the scalar.
                let secret = $curve::SecretKey::from_pkcs8_der(args[0]).map_err(|_| invalid("invalid ECDSA PKCS#8 key"))?;
                let digest = <$digest as sha2::Digest>::digest(args[1]);
                let mut scalar = secret.to_nonzero_scalar();
                let (signature, _) = ecdsa::hazmat::sign_prehashed_rfc6979::<$point, $digest>(
                    &scalar,
                    &digest,
                    &[],
                );
                // The scalar is `Copy`: the copy made here is zeroed too (#1015).
                scalar.zeroize();
                Ok(signature.to_der().as_bytes().to_vec())
            }
            // `$verifying` names aws-lc's algorithm; without aws-lc it is never expanded.
            #[cfg(feature = "aws-lc")]
            "verify" => {
                use $curve::{ecdsa::VerifyingKey, pkcs8::DecodePublicKey};
                arity(args, 3, "ecdsa verify")?;
                let key = VerifyingKey::from_public_key_der(args[0]).map_err(|_| invalid("invalid ECDSA SPKI key"))?;
                let point = key.to_sec1_point(false);
                let public = aws_lc_rs::signature::UnparsedPublicKey::new($verifying, point.as_bytes());
                Ok(truth(public.verify(args[1], args[2]).is_ok()))
            }
            #[cfg(not(feature = "aws-lc"))]
            "verify" => ecdsa_verify_rustcrypto!($curve, $digest, args),
            other => Err(Error::Unsupported(format!("unknown ECDSA operation {other}"))),
        }
    }};
}

/// An operation that needs aws-lc, in a build without it (#1124: wasm32).
#[cfg(not(feature = "aws-lc"))]
fn without_aws_lc(op: &str) -> Error {
    Error::Unsupported(format!("{op} needs aws-lc, which this build does not have"))
}

fn ecdsa(op: &str, args: &[&[u8]]) -> Result<Vec<u8>> {
    let (curve, action) = op
        .split_once('-')
        .ok_or_else(|| invalid("ECDSA operation"))?;
    match curve {
        "p256" => ecdsa_curve!(
            p256,
            p256::NistP256,
            sha2::Sha256,
            &aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1,
            action,
            args
        ),
        "p384" => ecdsa_curve!(
            p384,
            p384::NistP384,
            sha2::Sha384,
            &aws_lc_rs::signature::ECDSA_P384_SHA384_ASN1,
            action,
            args
        ),
        other => Err(Error::Unsupported(format!("unknown ECDSA curve {other}"))),
    }
}

/// RSA is aws-lc's alone: a build without it refuses every RSA operation.
#[cfg(not(feature = "aws-lc"))]
fn rsa_op(op: &str, _args: &[&[u8]]) -> Result<Vec<u8>> {
    Err(without_aws_lc(&format!("rsa-{op}")))
}

/// RSA через aws-lc: закрытые операции (генерация, подпись, расшифровка OAEP)
/// постоянного времени с ослеплением (RUSTSEC-2023-0071 у крейта `rsa`, #70).
/// Случайность генерации, соли PSS и OAEP берётся из CSPRNG aws-lc.
#[cfg(feature = "aws-lc")]
fn rsa_op(op: &str, args: &[&[u8]]) -> Result<Vec<u8>> {
    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::rsa::{
        KeyPair, KeySize, OaepAlgorithm, OaepPrivateDecryptingKey, OaepPublicEncryptingKey, PrivateDecryptingKey,
        PublicEncryptingKey,
    };
    use aws_lc_rs::signature::{self, KeyPair as _, RsaEncoding};
    use crate::rsa_public::{Hash, PublicKey};
    let private = |der: &[u8]| -> Result<KeyPair> {
        KeyPair::from_pkcs8(der).map_err(|_| invalid("invalid RSA PKCS#8 key"))
    };
    // Открытый ключ SPKI для проверки подписей: те же модули, что у X.509.
    let public = |der: &[u8]| -> Result<PublicKey> {
        crate::x509::rsa_spki(der).ok_or_else(|| invalid("invalid RSA SPKI key"))
    };
    let (action, hash) = op.split_once(':').unwrap_or((op, ""));
    let (digest, pss, pkcs1, oaep): (Hash, &'static dyn RsaEncoding, &'static dyn RsaEncoding, &'static OaepAlgorithm) =
        match hash {
            "sha256" => (Hash::Sha256, &signature::RSA_PSS_SHA256, &signature::RSA_PKCS1_SHA256, &aws_lc_rs::rsa::OAEP_SHA256_MGF1SHA256),
            "sha384" => (Hash::Sha384, &signature::RSA_PSS_SHA384, &signature::RSA_PKCS1_SHA384, &aws_lc_rs::rsa::OAEP_SHA384_MGF1SHA384),
            "sha512" => (Hash::Sha512, &signature::RSA_PSS_SHA512, &signature::RSA_PKCS1_SHA512, &aws_lc_rs::rsa::OAEP_SHA512_MGF1SHA512),
            "" if matches!(action, "generate" | "public" | "bits") => {
                (Hash::Sha256, &signature::RSA_PSS_SHA256, &signature::RSA_PKCS1_SHA256, &aws_lc_rs::rsa::OAEP_SHA256_MGF1SHA256)
            }
            other => return Err(Error::Unsupported(format!("unknown RSA hash {other}"))),
        };
    let hashed = |message: &[u8]| -> Vec<u8> {
        match digest {
            Hash::Sha384 => sha2::Sha384::digest(message).to_vec(),
            Hash::Sha512 => sha2::Sha512::digest(message).to_vec(),
            _ => sha2::Sha256::digest(message).to_vec(),
        }
    };
    let sign = |key: &KeyPair, encoding: &'static dyn RsaEncoding, message: &[u8]| -> Result<Vec<u8>> {
        let mut out = vec![0; key.public_modulus_len()];
        key.sign(encoding, &SystemRandom::new(), message, &mut out)
            .map_err(|_| Error::Failed("RSA signing".into()))?;
        Ok(out)
    };
    match action {
        "generate" => {
            arity(args, 1, op)?;
            let size = match number(args[0], "bits")? {
                2048 => KeySize::Rsa2048,
                3072 => KeySize::Rsa3072,
                4096 => KeySize::Rsa4096,
                _ => return Err(invalid("RSA modulus must be 2048, 3072 or 4096 bits")),
            };
            let key = KeyPair::generate(size).map_err(|_| Error::Failed("RSA key generation".into()))?;
            Ok(key.as_der().map_err(|_| Error::Failed("PKCS#8 encoding".into()))?.as_ref().to_vec())
        }
        "public" => {
            arity(args, 1, op)?;
            let key = private(args[0])?;
            Ok(key.public_key().as_der().map_err(|_| Error::Failed("SPKI encoding".into()))?.as_ref().to_vec())
        }
        "bits" => {
            arity(args, 1, op)?;
            Ok(public(args[0])?.bits().to_string().into_bytes())
        }
        "pss-sign" => {
            arity(args, 2, op)?;
            sign(&private(args[0])?, pss, args[1])
        }
        "pss-verify" => {
            arity(args, 3, op)?;
            let salt = hashed(b"").len();
            Ok(truth(public(args[0])?.pss(digest, digest, salt, &hashed(args[1]), args[2])))
        }
        "pkcs1-sign" => {
            arity(args, 2, op)?;
            sign(&private(args[0])?, pkcs1, args[1])
        }
        "pkcs1-verify" => {
            arity(args, 3, op)?;
            Ok(truth(public(args[0])?.pkcs1(digest, &hashed(args[1]), args[2])))
        }
        "oaep-encrypt" => {
            arity(args, 2, op)?;
            let key = PublicEncryptingKey::from_der(args[0]).map_err(|_| invalid("invalid RSA SPKI key"))?;
            let key = OaepPublicEncryptingKey::new(key).map_err(|_| invalid("invalid RSA SPKI key"))?;
            let mut out = vec![0; key.ciphertext_size()];
            let sealed = key
                .encrypt(oaep, args[1], &mut out, None)
                .map_err(|_| invalid("message too long for RSA-OAEP"))?;
            Ok(sealed.to_vec())
        }
        "oaep-decrypt" => {
            arity(args, 2, op)?;
            let key = PrivateDecryptingKey::from_pkcs8(args[0]).map_err(|_| invalid("invalid RSA PKCS#8 key"))?;
            let key = OaepPrivateDecryptingKey::new(key).map_err(|_| invalid("invalid RSA PKCS#8 key"))?;
            let mut out = vec![0; key.min_output_size()];
            let opened = key
                .decrypt(oaep, args[1], &mut out, None)
                .map_err(|_| Error::Authentication("RSA-OAEP decryption failed".into()))?;
            Ok(opened.to_vec())
        }
        other => Err(Error::Unsupported(format!("unknown RSA operation {other}"))),
    }
}

/// OID алгоритма ключа PKCS#8 и, у EC, OID кривой: `oid` или `oid|curve`.
fn pkcs8_algorithm(der: &[u8]) -> Result<Vec<u8>> {
    let info =
        pkcs8::PrivateKeyInfoRef::try_from(der).map_err(|_| invalid("invalid PKCS#8 key"))?;
    Ok(algorithm_text(&info.algorithm).into_bytes())
}

fn spki_algorithm(der: &[u8]) -> Result<Vec<u8>> {
    let info = spki::SubjectPublicKeyInfoRef::try_from(der)
        .map_err(|_| invalid("invalid SubjectPublicKeyInfo"))?;
    Ok(algorithm_text(&info.algorithm).into_bytes())
}

fn algorithm_text(algorithm: &spki::AlgorithmIdentifierRef<'_>) -> String {
    let mut text = algorithm.oid.to_string();
    if let Some(parameters) = &algorithm.parameters
        && let Ok(curve) = parameters.decode_as::<spki::ObjectIdentifier>() {
            text.push('|');
            text.push_str(&curve.to_string());
        }
    text
}

#[cfg(test)]
mod zeroing_tests {
    use super::*;

    /// #1026: the Argon2 memory blocks, derived from the password, are zeroed
    /// before they are freed, and the output is the crate's own.
    #[test]
    fn argon2_memory_blocks_are_zeroed_after_use() {
        let hasher = argon2id(argon2::Version::V0x13, argon2::Params::new(64, 2, 2, Some(32)).unwrap());
        let mut out = [0u8; 32];
        let mut seen = 0;
        argon2_into_with(&hasher, b"hunter2", b"saltsaltsaltsalt", &mut out, |blocks| {
            seen = blocks.len();
            assert!(blocks.iter().all(|block| block.as_ref().iter().all(|&word| word == 0)), "a block was left unzeroed");
        })
        .unwrap();
        assert_eq!(seen, 64);
        let mut reference = [0u8; 32];
        hasher.hash_password_into(b"hunter2", b"saltsaltsaltsalt", &mut reference).unwrap();
        assert_eq!(out, reference);
    }

    /// #1026: PHC strings made and checked through the zeroed memory agree with
    /// the crate's `PasswordHasher` and `PasswordVerifier`, version 0x10 included.
    #[test]
    fn argon2_phc_matches_the_crate() {
        use argon2::{PasswordHasher, PasswordVerifier};
        let params = argon2::Params::new(64, 1, 1, None).unwrap();
        for version in [argon2::Version::V0x13, argon2::Version::V0x10] {
            let ours = argon2_hash(version, params.clone(), b"hunter2", b"saltsaltsaltsalt").unwrap();
            let theirs = argon2id(version, params.clone()).hash_password_with_salt(b"hunter2", b"saltsaltsaltsalt").unwrap();
            assert_eq!(ours.to_string(), theirs.to_string());
            let text = ours.to_string();
            assert_eq!(argon2_verify(&[text.as_bytes(), b"hunter2"]).unwrap(), [1], "{text}");
            assert_eq!(argon2_verify(&[text.as_bytes(), b"hunter3"]).unwrap(), [0], "{text}");
            assert!(argon2::Argon2::default().verify_password(b"hunter2", &theirs).is_ok());
        }
    }

    /// #1026: `KeypairBytes`, which carries the Ed25519 seed into and out of
    /// PKCS#8, zeroes it when dropped (the `ed25519/zeroize` feature).
    #[test]
    #[allow(unsafe_code)]
    fn ed25519_keypair_bytes_zero_their_seed_on_drop() {
        let mut pair = std::mem::ManuallyDrop::new(ed25519_dalek::pkcs8::KeypairBytes { secret_key: [7; 32], public_key: None });
        // SAFETY: the value is dropped once; its storage stays ours, and a byte array has no invalid state.
        unsafe { std::ptr::drop_in_place(&mut *pair) };
        assert_eq!(pair.secret_key, [0; 32]);
    }
}

/// #1142: ECDSA verification gives the same answers with and without aws-lc. The vectors go through `call`, which
/// is aws-lc's path in the default build and RustCrypto's without it; with aws-lc each one also goes through
/// RustCrypto's path directly, and the two must agree.
#[cfg(test)]
mod ecdsa_verify_tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
    }

    /// One DER INTEGER of an unsigned big-endian value, minimally encoded.
    fn integer(value: &[u8]) -> Vec<u8> {
        let first = value.iter().position(|&byte| byte != 0).unwrap_or(value.len().saturating_sub(1));
        let mut body = value[first..].to_vec();
        if body.first().is_none_or(|&byte| byte >= 0x80) {
            body.insert(0, 0);
        }
        let mut out = vec![0x02, body.len() as u8];
        out.extend(body);
        out
    }

    fn sequence(parts: &[&[u8]]) -> Vec<u8> {
        let body = parts.concat();
        let mut out = vec![0x30, body.len() as u8];
        out.extend(body);
        out
    }

    /// The two INTEGERs of a DER signature, as their raw contents.
    fn components(signature: &[u8]) -> (Vec<u8>, Vec<u8>) {
        assert_eq!(signature[0], 0x30);
        let r_length = signature[3] as usize;
        let r = signature[4..4 + r_length].to_vec();
        let s_at = 4 + r_length;
        let s = signature[s_at + 2..s_at + 2 + signature[s_at + 1] as usize].to_vec();
        (r, s)
    }

    /// `order - value`, both big-endian of the same width.
    fn subtract(order: &[u8], value: &[u8]) -> Vec<u8> {
        let mut value = value.to_vec();
        while value.len() < order.len() {
            value.insert(0, 0);
        }
        let value = &value[value.len() - order.len()..];
        let mut out = vec![0; order.len()];
        let mut borrow = 0i16;
        for at in (0..order.len()).rev() {
            let mut digit = order[at] as i16 - value[at] as i16 - borrow;
            borrow = i16::from(digit < 0);
            if digit < 0 {
                digit += 256;
            }
            out[at] = digit as u8;
        }
        out
    }

    struct Curve {
        name: &'static str,
        order: &'static str,
        width: usize,
    }

    const CURVES: [Curve; 2] = [
        Curve { name: "p256", order: "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551", width: 32 },
        Curve {
            name: "p384",
            order: "ffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf581a0db248b0a77aecec196accc52973",
            width: 48,
        },
    ];

    fn op(curve: &Curve, action: &str) -> String {
        format!("ecdsa-{}-{action}", curve.name)
    }

    fn keypair(curve: &Curve, fill: u8) -> (Vec<u8>, Vec<u8>) {
        let pkcs8 = call(&op(curve, "from-scalar"), &[&vec![fill; curve.width]]).unwrap();
        let spki = call(&op(curve, "public"), &[&pkcs8]).unwrap();
        (pkcs8, spki)
    }

    /// A case: its name, the key, the message, the signature and the expected answer.
    type Case = (String, Vec<u8>, Vec<u8>, Vec<u8>, Result<Vec<u8>>);

    fn cases(curve: &Curve) -> Vec<Case> {
        let order = hex(curve.order);
        let (pkcs8, spki) = keypair(curve, 0x11);
        let (_, other) = keypair(curve, 0x22);
        let message = b"the quick brown fox".to_vec();
        let signature = call(&op(curve, "sign"), &[&pkcs8, &message]).unwrap();
        let (r, s) = components(&signature);
        let accepted = || Ok(vec![1]);
        let refused = || Ok(vec![0]);
        let mut out: Vec<Case> = Vec::new();
        let mut case = |name: &str, key: &[u8], message: &[u8], signature: &[u8], expected: Result<Vec<u8>>| {
            out.push((format!("{} {name}", curve.name), key.to_vec(), message.to_vec(), signature.to_vec(), expected));
        };
        case("valid", &spki, &message, &signature, accepted());
        case("empty message", &spki, b"", &call(&op(curve, "sign"), &[&pkcs8, b""]).unwrap(), accepted());
        // Both paths accept a high S: neither curve normalizes it.
        let high = sequence(&[&integer(&r), &integer(&subtract(&order, &s))]);
        case("high S", &spki, &message, &high, accepted());
        for bit in [0, 7, 77, message.len() * 8 - 1] {
            let mut flipped = message.clone();
            flipped[bit / 8] ^= 1 << (bit % 8);
            case(&format!("message bit {bit}"), &spki, &flipped, &signature, refused());
        }
        for at in [5, 4 + r.len() - 1, signature.len() - 1, signature.len() - 10] {
            let mut flipped = signature.clone();
            flipped[at] ^= 0x01;
            case(&format!("signature byte {at}"), &spki, &message, &flipped, refused());
        }
        case("wrong key", &other, &message, &signature, refused());
        case("signature for another message", &spki, b"another", &signature, refused());
        // Malformed encodings are refusals, not errors.
        case("empty signature", &spki, &message, b"", refused());
        case("truncated", &spki, &message, &signature[..signature.len() - 1], refused());
        case("trailing byte", &spki, &message, &[&signature[..], &[0]].concat(), refused());
        let mut raw = vec![0; 2 * curve.width];
        raw[curve.width - r.len().min(curve.width)..curve.width].copy_from_slice(&r[r.len().saturating_sub(curve.width)..]);
        raw[2 * curve.width - s.len().min(curve.width)..].copy_from_slice(&s[s.len().saturating_sub(curve.width)..]);
        case("raw r||s", &spki, &message, &raw, refused());
        let padded_r = [&[0x02, r.len() as u8 + 1, 0][..], &r].concat();
        case("non-minimal r", &spki, &message, &sequence(&[&padded_r, &integer(&s)]), refused());
        let stripped = r.iter().copied().skip_while(|&byte| byte == 0).collect::<Vec<_>>();
        if stripped[0] >= 0x80 {
            let negative = [&[0x02, stripped.len() as u8][..], &stripped].concat();
            case("negative r", &spki, &message, &sequence(&[&negative, &integer(&s)]), refused());
        }
        let long = [&[0x30, 0x81, (signature.len() - 2) as u8][..], &signature[2..]].concat();
        case("long-form length", &spki, &message, &long, refused());
        let mut tagged = signature.clone();
        tagged[0] = 0x31;
        case("SET instead of SEQUENCE", &spki, &message, &tagged, refused());
        case("r zero", &spki, &message, &sequence(&[&integer(&[0]), &integer(&s)]), refused());
        case("s zero", &spki, &message, &sequence(&[&integer(&r), &integer(&[0])]), refused());
        case("r is the order", &spki, &message, &sequence(&[&integer(&order), &integer(&s)]), refused());
        case("s is the order", &spki, &message, &sequence(&[&integer(&r), &integer(&order)]), refused());
        let mut wide = order.clone();
        wide.insert(0, 1);
        case("s wider than the order", &spki, &message, &sequence(&[&integer(&r), &integer(&wide)]), refused());
        // The key is checked before the signature, with the same failure in both paths.
        let bad_key = || Err(invalid("invalid ECDSA SPKI key"));
        case("PKCS#8 key", &pkcs8, &message, &signature, bad_key());
        case("truncated key", &spki[..spki.len() - 1], &message, &signature, bad_key());
        let mut off_curve = spki.clone();
        let last = off_curve.len() - 1;
        off_curve[last] ^= 0x01;
        case("point off the curve", &off_curve, &message, &signature, bad_key());
        let foreign = keypair(&CURVES[usize::from(curve.name == "p256")], 0x11).1;
        case("key of the other curve", &foreign, &message, &signature, bad_key());
        out
    }

    #[test]
    fn ecdsa_verify_answers_the_vectors() {
        for curve in &CURVES {
            for (name, key, message, signature, expected) in cases(curve) {
                let answer = call(&op(curve, "verify"), &[&key, &message, &signature]);
                assert_eq!(answer, expected, "{name}");
            }
            let (_, spki) = keypair(curve, 0x11);
            let answer = call(&op(curve, "verify"), &[&spki, b"message"]);
            assert_eq!(answer, Err(invalid("ecdsa verify takes 3 arguments")), "arity");
        }
    }

    /// With aws-lc, every vector gets the same answer from RustCrypto's path.
    #[cfg(feature = "aws-lc")]
    #[test]
    fn ecdsa_verify_paths_agree() {
        for curve in &CURVES {
            for (name, key, message, signature, expected) in cases(curve) {
                let args: &[&[u8]] = &[&key, &message, &signature];
                let rustcrypto = match curve.name {
                    "p256" => ecdsa_verify_rustcrypto!(p256, sha2::Sha256, args),
                    _ => ecdsa_verify_rustcrypto!(p384, sha2::Sha384, args),
                };
                let aws_lc = call(&op(curve, "verify"), args);
                assert_eq!(rustcrypto, aws_lc, "{name}");
                assert_eq!(rustcrypto, expected, "{name}");
            }
        }
    }

    /// RFC 6979 A.2.5: P-256 with SHA-256, message "sample", a key and signature made elsewhere.
    #[test]
    fn ecdsa_verify_accepts_the_rfc_6979_vector() {
        use p256::pkcs8::EncodePublicKey;
        let point = hex(concat!(
            "04",
            "60fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb6",
            "7903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299"
        ));
        let spki = p256::PublicKey::from_sec1_bytes(&point).unwrap().to_public_key_der().unwrap();
        let signature = sequence(&[
            &integer(&hex("efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716")),
            &integer(&hex("f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8")),
        ]);
        let key = spki.as_bytes();
        assert_eq!(call("ecdsa-p256-verify", &[key, b"sample", &signature]).unwrap(), [1]);
        assert_eq!(call("ecdsa-p256-verify", &[key, b"samplf", &signature]).unwrap(), [0]);
    }
}
