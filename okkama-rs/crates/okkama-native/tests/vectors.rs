//! Известные ответы (NIST, RFC) и отказы операций хостовой криптографии.

use okkama_native::{Error, Hasher, call};

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn digest(algorithm: &str, data: &[u8], length: usize) -> Vec<u8> {
    let mut hasher = Hasher::new(algorithm, &[], length).unwrap();
    hasher.update(data);
    hasher.finish(length).unwrap()
}

#[test]
fn digests_match_reference_vectors() {
    let cases = [
        (
            "sha256",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            0,
        ),
        (
            "sha224",
            "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7",
            0,
        ),
        (
            "sha512-256",
            "53048e2681941ef99b2e29b76b4c7dabe4c2d0c634fc6d46e0e2f13107e7af23",
            0,
        ),
        (
            "sha3-256",
            "3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532",
            0,
        ),
        (
            "blake2s",
            "508c5e8c327c14e2e1a72ba34eeb452f37458b209ed63a294d999b4c86675982",
            32,
        ),
        (
            "blake2b",
            "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923",
            64,
        ),
    ];
    for (algorithm, expected, length) in cases {
        assert_eq!(
            digest(algorithm, b"abc", length),
            hex(expected),
            "{algorithm}"
        );
    }
    assert_eq!(
        digest("shake128", b"", 32),
        hex("7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26")
    );
}

#[test]
fn digest_states_branch_without_changing_the_origin() {
    let mut origin = Hasher::new("sha256", &[], 0).unwrap();
    origin.update(b"ab");
    let mut branch = origin.clone();
    branch.update(b"c");
    assert_eq!(branch.finish(0).unwrap(), digest("sha256", b"abc", 0));
    assert_eq!(origin.finish(0).unwrap(), digest("sha256", b"ab", 0));
}

#[test]
fn macs_and_key_derivation_match_rfc_vectors() {
    let mut hmac = Hasher::new("hmac-sha256", &[0x0b; 20], 0).unwrap();
    hmac.update(b"Hi There");
    assert_eq!(
        hmac.finish(0).unwrap(),
        hex("b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7")
    );
    let okm = call(
        "hkdf-sha256",
        &[
            &[0x0b; 22],
            &hex("000102030405060708090a0b0c"),
            &hex("f0f1f2f3f4f5f6f7f8f9"),
            b"42",
        ],
    )
    .unwrap();
    assert_eq!(
        okm,
        hex("3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865")
    );
    let derived = call("pbkdf2-sha256", &[b"password", b"salt", b"1", b"32"]).unwrap();
    assert_eq!(
        derived,
        hex("120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b")
    );
    assert!(matches!(
        call("pbkdf2-sha256", &[b"p", b"s", b"0", b"32"]),
        Err(Error::Invalid(_))
    ));
}

/// RFC 7914 §11: two output blocks, and 80 000 chained rounds.
/// Every hash that HMAC takes derives keys (#1711). The SHA-224 and SHA3-256 values are those of Python's `hashlib` and
/// of RFC 5869 written out over its `hmac`.
#[test]
fn every_hash_derives_keys() {
    let hex = |bytes: Vec<u8>| bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    for (hash, hkdf, pbkdf2) in [
        ("sha224", "907c85ca7147a0c8791edd4e386039ef23c71a3f34ec4419af8ecde25e4ab3bc821eb07c9cd7a2e7", "947cf079cfc7f2016dcd7ec418840443edaabb90c496f98cabeec4bfb1a5a4aaff68cca92cf05a6d"),
        ("sha3-256", "0a35ce133619c6dda6c47247ba3a65352b8fa7313a3ccddfc707ea425085517cbcaa618df8674ec8", "6677065466c97fdef1c15ae8d95020ca948334f53eceeafc6115ddf405f6d6a4f75ba13a75082d8d"),
    ] {
        assert_eq!(hex(call(&format!("hkdf-{hash}"), &[b"ikm", b"salt", b"info", b"40"]).unwrap()), hkdf);
        assert_eq!(hex(call(&format!("pbkdf2-{hash}"), &[b"password", b"salt", b"3", b"40"]).unwrap()), pbkdf2);
    }
    for hash in ["sha384", "sha512", "sha3-512"] {
        assert_eq!(call(&format!("hkdf-{hash}"), &[b"ikm", b"", b"", b"100"]).unwrap().len(), 100);
        assert_eq!(call(&format!("pbkdf2-{hash}"), &[b"p", b"s", b"2", b"100"]).unwrap().len(), 100);
    }
}

