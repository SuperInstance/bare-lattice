//! CAN-FD frame codec tests (wire version 2, big-endian): roundtrip,
//! bit-flip/truncation/header-tamper rejection, rich errors, endian pins,
//! streaming Decoder, encode_into and const-generic frame sizes.

use bare_lattice::{
    crc16_ccitt, crc16_update, decode, decode_checked, encode, encode_fixed, encode_into,
    encode_into_with_id, encode_with_id, is_custom_kind, max_payload_for, DecodeError, Decoder,
    FRAME_MAGIC, FRAME_VERSION, HEADER_LEN, KIND_CUSTOM_MAX, KIND_CUSTOM_MIN, KIND_FLAG,
    KIND_GCOUNTER, KIND_GSET, KIND_HLC, KIND_LWW, KIND_MAX, KIND_MIN, KIND_MVREG, KIND_OR,
    KIND_ORSET, KIND_PNCOUNTER, KIND_QUOTA, MAX_FRAME, MAX_PAYLOAD, TRAILER_LEN,
};

fn payload_of_len(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
        .collect()
}

fn sample_frame(kind: u8, epoch: u16, len: usize) -> ([u8; MAX_FRAME], usize) {
    let payload = payload_of_len(len);
    let mut frame = [0u8; MAX_FRAME];
    let n = encode(kind, epoch, &payload, &mut frame).expect("payload fits");
    (frame, n)
}

/// Recompute the CRC-16 trailer (big-endian) over `buf[..body]`.
fn resign(buf: &mut [u8], body: usize) {
    let crc = crc16_ccitt(&buf[..body]);
    buf[body..body + TRAILER_LEN].copy_from_slice(&crc.to_be_bytes());
}

#[test]
fn frame_constants_match_design() {
    assert_eq!(MAX_FRAME, 64);
    assert_eq!(MAX_PAYLOAD, 54);
    assert_eq!(HEADER_LEN, 8);
    assert_eq!(TRAILER_LEN, 2);
    assert_eq!(FRAME_MAGIC, 0xB1);
    assert_eq!(FRAME_VERSION, 2);
    assert_eq!(HEADER_LEN + MAX_PAYLOAD + TRAILER_LEN, MAX_FRAME);
    assert_eq!(
        (
            KIND_OR,
            KIND_MAX,
            KIND_GCOUNTER,
            KIND_LWW,
            KIND_MIN,
            KIND_PNCOUNTER,
            KIND_QUOTA,
            KIND_HLC,
            KIND_GSET,
            KIND_ORSET,
            KIND_MVREG,
            KIND_FLAG
        ),
        (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)
    );
    assert_eq!((KIND_CUSTOM_MIN, KIND_CUSTOM_MAX), (0x80, 0xFF));
    assert!(!is_custom_kind(0));
    assert!(!is_custom_kind(12));
    assert!(!is_custom_kind(0x7F));
    assert!(is_custom_kind(0x80));
    assert!(is_custom_kind(0xFF));
}

#[test]
fn crc16_ccitt_check_value_and_incremental() {
    // Standard CRC-16/CCITT-FALSE check value for "123456789".
    assert_eq!(crc16_ccitt(b"123456789"), 0x29B1);
    let msg = b"the quick brown fox";
    let whole = crc16_ccitt(msg);
    let split = crc16_update(crc16_update(0xFFFF, &msg[..4]), &msg[4..]);
    assert_eq!(whole, split);
    assert_eq!(crc16_ccitt(&[]), 0xFFFF);
}

#[test]
fn wire_is_explicitly_big_endian() {
    let mut frame = [0u8; MAX_FRAME];
    let payload = [0x00, 0x03, 0xDE, 0xAD, 0xBE, 0xEF];
    let n = encode_with_id(KIND_LWW, 0x4A, 0x1234, &payload, &mut frame).unwrap();
    assert_eq!(n, 16);
    assert_eq!(&frame[..8], &[0xB1, 2, KIND_LWW, 0x4A, 0x12, 0x34, 6, 0]);
    assert_eq!(&frame[8..14], &payload);
    let crc = crc16_ccitt(&frame[..14]);
    assert_eq!(&frame[14..16], &crc.to_be_bytes());
    assert_eq!(crc, u16::from_be_bytes([frame[14], frame[15]]));

    let d = decode_checked(&frame[..n]).unwrap();
    assert_eq!(d.kind, KIND_LWW);
    assert_eq!(d.id, 0x4A);
    assert_eq!(d.epoch, 0x1234);
    assert_eq!(d.payload, &payload[..]);

    // The same frame with a little-endian epoch/CRC is rejected (CRC differs,
    // and byte order is pinned by these literal assertions above).
    let mut le = frame;
    le[4..6].swap(0, 1);
    assert!(decode(&le[..n]).is_none());
}

