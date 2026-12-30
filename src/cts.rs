//! Conformance test vectors (wire version 2, big-endian) and a tiny hex
//! helper, compiled into the crate so host/MPU adapters can validate the wire
//! format without the filesystem. The same data lives in
//! `tests/vectors/{valid,invalid}.txt` (checked by `tests/cts.rs`).

/// One valid golden frame.
pub struct Vector {
    pub name: &'static str,
    pub hex: &'static str,
}

/// One invalid golden frame with the expected error category.
pub struct InvalidVector {
    pub name: &'static str,
    pub hex: &'static str,
    pub error: &'static str,
}

/// Valid frames: all decode successfully under wire version 2.
pub const VALID: &[Vector] = &[
    Vector {
        name: "or_bits",
        hex: "b102010100070400000000051f48",
    },
    Vector {
        name: "or_wide",
        hex: "b102010112340400a5a55a5a6664",
    },
    Vector {
        name: "max_value",
        hex: "b1020202000004000000002a4f0a",
    },
    Vector {
        name: "min_value",
        hex: "b102050301020400fffffff072eb",
    },
    Vector {
        name: "lww_pair",
        hex: "b1020404000206000003deadbeef6431",
    },
    Vector {
        name: "gcounter_8",
        hex: "b10203050000200000000000000000010000000200000003000000040000000500000006ffffffff01c5",
    },
    Vector {
        name: "pncounter_4",
        hex: "b10206060000200000000001000000020000000000000000000000000000000000000003000000047701",
    },
    Vector {
        name: "quota_4",
        hex: "b1020707000020000000000a00000000000000050000000000000002000000010000000000000000679b",
    },
    Vector {
        name: "hlc_word",
        hex: "b102080800000400001e240753dc",
    },
    Vector {
        name: "gset_2",
        hex: "b102090900001000000000000000000180000000000000003d16",
    },
    Vector {
        name: "orset_2",
        hex: "b1020a0a000020000000000000000005000000000000000000000000000000040000000000000000b8b3",
    },
    Vector {
        name: "mvreg_2",
        hex: "b1020b0b00000d0000000009020000000a0000001e6bc3",
    },
    Vector {
        name: "flag_on",
        hex: "b1020c0c000001000149de",
    },
    Vector {
        name: "custom_kind",
        hex: "b1028000ffff020000ff01bd",
    },
    Vector {
        name: "empty_payload",
        hex: "b10201010000000042a2",
    },
    Vector {
        name: "max_payload_54",
        hex: "b10281ffabcd360000070e151c232a31383f464d545b626970777e858c939aa1a8afb6bdc4cbd2d9e0e7eef5fc030a11181f262d343b424950575e656c7363f7",
    },
];

/// Invalid frames: each must be rejected with the named error.
pub const INVALID: &[InvalidVector] = &[
    InvalidVector {
        name: "empty",
        hex: "",
        error: "too-short",
    },
    InvalidVector {
        name: "short_9",
        hex: "b10201010007040000",
        error: "too-short",
    },
    InvalidVector {
        name: "bad_magic",
        hex: "b002010100070400000000051c3d",
        error: "bad-magic",
    },
    InvalidVector {
        name: "bad_version_1",
        hex: "b1010101000704000000000567b2",
        error: "bad-version",
    },
    InvalidVector {
        name: "old_v1_le",
        hex: "b101010003000200aa554eb0",
        error: "bad-version",
    },
    InvalidVector {
        name: "bad_length",
        hex: "b102010100070500000000051f48",
        error: "bad-length",
    },
    InvalidVector {
        name: "trailing_byte",
        hex: "b102010100070400000000051f4800",
        error: "bad-length",
    },
    InvalidVector {
        name: "truncated_trailer",
        hex: "b102010100070400000000051f",
        error: "bad-length",
    },
    InvalidVector {
        name: "payload_too_long",
        hex: "b10201010000370000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
        error: "payload-too-long",
    },
    InvalidVector {
        name: "bad_crc_trailer",
        hex: "b102010100070400000000051f49",
        error: "bad-crc",
    },
    InvalidVector {
        name: "bad_crc_payload",
        hex: "b102010100070400000100051f48",
        error: "bad-crc",
    },
];

#[inline]
fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode a lowercase/uppercase hex string into `out`; returns the byte
/// count or `None` if the hex is odd-length, non-hex, or does not fit.
pub fn decode_hex(hex: &str, out: &mut [u8]) -> Option<usize> {
    let bytes = hex.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let n = bytes.len() / 2;
    if out.len() < n {
        return None;
    }
    for i in 0..n {
        let hi = nibble(bytes[2 * i])?;
        let lo = nibble(bytes[2 * i + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(n)
}