#[test]
fn pbkdf2_chains_rounds_and_blocks() {
    assert_eq!(
        call("pbkdf2-sha256", &[b"passwd", b"salt", b"1", b"64"]).unwrap(),
        hex("55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783")
    );
    assert_eq!(
        call("pbkdf2-sha256", &[b"Password", b"NaCl", b"80000", b"64"]).unwrap(),
        hex("4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56a1d425a1225833549adb841b51c9b3176a272bdebba1d078478f62b397f33c8d")
    );
}

/// A raised interrupt flag stops a long PBKDF2 between rounds (#238).
#[test]
fn pbkdf2_stops_for_the_interrupt_flag() {
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let started = std::time::Instant::now();
    let derived = okkama_native::interruptible(Some(flag), || call("pbkdf2-sha512", &[b"p", b"s", b"4294967295", b"64"]));
    assert!(matches!(derived, Err(Error::Failed(_))), "{derived:?}");
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    // Outside `interruptible` nothing is watched.
    assert!(call("pbkdf2-sha256", &[b"p", b"s", b"4096", b"32"]).is_ok());
}

#[test]
fn argon2id_hashes_verify_and_reject_wrong_passwords() {
    let phc = call(
        "argon2-phc",
        &[b"hunter2", b"saltsaltsaltsalt", b"19456", b"2", b"1"],
    )
    .unwrap();
    let text = String::from_utf8(phc.clone()).unwrap();
    assert!(
        text.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "{text}"
    );
    assert_eq!(call("argon2-verify", &[&phc, b"hunter2"]).unwrap(), [1]);
    assert_eq!(call("argon2-verify", &[&phc, b"hunter3"]).unwrap(), [0]);
    let raw = call(
        "argon2",
        &[b"hunter2", b"saltsaltsaltsalt", b"19456", b"2", b"1", b"32"],
    )
    .unwrap();
    assert_eq!(raw.len(), 32);
}

#[test]
fn aead_matches_gcm_vectors_and_rejects_tampering() {
    let sealed = call(
        "aead-seal:aes-128-gcm",
        &[&[0; 16], &[0; 12], b"", &[0; 16]],
    )
    .unwrap();
    assert_eq!(
        sealed,
        hex("0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf")
    );
    for algorithm in ["aes-256-gcm", "chacha20-poly1305", "xchacha20-poly1305"] {
        let nonce = vec![7; if algorithm.starts_with('x') { 24 } else { 12 }];
        let key = [9; 32];
        let sealed = call(
            &format!("aead-seal:{algorithm}"),
            &[&key, &nonce, b"header", b"secret"],
        )
        .unwrap();
        assert_eq!(
            call(
                &format!("aead-open:{algorithm}"),
                &[&key, &nonce, b"header", &sealed]
            )
            .unwrap(),
            b"secret"
        );
        // With the nonce in front: the same message after it, and nothing shorter opens.
        let front = call(
            &format!("aead-seal-front:{algorithm}"),
            &[&key, &nonce, b"header", b"secret"],
        )
        .unwrap();
        assert_eq!(front, [&nonce[..], &sealed[..]].concat());
        let open = |sealed: &[u8]| {
            call(
                &format!("aead-open-front:{algorithm}"),
                &[&key, b"", b"header", sealed],
            )
        };
        assert_eq!(open(&front).unwrap(), b"secret");
        for short in [0, 5, nonce.len(), front.len() - 1] {
            assert!(matches!(open(&front[..short]), Err(Error::Authentication(_))));
        }
        let mut tampered = sealed.clone();
        tampered[0] ^= 1;
        assert!(matches!(
            call(
                &format!("aead-open:{algorithm}"),
                &[&key, &nonce, b"header", &tampered]
            ),
            Err(Error::Authentication(_))
        ));
        assert!(matches!(
            call(
                &format!("aead-open:{algorithm}"),
                &[&key, &nonce, b"other", &sealed]
            ),
            Err(Error::Authentication(_))
        ));
        assert!(matches!(
            call(
                &format!("aead-seal:{algorithm}"),
                &[&key[..31], &nonce, b"", b""]
            ),
            Err(Error::Invalid(_))
        ));
    }
}

