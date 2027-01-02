//! `SeqSnapshot` tests: sequential API, deterministic interleaving model
//! (C5 style, L=4 / span=8 => 495 interleavings) and a host stress run.
//!
//! Verification choice: the deterministic interleaving model is the primary
//! check (exhaustive over all 495 reader/writer interleavings); a single
//! writer / single reader host thread stress run is included as a secondary
//! check.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use bare_lattice::SeqSnapshot;

#[test]
fn seq_snapshot_8_publish_read() {
    let snap = SeqSnapshot::<8>::new();
    assert_eq!(snap.read(4), Some([0u32; 8]));

    let a = [1, 2, 3, 4, 5, 6, 7, 8];
    snap.publish(&a);
    assert_eq!(snap.read(4), Some(a));
    assert_eq!(snap.read(1), Some(a));

    let b = [0xFFFF_FFFF, 0x8000_0000, 0, 0x1_0000, 0x7FFF_FFFF, 1, 2, 3];
    snap.publish(&b);
    assert_eq!(snap.read(4), Some(b));
    assert_eq!(snap.read(1), Some(b));

    // Zero retries is an explicit refusal, not a stale read.
    assert_eq!(snap.read(0), None);
    // Default constructor starts at version 0 (all-zero words).
    let d = SeqSnapshot::<8>::default();
    assert_eq!(d.read(1), Some([0u32; 8]));
}

// -------- deterministic interleaving model (C5 style) --------
//
// Writer publishes L=4 words in order; a publish makes `version` odd before
// touching words and even again after the last word. `c` is the cumulative
// number of lane writes the writer has completed. An interleaving is the
// non-decreasing tuple (c_0, c_1, c_2, c_3) of writer progress at the instant
// the reader loads words 0..3, with c_j in [4, 12] (base=4, span=8): the writer
// does up to two full extra publishes during the reader's pass.
//
// Monotonicity gives C(8 + 4, 4) = 495 interleavings (the C5 model grid).

const L: usize = 4;
const BASE: usize = 4;
const SPAN: usize = 8;
const MAX_C: usize = BASE + SPAN; // 12

/// Version word after `c` lane writes: 2*p when stable, 2*p+1 mid-publish.
fn model_version(c: usize) -> u32 {
    let p = (c / L) as u32;
    let mid = c % L;
    2 * p + u32::from(mid > 0)
}

/// Generation held by lane `j` after `c` lane writes (C5 `lane_gen`).
fn model_lane_gen(c: usize, j: usize) -> u32 {
    let p = (c / L) as u32;
    let mid = c % L;
    if mid > j {
        p
    } else {
        p - 1
    }
}

/// Model of one `read(1)` attempt under the interleaving `c`.
/// Mirrors `SeqSnapshot::read` with `tries = 1`: load version (v1), reject if
/// odd, load all lanes, check v2, accept iff v1 == v2. The writer progress at
/// the v1 and v2 loads is taken as `c[0]` and `c[L-1]`; any other placement
/// consistent with program order can only increase the chance of rejection.
fn model_read(c: [usize; L]) -> Option<[u32; L]> {
    let v1 = model_version(c[0]);
    if v1 & 1 != 0 {
        return None;
    }
    let out = [
        model_lane_gen(c[0], 0),
        model_lane_gen(c[1], 1),
        model_lane_gen(c[2], 2),
        model_lane_gen(c[3], 3),
    ];
    let v2 = model_version(c[3]);
    if v1 != v2 {
        return None;
    }
    Some(out)
}

