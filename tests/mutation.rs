//! Streaming-decoder mutation campaign (PRE-REGISTRATION K-MUT-1).
//! Prints planted/caught denominators. Does not rewrite decoder behaviour.

use bare_lattice::cts;
use bare_lattice::{decode_checked, DecodeError, Decoder, MAX_FRAME};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

fn decode_hex_frame(hex: &str) -> Vec<u8> {
    let mut buf = [0u8; 128];
    let n = cts::decode_hex(hex, &mut buf).expect("golden hex");
    buf[..n].to_vec()
}

/// Owned decode view: kind, id, epoch, payload.
type FrameView = (u8, u8, u16, Vec<u8>);

/// Feed `bytes`. Success means the last byte completed exactly one frame
/// and no `push` error occurred.
fn stream_exact(bytes: &[u8]) -> Result<Option<FrameView>, DecodeError> {
    let mut dec = Decoder::new();
    let mut done = false;
    for &b in bytes {
        done = dec.push(b)?;
    }
    if done {
        let d = dec.decoded().expect("complete");
        Ok(Some((d.kind, d.id, d.epoch, d.payload.to_vec())))
    } else {
        Ok(None)
    }
}

fn slice_view(bytes: &[u8]) -> Option<FrameView> {
    decode_checked(bytes)
        .ok()
        .map(|d| (d.kind, d.id, d.epoch, d.payload.to_vec()))
}

fn exact_agree(bytes: &[u8]) -> bool {
    match (slice_view(bytes), stream_exact(bytes)) {
        (Some(slice), Ok(Some(stream))) => slice == stream,
        (None, Ok(None)) => true,
        (None, Err(_)) => true,
        _ => false,
    }
}

fn recover_after_error(bad: &[u8], good: &[u8]) -> bool {
    let mut dec = Decoder::new();
    let mut saw_err = false;
    for &b in bad {
        if dec.push(b).is_err() {
            saw_err = true;
            break;
        }
    }
    if !saw_err {
        dec.reset();
    }
    let mut done = false;
    for &b in good {
        match dec.push(b) {
            Ok(flag) => done = flag,
            Err(_) => return false,
        }
    }
    done && decode_checked(good).is_ok()
}

#[test]
fn planted_golden_bitflips_streaming_law() {
    let mut planted = 0u32;
    let mut caught = 0u32;
    let mut violations = 0u32;
    let mut slice_rejected = 0u32;
    let recovery = decode_hex_frame(cts::VALID[0].hex);

    for v in cts::VALID {
        let frame = decode_hex_frame(v.hex);
        assert!(exact_agree(&frame), "{} golden must stream", v.name);
        for bit in 0..frame.len() * 8 {
            let mut mutant = frame.clone();
            mutant[bit / 8] ^= 1 << (bit % 8);
            planted += 1;
            if decode_checked(&mutant).is_err() {
                slice_rejected += 1;
            }
            if exact_agree(&mutant) {
                caught += 1;
            } else {
                violations += 1;
                eprintln!(
                    "law violation: vector={} bit={} slice_ok={} stream={:?}",
                    v.name,
                    bit,
                    decode_checked(&mutant).is_ok(),
                    stream_exact(&mutant)
                );
            }
            if decode_checked(&mutant).is_err() {
                assert!(
                    recover_after_error(&mutant, &recovery),
                    "recovery failed after {} bit {}",
                    v.name,
                    bit
                );
            }
        }
    }

    println!(
        "planted_flips={planted} caught={caught} caught/planted={caught}/{planted} \
         law_violations/planted={violations}/{planted} slice_rejected/planted={slice_rejected}/{planted}"
    );
    assert_eq!(planted, 3200);
    assert_eq!(caught, 3200);
    assert_eq!(violations, 0);
}

#[test]
fn seeded_mutation_streaming_law() {
    let corpus: Vec<Vec<u8>> = cts::VALID.iter().map(|v| decode_hex_frame(v.hex)).collect();
    let mut rng = SplitMix64::new(0x0D3C_0DE2_2026_0101);
    let mut rounds = 0u32;
    let mut violations = 0u32;

    for _ in 0..8000 {
        let mut mutant = corpus[rng.below(corpus.len())].clone();
        let original_len = mutant.len();
        let nmut = 1 + rng.below(3);
        let mut appended = false;
        let mut truncated = false;
        for _ in 0..nmut {
            match rng.below(5) {
                0 if !mutant.is_empty() => {
                    let bit = rng.below(mutant.len() * 8);
                    mutant[bit / 8] ^= 1 << (bit % 8);
                }
                1 if !mutant.is_empty() => {
                    let i = rng.below(mutant.len());
                    mutant[i] = (rng.next_u64() & 0xFF) as u8;
                }
                2 if mutant.len() > 1 => {
                    let keep = 1 + rng.below(mutant.len() - 1);
                    mutant.truncate(keep);
                    truncated = true;
                }
                3 => {
                    let extra = 1 + rng.below(4);
                    for _ in 0..extra {
                        if mutant.len() < MAX_FRAME + 8 {
                            mutant.push((rng.next_u64() & 0xFF) as u8);
                        }
                    }
                    appended = true;
                }
                _ if !mutant.is_empty() => {
                    let i = rng.below(mutant.len());
                    mutant[i] = (rng.next_u64() & 0xFF) as u8;
                }
                _ => {}
            }
        }

        rounds += 1;
        let mut ok = true;
        if truncated && mutant.len() < original_len && !appended {
            match stream_exact(&mutant) {
                Ok(None) | Err(_) => {}
                Ok(Some(_)) => ok = false,
            }
        } else if appended && mutant.len() > original_len {
            // A completed prefix must itself be a decode_checked success.
            let mut dec = Decoder::new();
            let mut prefix_end = None;
            for (i, &b) in mutant.iter().enumerate() {
                match dec.push(b) {
                    Ok(true) => prefix_end = Some(i + 1),
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
            if let Some(end) = prefix_end {
                if decode_checked(&mutant[..end]).is_err() {
                    ok = false;
                }
            }
        } else if mutant.len() == original_len {
            if !exact_agree(&mutant) {
                ok = false;
            }
        } else if !exact_agree(&mutant) && mutant.len() == original_len {
            ok = false;
        }

        // Panic-freedom is the absence of a test abort. Record disagreement.
        if !ok {
            violations += 1;
        }
    }

    println!("seeded_rounds={rounds} law_violations/rounds={violations}/{rounds}");
    assert_eq!(rounds, 8000);
    assert_eq!(violations, 0);
}

#[test]
fn invalid_goldens_do_not_stream_complete() {
    let mut total = 0u32;
    let mut rejected = 0u32;
    for v in cts::INVALID {
        let bytes = if v.hex.is_empty() || v.hex == "-" {
            Vec::new()
        } else {
            decode_hex_frame(v.hex)
        };
        total += 1;
        let stream_ok = matches!(stream_exact(&bytes), Ok(Some(_)));
        if !stream_ok {
            rejected += 1;
        }
    }
    println!("invalid_goldens rejected/total={rejected}/{total}");
    assert_eq!(total, 11);
    assert_eq!(rejected, 11);
}