#[test]
fn roundtrip_every_length_0_to_max_payload() {
    for len in 0..=MAX_PAYLOAD {
        let payload = payload_of_len(len);
        let kind = match len % 4 {
            0 => KIND_OR,
            1 => KIND_MAX,
            2 => KIND_GCOUNTER,
            _ => KIND_LWW,
        };
        let epoch = (len as u16).wrapping_mul(0x0101) ^ 0xA5A5;
        let mut frame = [0u8; MAX_FRAME];
        let n = encode(kind, epoch, &payload, &mut frame).unwrap();
        assert_eq!(n, HEADER_LEN + len + TRAILER_LEN);
        assert!(n <= MAX_FRAME);
        assert_eq!(frame[3], 0); // plain encode writes cell id 0
        let d = decode(&frame[..n]).unwrap();
        assert_eq!(d.kind, kind);
        assert_eq!(d.id, 0);
        assert_eq!(d.epoch, epoch);
        assert_eq!(d.payload, &payload[..]);
        assert_eq!(d.payload.len(), len);
    }
    let mut frame = [0u8; MAX_FRAME];
    assert!(encode(KIND_OR, 0, &[0u8; MAX_PAYLOAD + 1], &mut frame).is_none());
}

#[test]
fn encode_into_sink_and_capacity() {
    let mut buf = [0u8; 80];
    let n = encode_into(KIND_OR, 1, &[1, 2, 3], &mut buf).unwrap();
    assert_eq!(n, 13);
    assert_eq!(decode_checked(&buf[..n]).unwrap().payload, &[1u8, 2, 3][..]);
    assert_eq!(&buf[n..], &[0u8; 67][..]); // no writes past the frame

    let mut exact = [0u8; 13];
    assert_eq!(encode_into(KIND_OR, 1, &[1, 2, 3], &mut exact).unwrap(), 13);
    let mut short = [0u8; 12];
    assert!(encode_into(KIND_OR, 1, &[1, 2, 3], &mut short).is_none());
    assert!(encode_into(KIND_OR, 0, &[0u8; MAX_PAYLOAD + 1], &mut buf).is_none());

    let mut with_id = [0u8; MAX_FRAME];
    let n = encode_into_with_id(KIND_MAX, 7, 0xBEEF, &[9, 8], &mut with_id).unwrap();
    let d = decode_checked(&with_id[..n]).unwrap();
    assert_eq!((d.kind, d.id, d.epoch), (KIND_MAX, 7, 0xBEEF));
    assert_eq!(d.payload, &[9, 8]);
}

#[test]
fn const_generic_frame_ceiling() {
    assert_eq!(max_payload_for::<64>(), 54);
    assert_eq!(max_payload_for::<32>(), 22);
    assert_eq!(max_payload_for::<10>(), 0);
    assert_eq!(max_payload_for::<9>(), 0);
    assert_eq!(max_payload_for::<100>(), 54);

    let mut small = [0u8; 32];
    assert!(encode_fixed(KIND_OR, 0, &[0u8; 22], &mut small).is_some());
    let n = encode_fixed(KIND_MAX, 0x1234, &[7u8; 22], &mut small).unwrap();
    assert_eq!(n, 32);
    let d = decode_checked(&small[..n]).unwrap();
    assert_eq!(d.epoch, 0x1234);
    assert_eq!(d.payload.len(), 22);
    assert!(encode_fixed(KIND_OR, 0, &[0u8; 23], &mut small).is_none());

    let mut tiny = [0u8; 9];
    assert!(encode_fixed(KIND_OR, 0, &[], &mut tiny).is_none());
    let mut ten = [0u8; 10];
    assert_eq!(encode_fixed(KIND_OR, 0, &[], &mut ten).unwrap(), 10);
}