#[test]
fn ed25519_and_x25519_match_rfc_vectors() {
    let seed = hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
    let public = call("ed25519-public", &[&seed]).unwrap();
    assert_eq!(
        public,
        hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
    );
    let signature = call("ed25519-sign", &[&seed, b""]).unwrap();
    assert_eq!(
        signature,
        hex(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        )
    );
    assert_eq!(
        call("ed25519-verify", &[&public, b"", &signature]).unwrap(),
        [1]
    );
    assert_eq!(
        call("ed25519-verify", &[&public, b"x", &signature]).unwrap(),
        [0]
    );
    let pkcs8 = call("ed25519-pkcs8", &[&seed]).unwrap();
    assert_eq!(call("ed25519-from-pkcs8", &[&pkcs8]).unwrap(), seed);
    assert_eq!(call("pkcs8-algorithm", &[&pkcs8]).unwrap(), b"1.3.101.112");

    let alice = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
    assert_eq!(
        call("x25519-public", &[&alice]).unwrap(),
        hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
    );
    let bob = hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
    assert_eq!(
        call("x25519-shared", &[&alice, &bob]).unwrap(),
        hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742")
    );
    assert!(matches!(
        call("x25519-shared", &[&alice, &[0; 32]]),
        Err(Error::Authentication(_))
    ));
}

#[test]
fn ecdsa_signs_and_verifies_on_both_curves() {
    for (curve, width, oid) in [
        ("p256", 32, "1.2.840.10045.3.1.7"),
        ("p384", 48, "1.3.132.0.34"),
    ] {
        let scalar = vec![0x42; width];
        let private = call(&format!("ecdsa-{curve}-from-scalar"), &[&scalar]).unwrap();
        let public = call(&format!("ecdsa-{curve}-public"), &[&private]).unwrap();
        assert_eq!(
            String::from_utf8(call("spki-algorithm", &[&public]).unwrap()).unwrap(),
            format!("1.2.840.10045.2.1|{oid}")
        );
        let signature = call(&format!("ecdsa-{curve}-sign"), &[&private, b"message"]).unwrap();
        // RFC 6979: подпись детерминирована.
        assert_eq!(
            call(&format!("ecdsa-{curve}-sign"), &[&private, b"message"]).unwrap(),
            signature
        );
        assert_eq!(
            call(
                &format!("ecdsa-{curve}-verify"),
                &[&public, b"message", &signature]
            )
            .unwrap(),
            [1]
        );
        assert_eq!(
            call(
                &format!("ecdsa-{curve}-verify"),
                &[&public, b"massage", &signature]
            )
            .unwrap(),
            [0]
        );
        assert_eq!(
            call(
                &format!("ecdsa-{curve}-verify"),
                &[&public, b"message", b"junk"]
            )
            .unwrap(),
            [0]
        );
        assert!(call(&format!("ecdsa-{curve}-from-scalar"), &[&vec![0; width]]).is_err());
    }
}

/// DER `SEQUENCE { INTEGER r, INTEGER s }` of big-endian magnitudes.
fn ecdsa_der(r: &[u8], s: &[u8]) -> Vec<u8> {
    let integer = |value: &[u8]| {
        let mut digits: Vec<u8> = value.iter().copied().skip_while(|byte| *byte == 0).collect();
        if digits.first().is_some_and(|byte| byte & 0x80 != 0) {
            digits.insert(0, 0);
        }
        let mut out = vec![0x02, digits.len() as u8];
        out.extend(digits);
        out
    };
    let body = [integer(r), integer(s)].concat();
    let mut out = vec![0x30];
    if body.len() >= 0x80 {
        out.push(0x81);
    }
    out.push(body.len() as u8);
    out.extend(body);
    out
}