#[test]
fn deterministic_interleaving_model_never_accepts_a_tear() {
    let mut interleavings = 0u32;
    let mut torn_interleavings = 0u32;
    let mut accepted = 0u32;
    let mut accepted_torn = 0u32;
    let mut refused = 0u32;

    for c0 in BASE..=MAX_C {
        for c1 in c0..=MAX_C {
            for c2 in c1..=MAX_C {
                for c3 in c2..=MAX_C {
                    let c = [c0, c1, c2, c3];
                    interleavings += 1;
                    let lanes_at_read = [
                        model_lane_gen(c0, 0),
                        model_lane_gen(c1, 1),
                        model_lane_gen(c2, 2),
                        model_lane_gen(c3, 3),
                    ];
                    let torn = lanes_at_read.iter().any(|&g| g != lanes_at_read[0]);
                    if torn {
                        torn_interleavings += 1;
                    }
                    match model_read(c) {
                        Some(out) => {
                            accepted += 1;
                            let all_equal = out.iter().all(|&g| g == out[0]);
                            if !all_equal {
                                accepted_torn += 1;
                            }
                            assert!(
                                all_equal,
                                "model accepted torn snapshot {out:?} for interleaving {c:?}"
                            );
                            // A consistent snapshot holds the generation that was
                            // fully published: its version is 2*(g+1), even.
                            assert_eq!(model_version(c[0]), 2 * (out[0] + 1));
                        }
                        None => {
                            refused += 1;
                            // None must correspond to an interruption: either an odd
                            // (in-flux) version was seen or the version changed.
                            assert!(
                                torn || model_version(c[0]) != model_version(c[3]),
                                "model refused a stable interleaving {c:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    assert_eq!(interleavings, 495, "C(8+4, 4) monotone interleavings");
    assert_eq!(
        torn_interleavings, 346,
        "matches C5 torn count for L=4/span=8"
    );
    assert_eq!(accepted_torn, 0);
    assert_eq!(accepted + refused, interleavings);
    assert!(accepted > 0, "some stable interleavings must be accepted");
    assert!(refused > 0, "interrupted interleavings must return None");
    println!(
        "interleavings={interleavings} torn_interleavings={torn_interleavings} \
         accepted={accepted} accepted_torn={accepted_torn} refused={refused}"
    );
}

#[test]
fn host_stress_single_writer_never_tears() {
    const WORDS: usize = 8;
    const WRITES: u32 = 100_000;

    let snap = Arc::new(SeqSnapshot::<WORDS>::new());
    let done = Arc::new(AtomicBool::new(false));
    let writer_snap = Arc::clone(&snap);
    let writer_done = Arc::clone(&done);

    let writer = thread::spawn(move || {
        for g in 1..=WRITES {
            writer_snap.publish(&[g; WORDS]);
        }
        writer_done.store(true, Ordering::Release);
    });

    let mut accepted = 0u64;
    let mut refused = 0u64;
    loop {
        match snap.read(8) {
            Some(v) => {
                accepted += 1;
                let first = v[0];
                assert!(v.iter().all(|&x| x == first), "torn snapshot: {v:?}");
                assert!(first <= WRITES, "unexpected generation {first}");
                if done.load(Ordering::Acquire) {
                    break;
                }
            }
            None => {
                refused += 1;
                thread::yield_now();
            }
        }
    }
    writer.join().unwrap();

    assert_eq!(snap.read(8), Some([WRITES; WORDS]));
    assert!(accepted > 0);
    println!("host_stress accepted={accepted} refused={refused}");
}

#[test]
fn host_stress_try_publish_never_tears() {
    const WORDS: usize = 8;
    const WRITES: u32 = 100_000;

    let snap = Arc::new(SeqSnapshot::<WORDS>::new());
    let done = Arc::new(AtomicBool::new(false));
    let writer_snap = Arc::clone(&snap);
    let writer_done = Arc::clone(&done);

    let writer = thread::spawn(move || {
        for g in 1..=WRITES {
            writer_snap.try_publish(&[g; WORDS]).unwrap();
        }
        writer_done.store(true, Ordering::Release);
    });

    let mut accepted = 0u64;
    let mut refused = 0u64;
    loop {
        match snap.read(8) {
            Some(v) => {
                accepted += 1;
                let first = v[0];
                assert!(v.iter().all(|&x| x == first), "torn snapshot: {v:?}");
                assert!(first <= WRITES, "unexpected generation {first}");
                if done.load(Ordering::Acquire) {
                    break;
                }
            }
            None => {
                refused += 1;
                thread::yield_now();
            }
        }
    }
    writer.join().unwrap();

    assert_eq!(snap.read(8), Some([WRITES; WORDS]));
    assert!(accepted > 0);
    println!("host_stress accepted={accepted} refused={refused}");
}

#[test]
fn read_into_sequence_and_has_changed() {
    let snap = SeqSnapshot::<4>::new();
    assert_eq!(snap.sequence(), 0);
    assert!(!snap.has_changed(0));

    let mut out = [0u32; 4];
    assert!(!snap.read_into(&mut out, 0)); // zero tries refuses
    assert!(snap.read_into(&mut out, 1));
    assert_eq!(out, [0, 0, 0, 0]);

    snap.publish(&[10, 20, 30, 40]);
    let token = snap.sequence();
    assert_eq!(token, 2);
    assert!(snap.has_changed(0));
    assert!(!snap.has_changed(token));
    assert!(snap.read_into(&mut out, 2));
    assert_eq!(out, [10, 20, 30, 40]);

    snap.publish(&[50, 60, 70, 80]);
    assert!(snap.has_changed(token));
    assert_eq!(snap.read(1), Some([50, 60, 70, 80]));
}

#[test]
fn try_publish_returns_sequence_and_rejects_odd() {
    let snap = SeqSnapshot::<4>::new();
    let token = snap.try_publish(&[1, 2, 3, 4]).unwrap();
    assert_eq!(token, 2);
    assert_eq!(snap.sequence(), 2);
    assert_eq!(snap.read(1), Some([1, 2, 3, 4]));

    let token2 = snap.try_publish(&[5, 6, 7, 8]).unwrap();
    assert_eq!(token2, 4);
    assert!(snap.has_changed(token));
    assert!(!snap.has_changed(token2));
    assert_eq!(snap.read(1), Some([5, 6, 7, 8]));

    // Default works and read_into agrees with read.
    let d = SeqSnapshot::<4>::default();
    let mut out = [9u32; 4];
    assert!(d.read_into(&mut out, 1));
    assert_eq!(out, [0, 0, 0, 0]);
    // A normal publish advances the sequence past a try_publish token.
    let t = d.try_publish(&[7, 7, 7, 7]).unwrap();
    d.publish(&[8, 8, 8, 8]);
    assert_ne!(d.sequence(), t);
}
