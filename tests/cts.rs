//! Conformance vector tests: golden frames from `tests/vectors/*.txt` must
//! agree with the compiled `bare_lattice::cts` module, decode cleanly (valid)
//! or fail with the named rich error (invalid), and re-encode byte-identically.

use bare_lattice::cts;
use bare_lattice::{
    decode, decode_checked, encode_into_with_id, DecodeError, Decoder, FRAME_VERSION, MAX_FRAME,
};

fn parse_valid() -> Vec<(String, String)> {
    include_str!("vectors/valid.txt")
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut it = line.split_whitespace();
            let name = it.next().expect("name").to_string();
            let hex = it.next().expect("hex").to_string();
            assert!(it.next().is_none(), "extra field in valid vector {name}");
            Some((name, hex))
        })
        .collect()
}

fn parse_invalid() -> Vec<(String, String, String)> {
    include_str!("vectors/invalid.txt")
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut it = line.split_whitespace();
            let name = it.next().expect("name").to_string();
            // '-' is the golden-file placeholder for the empty input.
            let hex = match it.next().expect("hex") {
                "-" => String::new(),
                h => h.to_string(),
            };
            let error = it.next().expect("error").to_string();
            assert!(it.next().is_none(), "extra field in invalid vector {name}");
            Some((name, hex, error))
        })
        .collect()
}

fn error_tag(e: DecodeError) -> &'static str {
    match e {
        DecodeError::TooShort { .. } => "too-short",
        DecodeError::BadMagic(_) => "bad-magic",
        DecodeError::BadVersion(_) => "bad-version",
        DecodeError::PayloadTooLong { .. } => "payload-too-long",
        DecodeError::BadLength { .. } => "bad-length",
        DecodeError::BadCrc { .. } => "bad-crc",
        DecodeError::BadPayload => "bad-payload",
        DecodeError::Unbound { .. } => "unbound",
    }
}

#[test]
fn compiled_vectors_match_golden_files() {
    let valid = parse_valid();
    assert_eq!(valid.len(), cts::VALID.len());
    assert_eq!(valid.len(), 16);
    for (file, module) in valid.iter().zip(cts::VALID.iter()) {
        assert_eq!(file.0, module.name);
        assert_eq!(file.1, module.hex);
    }
    let invalid = parse_invalid();
    assert_eq!(invalid.len(), cts::INVALID.len());
    assert_eq!(invalid.len(), 11);
    for (file, module) in invalid.iter().zip(cts::INVALID.iter()) {
        assert_eq!(file.0, module.name);
        assert_eq!(file.1, module.hex);
        assert_eq!(file.2, module.error);
    }
}

#[test]
fn valid_vectors_decode_reencode_and_stream() {
    let mut total = 0u32;
    for v in cts::VALID {
        let mut buf = [0u8; 128];
        let n = cts::decode_hex(v.hex, &mut buf).expect("hex");
        assert!(n <= MAX_FRAME, "{}: length {n}", v.name);
        let d = decode_checked(&buf[..n]).unwrap_or_else(|e| panic!("{}: {e:?}", v.name));
        assert_eq!(decode(&buf[..n]), Some(d), "{}", v.name);
        assert_eq!(buf[1], FRAME_VERSION, "{}", v.name);
        // Byte-identical re-encode with the same kind/id/epoch/payload.
        let mut out = [0u8; MAX_FRAME];
        let m = encode_into_with_id(d.kind, d.id, d.epoch, d.payload, &mut out)
            .unwrap_or_else(|| panic!("{}: re-encode failed", v.name));
        assert_eq!(m, n, "{}", v.name);
        assert_eq!(&out[..m], &buf[..n], "{}", v.name);
        // Streaming decoder agrees byte-for-byte.
        let mut dec = Decoder::new();
        let mut done = false;
        for &b in &buf[..n] {
            done = dec
                .push(b)
                .unwrap_or_else(|e| panic!("{}: stream {e:?}", v.name));
        }
        assert!(done, "{}", v.name);
        assert_eq!(dec.decoded(), Some(d), "{}", v.name);
        total += 1;
    }
    assert_eq!(total, 16);
}

#[test]
fn invalid_vectors_fail_with_the_named_error() {
    let mut total = 0u32;
    for v in cts::INVALID {
        let mut buf = [0u8; 128];
        let n = if v.hex.is_empty() || v.hex == "-" {
            0
        } else {
            cts::decode_hex(v.hex, &mut buf).expect("hex")
        };
        let err = decode_checked(&buf[..n]).expect_err(&format!("{} accepted", v.name));
        assert_eq!(error_tag(err), v.error, "{}: {err:?}", v.name);
        assert!(decode(&buf[..n]).is_none(), "{} decode() accepted", v.name);
        // The streaming decoder also rejects: either during push (header
        // checks) or because the byte stream never completes (length errors
        // are end-of-frame properties).
        let mut dec = Decoder::new();
        let mut rejected = false;
        for &b in &buf[..n] {
            if dec.push(b).is_err() {
                rejected = true;
                break;
            }
        }
        if !rejected {
            assert!(!dec.is_complete(), "{} streamed accepted", v.name);
        }
        total += 1;
    }
    assert_eq!(total, 11);
}

#[test]
fn specific_vector_assertions() {
    // custom kind and id byte are preserved.
    let mut buf = [0u8; 128];
    let n = cts::decode_hex(cts::VALID[13].hex, &mut buf).unwrap();
    let d = decode_checked(&buf[..n]).unwrap();
    assert_eq!((d.kind, d.id, d.epoch), (0x80, 0, 0xFFFF));
    assert_eq!(d.payload, &[0x00, 0xFF]);

    // max payload 54 is the largest accepted frame.
    let n = cts::decode_hex(cts::VALID[15].hex, &mut buf).unwrap();
    assert_eq!(n, 64);
    assert_eq!(decode_checked(&buf[..n]).unwrap().payload.len(), 54);

    // The v1 little-endian frame is rejected at the version check.
    let n = cts::decode_hex(cts::INVALID[4].hex, &mut buf).unwrap();
    assert_eq!(decode_checked(&buf[..n]), Err(DecodeError::BadVersion(1)));
}

#[test]
fn hex_helper_rejects_bad_input() {
    let mut out = [0u8; 8];
    assert_eq!(cts::decode_hex("", &mut out), Some(0));
    assert_eq!(cts::decode_hex("abc", &mut out), None);
    assert_eq!(cts::decode_hex("zz", &mut out), None);
    assert_eq!(cts::decode_hex("001122334455667788", &mut out), None);
    let mut upper = [0u8; 2];
    assert_eq!(cts::decode_hex("B102", &mut upper), Some(2));
    assert_eq!(upper, [0xB1, 0x02]);
}