#[test]
fn every_single_bit_flip_is_rejected() {
    for len in [0usize, 1, 17, MAX_PAYLOAD] {
        let (frame, n) = sample_frame(KIND_LWW, 0x1234, len);
        assert!(decode(&frame[..n]).is_some());
        for byte in 0..n {
            for bit in 0..8 {
                let mut bad = frame;
                bad[byte] ^= 1 << bit;
                assert!(
                    decode(&bad[..n]).is_none(),
                    "bit flip accepted: len={len} byte={byte} bit={bit}"
                );
                assert!(decode_checked(&bad[..n]).is_err());
            }
        }
    }
}

#[test]
fn every_truncation_and_trailing_byte_is_rejected() {
    for len in [0usize, 1, 17, MAX_PAYLOAD] {
        let (frame, n) = sample_frame(KIND_MAX, 0xBEEF, len);
        for cut in 0..n {
            assert!(
                decode(&frame[..cut]).is_none(),
                "truncation accepted: len={len} cut={cut}"
            );
        }
        for extra in [0u8, 0xFF] {
            let mut longer = [0u8; MAX_FRAME + 1];
            longer[..n].copy_from_slice(&frame[..n]);
            longer[n] = extra;
            assert!(
                decode(&longer[..n + 1]).is_none(),
                "trailing byte {extra:#04x} accepted: len={len}"
            );
        }
    }
}

#[test]
fn wrong_magic_and_version_are_rejected_even_with_valid_crc() {
    let len = 17;
    let (frame, n) = sample_frame(KIND_OR, 0x0102, len);
    let body = HEADER_LEN + len;
    assert_eq!(n, body + TRAILER_LEN);

    for magic in [0x00u8, FRAME_MAGIC ^ 1, FRAME_MAGIC.wrapping_add(1), 0xFF] {
        let mut bad = frame;
        bad[0] = magic;
        resign(&mut bad, body);
        assert_eq!(decode_checked(&bad[..n]), Err(DecodeError::BadMagic(magic)));
    }
    for version in [0u8, 1, FRAME_VERSION + 1, 0xFF] {
        let mut bad = frame;
        bad[1] = version;
        resign(&mut bad, body);
        assert_eq!(
            decode_checked(&bad[..n]),
            Err(DecodeError::BadVersion(version))
        );
    }
    // Control: the same re-signing leaves the valid frame accepted.
    let mut ok = frame;
    resign(&mut ok, body);
    assert!(decode(&ok[..n]).is_some());
}

#[test]
fn declared_length_mismatch_is_rejected() {
    let len = 17;
    let (frame, n) = sample_frame(KIND_GCOUNTER, 3, len);
    for declared in [0u8, 16, 18, 54] {
        let mut bad = frame;
        bad[6] = declared;
        let body = HEADER_LEN + declared as usize;
        resign(&mut bad, body);
        assert_eq!(
            decode_checked(&bad[..n]),
            Err(DecodeError::BadLength {
                declared: declared as usize,
                actual: n,
            }),
            "declared length {declared} accepted for {len}-byte payload"
        );
    }
}

#[test]
fn length_55_is_rejected() {
    let mut frame = [0u8; MAX_FRAME];
    let too_long = [0u8; MAX_PAYLOAD + 1];
    assert!(encode(KIND_OR, 7, &too_long, &mut frame).is_none());

    let mut forged = [0u8; MAX_FRAME + 1];
    forged[0] = FRAME_MAGIC;
    forged[1] = FRAME_VERSION;
    forged[2] = KIND_OR;
    forged[4..6].copy_from_slice(&7u16.to_be_bytes());
    forged[6] = MAX_PAYLOAD as u8 + 1; // 55
    let body = HEADER_LEN + 55;
    resign(&mut forged, body);
    assert_eq!(
        decode_checked(&forged),
        Err(DecodeError::PayloadTooLong { declared: 55 })
    );
    assert!(decode(&forged).is_none());
    assert!(decode(&forged[..MAX_FRAME]).is_none());
}