/// `order - value` for equal-length big-endian numbers below the order.
fn negated(order: &[u8], value: &[u8]) -> Vec<u8> {
    let mut out = vec![0; order.len()];
    let mut borrow = 0i16;
    for index in (0..order.len()).rev() {
        let mut digit = i16::from(order[index]) - i16::from(value[index]) - borrow;
        borrow = i16::from(digit < 0);
        if digit < 0 {
            digit += 256;
        }
        out[index] = digit as u8;
    }
    out
}

/// #943: signing follows RFC 6979 exactly (its A.2.5 and A.2.6 vectors for
/// "sample"), and verification takes those signatures, their high-S twins
/// (neither curve normalizes S) and refuses tampering.
#[test]
fn ecdsa_matches_the_rfc_6979_vectors() {
    let vectors = [
        (
            "p256",
            "C9AFA9D845BA75166B5C215767B1D6934E50C3DB36E89B127B8A622B120F6721",
            "EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716",
            "F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8",
            "FFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551",
        ),
        (
            "p384",
            "6B9D3DAD2E1B8C1C05B19875B6659F4DE23C3B667BF297BA9AA47740787137D896D5724E4C70A825F872C9EA60D2EDF5",
            "94EDBB92A5ECB8AAD4736E56C691916B3F88140666CE9FA73D64C4EA95AD133C81A648152E44ACF96E36DD1E80FABE46",
            "99EF4AEB15F178CEA1FE40DB2603138F130E740A19624526203B6351D0A3A94FA329C145786E679E7B82C71A38628AC8",
            "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFC7634D81F4372DDF581A0DB248B0A77AECEC196ACCC52973",
        ),
    ];
    for (curve, scalar, r, s, order) in vectors {
        let private = call(&format!("ecdsa-{curve}-from-scalar"), &[&hex(scalar)]).unwrap();
        let public = call(&format!("ecdsa-{curve}-public"), &[&private]).unwrap();
        let expected = ecdsa_der(&hex(r), &hex(s));
        assert_eq!(call(&format!("ecdsa-{curve}-sign"), &[&private, b"sample"]).unwrap(), expected, "{curve}");
        let verify = |message: &[u8], signature: &[u8]| {
            call(&format!("ecdsa-{curve}-verify"), &[&public, message, signature]).unwrap()
        };
        assert_eq!(verify(b"sample", &expected), [1], "{curve}");
        let high = ecdsa_der(&hex(r), &negated(&hex(order), &hex(s)));
        assert_eq!(verify(b"sample", &high), [1], "{curve}: high S");
        assert_eq!(verify(b"test", &expected), [0], "{curve}");
        let mut flipped = expected.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        assert_eq!(verify(b"sample", &flipped), [0], "{curve}");
        let zero = ecdsa_der(&hex(r), &[0]);
        assert_eq!(verify(b"sample", &zero), [0], "{curve}: s = 0");
    }
}

/// #943: X.509 verifies ECDSA signatures of the usual curve and hash pairs
/// (on aws-lc) and of the others (on RustCrypto) alike.
#[test]
fn x509_verifies_ecdsa_signatures_on_both_paths() {
    let sha256 = hex("300a06082a8648ce3d040302");
    let sha384 = hex("300a06082a8648ce3d040303");
    let sha512 = hex("300a06082a8648ce3d040304");
    for (curve, width, own, other) in [("p256", 32, &sha256, &sha384), ("p384", 48, &sha384, &sha256)] {
        let private = call(&format!("ecdsa-{curve}-from-scalar"), &[&vec![0x37; width]]).unwrap();
        let public = call(&format!("ecdsa-{curve}-public"), &[&private]).unwrap();
        let signature = call(&format!("ecdsa-{curve}-sign"), &[&private, b"tbs"]).unwrap();
        let verified = |algorithm: &[u8], message: &[u8], signature: &[u8]| {
            call("x509-verify", &[&public, algorithm, message, signature]).unwrap() == [1]
        };
        assert!(verified(own, b"tbs", &signature), "{curve}");
        assert!(!verified(own, b"tbS", &signature), "{curve}");
        assert!(!verified(own, b"tbs", b"junk"), "{curve}");
        // The other usual hash and SHA-512 (RustCrypto) refuse it: wrong digest.
        assert!(!verified(other, b"tbs", &signature), "{curve}");
        assert!(!verified(&sha512, b"tbs", &signature), "{curve}");
    }
}

