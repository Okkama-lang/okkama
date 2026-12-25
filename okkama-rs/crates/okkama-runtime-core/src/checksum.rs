//! The checksums of `runtime/checksum`, which gzip and ZIP use too: plain functions over bytes (#193, #1691).

const fn crc16_tables() -> [[u16; 256]; 16] {
    let mut tables = [[0u16; 256]; 16];
    let mut n = 0;
    while n < 256 {
        let mut c = (n as u16) << 8;
        let mut k = 0;
        while k < 8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
            k += 1;
        }
        tables[0][n] = c;
        n += 1;
    }
    let mut zeros = 1;
    while zeros < 16 {
        let mut n = 0;
        while n < 256 {
            let c = tables[zeros - 1][n];
            tables[zeros][n] = (c << 8) ^ tables[0][(c >> 8) as usize];
            n += 1;
        }
        zeros += 1;
    }
    tables
}

/// What a byte followed by `k` zero bytes makes of the CRC-16/CCITT register, for `k` below 16.
static CRC16: [[u16; 256]; 16] = crc16_tables();

/// CRC-32 (ISO-HDLC) `crc` continued by bytes: crc32(crc32(0, a), b) == crc32(0, a ++ b).
pub fn crc32(crc: u32, bytes: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new_with_initial(crc);
    hasher.update(bytes);
    hasher.finalize()
}

/// CRC-16/CCITT register `crc` (polynomial 0x1021, MSB first, no reflection, no final xor) continued by bytes (#193),
/// sixteen at a time: a CRC is linear, so the bytes of a block are looked up apart and added.
pub fn crc16(crc: u16, bytes: &[u8]) -> u16 {
    let mut c = crc;
    let (blocks, rest) = bytes.as_chunks::<16>();
    for block in blocks {
        let [high, low] = c.to_be_bytes();
        c = CRC16[15][usize::from(block[0] ^ high)] ^ CRC16[14][usize::from(block[1] ^ low)];
        for (at, &byte) in block.iter().enumerate().skip(2) {
            c ^= CRC16[15 - at][usize::from(byte)];
        }
    }
    for &byte in rest {
        c = CRC16[0][usize::from((c >> 8) as u8 ^ byte)] ^ (c << 8);
    }
    c
}

/// Adler-32 (RFC 1950) packed sums `seed` continued by bytes; both halves of the seed are first reduced modulo 65521,
/// as zlib does (#193). A block of 64 adds to the high sum its bytes with the weights 64 to 1, which the compiler
/// turns into vector products.
pub fn adler32(seed: u32, bytes: &[u8]) -> u32 {
    const MODULUS: u32 = 65521;
    // The most whole blocks whose sums cannot overflow a u32 before reduction (zlib's bound is 5552 bytes).
    const RUN: usize = 86 * 64;
    const WEIGHTS: [u8; 64] = {
        let mut weights = [0; 64];
        let mut at = 0;
        while at < 64 {
            weights[at] = 64 - at as u8;
            at += 1;
        }
        weights
    };
    let mut low = (seed & 0xFFFF) % MODULUS;
    let mut high = (seed >> 16) % MODULUS;
    for run in bytes.chunks(RUN) {
        let (blocks, rest) = run.as_chunks::<64>();
        for block in blocks {
            high += 64 * low;
            high += block.iter().zip(&WEIGHTS).map(|(&byte, &weight)| u32::from(byte) * u32::from(weight)).sum::<u32>();
            low += block.iter().map(|&byte| u32::from(byte)).sum::<u32>();
        }
        for &byte in rest {
            low += u32::from(byte);
            high += low;
        }
        low %= MODULUS;
        high %= MODULUS;
    }
    (high << 16) | low
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1674: the wide implementations give what the definition does, bit by bit, whatever the length, the
    /// alignment, the seed and the cut.
    #[test]
    fn checksums_are_their_definitions_at_every_length_and_offset() {
        let bitwise32 = |seed: u32, bytes: &[u8]| {
            !bytes.iter().fold(!seed, |crc, &byte| {
                (0..8).fold(crc ^ u32::from(byte), |c, _| if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })
            })
        };
        let bitwise16 = |seed: u16, bytes: &[u8]| {
            bytes.iter().fold(seed, |crc, &byte| {
                (0..8).fold(crc ^ (u16::from(byte) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 })
            })
        };
        let summed = |seed: u32, bytes: &[u8]| {
            let start = ((seed & 0xFFFF) % 65521, (seed >> 16) % 65521);
            let (low, high) = bytes.iter().fold(start, |(low, high), &byte| {
                let low = (low + u32::from(byte)) % 65521;
                (low, (high + low) % 65521)
            });
            (high << 16) | low
        };
        let data: Vec<u8> = (0..1200u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        for length in (0..300).chain([511, 512, 513, 1023, 1024, 1025, 1190]) {
            for offset in [0, 1, 7] {
                let bytes = &data[offset..offset + length];
                for seed in [0, 1, 0x1234_5678, u32::MAX] {
                    let whole = crc32(seed, bytes);
                    assert_eq!(whole, bitwise32(seed, bytes), "{length} at {offset}, seed {seed}");
                    let (head, tail) = bytes.split_at(length / 3);
                    assert_eq!(crc32(crc32(seed, head), tail), whole, "{length} at {offset} in two");
                    assert_eq!(adler32(seed, bytes), summed(seed, bytes), "{length} at {offset}, seed {seed}");
                    let seed = seed as u16;
                    assert_eq!(crc16(seed, bytes), bitwise16(seed, bytes), "{length} at {offset}, seed {seed}");
                }
            }
        }
    }

    /// The largest sums a run can reach do not overflow (debug builds check), whatever the seed.
    #[test]
    fn adler32_of_the_largest_bytes_does_not_overflow() {
        let bytes = vec![255u8; 40_000];
        for length in [5503, 5504, 5505, 5552, 11_008, 40_000] {
            for seed in [1, 0xFFF0_FFF0, u32::MAX] {
                let whole = adler32(seed, &bytes[..length]);
                let halves = adler32(adler32(seed, &bytes[..length / 2]), &bytes[length / 2..length]);
                assert_eq!(whole, halves, "{length}, seed {seed}");
            }
        }
    }
}