#[test]
fn rich_decode_errors_name_the_failure() {
    assert_eq!(decode_checked(&[]), Err(DecodeError::TooShort { len: 0 }));
    let (frame, n) = sample_frame(KIND_OR, 7, 4);
    assert_eq!(
        decode_checked(&frame[..9]),
        Err(DecodeError::TooShort { len: 9 })
    );

    // Trailing byte: declared 4, actual 15.
    let mut longer = [0u8; MAX_FRAME + 1];
    longer[..n].copy_from_slice(&frame[..n]);
    longer[n] = 0;
    assert_eq!(
        decode_checked(&longer[..n + 1]),
        Err(DecodeError::BadLength {
            declared: 4,
            actual: 15,
        })
    );

    // Bad CRC: expected is the computed CRC, actual is the stored trailer.
    let mut bad = frame;
    bad[n - 1] ^= 1;
    let expected = crc16_ccitt(&bad[..HEADER_LEN + 4]);
    let actual = u16::from_be_bytes([bad[n - 2], bad[n - 1]]);
    assert_eq!(
        decode_checked(&bad[..n]),
        Err(DecodeError::BadCrc { expected, actual })
    );
}

#[test]
fn streaming_decoder_matches_slice_decode() {
    for len in [0usize, 1, 17, MAX_PAYLOAD] {
        let payload = payload_of_len(len);
        let mut frame = [0u8; MAX_FRAME];
        let n = encode_with_id(KIND_LWW, 0x33, 0xABCD, &payload, &mut frame).unwrap();
        let reference = decode_checked(&frame[..n]).unwrap();

        let mut dec = Decoder::new();
        let mut done = false;
        for (i, &b) in frame[..n].iter().enumerate() {
            done = dec.push(b).unwrap();
            if i + 1 < n {
                assert!(!done);
                assert!(!dec.is_complete());
                assert!(dec.decoded().is_none());
            }
        }
        assert!(done && dec.is_complete());
        let d = dec.decoded().unwrap();
        assert_eq!(d, reference);
    }
}

#[test]
fn streaming_decoder_handles_back_to_back_frames_and_errors() {
    let mut f1 = [0u8; MAX_FRAME];
    let n1 = encode_with_id(KIND_MAX, 1, 10, &[0, 0, 0, 7], &mut f1).unwrap();
    let mut f2 = [0u8; MAX_FRAME];
    let n2 = encode_with_id(KIND_MIN, 2, 20, &[0xFF, 0xFF, 0xFF, 0x10], &mut f2).unwrap();

    let mut dec = Decoder::new();
    let mut done = false;
    for &b in &f1[..n1] {
        done = dec.push(b).unwrap();
    }
    assert!(done);
    assert_eq!(dec.decoded().unwrap().id, 1);
    assert_eq!(dec.decoded().unwrap().epoch, 10);

    // Next push resets and begins the second frame.
    let mut done = false;
    for &b in &f2[..n2] {
        done = dec.push(b).unwrap();
    }
    assert!(done);
    assert_eq!(dec.decoded().unwrap().id, 2);
    assert_eq!(dec.decoded().unwrap().epoch, 20);

    // Bad magic on first byte resets the decoder; a valid frame can follow.
    assert_eq!(dec.push(0x00), Err(DecodeError::BadMagic(0x00)));
    let mut done = false;
    for &b in &f1[..n1] {
        done = dec.push(b).unwrap();
    }
    assert!(done);
    assert_eq!(dec.decoded().unwrap().kind, KIND_MAX);

    // Bad trailer is reported on the final byte and resets.
    let mut bad = f1;
    bad[n1 - 1] ^= 1;
    let mut dec = Decoder::new();
    let mut last = Ok(false);
    for &b in &bad[..n1] {
        last = dec.push(b);
    }
    assert!(matches!(last, Err(DecodeError::BadCrc { .. })));
    assert!(!dec.is_complete());
    assert!(dec.decoded().is_none());

    // A stream that stops mid-frame never completes.
    let mut dec = Decoder::new();
    for &b in &f1[..n1 - 1] {
        assert!(!dec.push(b).unwrap());
    }
    assert!(!dec.is_complete());
}