#[test]
fn rsa_signatures_and_oaep_round_trip() {
    let private = call("rsa-generate", &[b"2048"]).unwrap();
    let public = call("rsa-public", &[&private]).unwrap();
    assert_eq!(call("rsa-bits", &[&public]).unwrap(), b"2048");
    for scheme in ["pss", "pkcs1"] {
        let signature = if scheme == "pss" {
            call("rsa-pss-sign:sha256", &[&private, b"message"]).unwrap()
        } else {
            call("rsa-pkcs1-sign:sha256", &[&private, b"message"]).unwrap()
        };
        assert_eq!(signature.len(), 256);
        let verify = format!("rsa-{scheme}-verify:sha256");
        assert_eq!(
            call(&verify, &[&public, b"message", &signature]).unwrap(),
            [1]
        );
        assert_eq!(
            call(&verify, &[&public, b"messagE", &signature]).unwrap(),
            [0]
        );
    }
    let cipher = call("rsa-oaep-encrypt:sha256", &[&public, b"secret"]).unwrap();
    assert_eq!(
        call("rsa-oaep-decrypt:sha256", &[&private, &cipher]).unwrap(),
        b"secret"
    );
    let mut broken = cipher.clone();
    broken[10] ^= 1;
    assert!(matches!(
        call("rsa-oaep-decrypt:sha256", &[&private, &broken]),
        Err(Error::Authentication(_))
    ));
    assert!(matches!(
        call("rsa-generate", &[b"1024"]),
        Err(Error::Invalid(_))
    ));
    for hash in ["sha384", "sha512"] {
        let pss = call(&format!("rsa-pss-sign:{hash}"), &[&private, b"m"]).unwrap();
        let pkcs1 = call(&format!("rsa-pkcs1-sign:{hash}"), &[&private, b"m"]).unwrap();
        for (scheme, signature) in [("pss", pss), ("pkcs1", pkcs1)] {
            let verify = format!("rsa-{scheme}-verify:{hash}");
            assert_eq!(call(&verify, &[&public, b"m", &signature]).unwrap(), [1], "{scheme} {hash}");
            assert_eq!(call(&verify, &[&public, b"n", &signature]).unwrap(), [0], "{scheme} {hash}");
        }
    }
}

// Vectors from OpenSSL 4.0 (`tests/rsa`): a 2048-bit key (SPKI, PKCS#8) and a
// 1024-bit public key; signatures over "hello"; an OAEP-SHA384 ciphertext.
#[test]
fn rsa_interoperates_with_openssl_including_x509_legacy_forms() {
    let spki = include_bytes!("rsa/k2.spki.bin").as_slice();
    let small = include_bytes!("rsa/k1.spki.bin").as_slice();
    let pkcs8 = include_bytes!("rsa/k2.p8.bin").as_slice();
    assert_eq!(call("rsa-bits", &[small]).unwrap(), b"1024");
    assert_eq!(call("rsa-public", &[pkcs8]).unwrap(), spki);
    let pss = include_bytes!("rsa/s_pss_384.bin").as_slice();
    assert_eq!(call("rsa-pss-verify:sha384", &[spki, b"hello", pss]).unwrap(), [1]);
    let pkcs1 = include_bytes!("rsa/s_p1_512.bin").as_slice();
    assert_eq!(call("rsa-pkcs1-verify:sha512", &[spki, b"hello", pkcs1]).unwrap(), [1]);
    assert_eq!(call("rsa-pkcs1-sign:sha512", &[pkcs8, b"hello"]).unwrap(), pkcs1);
    let sealed = include_bytes!("rsa/c_oaep_384.bin").as_slice();
    assert_eq!(call("rsa-oaep-decrypt:sha384", &[pkcs8, sealed]).unwrap(), b"hello");
    // X.509 keeps what the JDK accepts: SHA-224, PSS with any salt and the
    // default (SHA-1) parameters, keys below 2048 bits.
    let x509 = |key: &[u8], algorithm: &str, signature: &[u8]| {
        call("x509-verify", &[key, &hex(algorithm), b"hello", signature]).unwrap() == [1]
    };
    let sha224 = include_bytes!("rsa/s_p1_224.bin").as_slice();
    assert!(x509(spki, "300d06092a864886f70d01010e0500", sha224));
    assert!(!x509(spki, "300d06092a864886f70d01010b0500", sha224));
    assert!(x509(small, "300d06092a864886f70d01010b0500", include_bytes!("rsa/s_p1_256_k1.bin")));
    assert!(x509(spki, "300d06092a864886f70d01010a3000", include_bytes!("rsa/s_pss_sha1.bin")));
    let salt0 = include_bytes!("rsa/s_pss_256_0.bin").as_slice();
    let pss_sha256_salt0 = "304106092a864886f70d01010a3034a00f300d06096086480165030402010500a11c301a06092a864886f70d010108300d06096086480165030402010500a203020100";
    assert!(x509(spki, pss_sha256_salt0, salt0));
    assert!(!x509(spki, "300d06092a864886f70d01010a3000", salt0));
    let pss_sha384_salt48 = "304106092a864886f70d01010a3034a00f300d06096086480165030402020500a11c301a06092a864886f70d010108300d06096086480165030402020500a203020130";
    assert!(x509(spki, pss_sha384_salt48, pss));
    assert_eq!(call("x509-key", &[small]).unwrap(), b"rsa 1024");
}

#[test]
fn constant_time_equality_and_entropy() {
    assert_eq!(call("ct-equal", &[b"abc", b"abc"]).unwrap(), [1]);
    assert_eq!(call("ct-equal", &[b"abc", b"abd"]).unwrap(), [0]);
    assert_eq!(call("ct-equal", &[b"abc", b"ab"]).unwrap(), [0]);
    let first = call("random", &[b"32"]).unwrap();
    assert_eq!(first.len(), 32);
    assert_ne!(first, call("random", &[b"32"]).unwrap());
}

/// #1015: HKDF refuses a length past 255 hash lengths before allocating, and
/// argon2-verify refuses a stored cost beyond the policy limits instead of
/// running it.
#[test]
fn kdf_lengths_and_stored_argon2_costs_are_bounded() {
    let hkdf = |length: &[u8]| call("hkdf-sha256", &[b"ikm", b"salt", b"info", length]);
    assert_eq!(hkdf(b"8160").unwrap().len(), 8160);
    assert!(hkdf(b"8161").is_err());
    assert!(hkdf(b"9223372036854775807").is_err());
    assert!(hkdf(b"0").is_err());

    let phc = call("argon2-phc", &[b"hunter2", b"saltsaltsaltsalt", b"1024", b"1", b"1"]).unwrap();
    let text = String::from_utf8(phc).unwrap();
    assert_eq!(call("argon2-verify", &[text.as_bytes(), b"hunter2"]).unwrap(), [1]);
    for (from, to) in [("m=1024", "m=4194305"), ("t=1", "t=1001"), ("p=1", "p=256")] {
        let crafted = text.replacen(from, to, 1);
        assert_ne!(crafted, text);
        assert!(call("argon2-verify", &[crafted.as_bytes(), b"hunter2"]).is_err(), "{crafted}");
    }
}

/// #1015: the one-shot `digest` operation gives BLAKE2 and SHAKE their full
/// length instead of always failing, and a family's arity message names the
/// family and agrees in number.
#[test]
fn digest_takes_variable_length_hashes_and_arity_names_the_family() {
    assert_eq!(call("digest", &[b"blake2b", b"abc"]).unwrap(), digest("blake2b", b"abc", 64));
    assert_eq!(call("digest", &[b"blake2s", b"abc"]).unwrap(), digest("blake2s", b"abc", 32));
    assert_eq!(call("digest", &[b"shake128", b"abc"]).unwrap().len(), 32);
    assert_eq!(call("digest", &[b"shake256", b"abc"]).unwrap().len(), 64);
    assert_eq!(call("digest", &[b"sha256", b"abc"]).unwrap(), digest("sha256", b"abc", 0));
    let message = call("ed25519-public", &[]).unwrap_err().to_string();
    assert!(message.contains("ed25519-public takes 1 argument") && !message.contains("arguments"), "{message}");
}
