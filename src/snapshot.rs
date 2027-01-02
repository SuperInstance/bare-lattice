//! Tear-free multi-word snapshot: an atomic-word seqlock.
//!
//! # Why not `SnapshotCell<T: JoinSemilattice>`?
//!
//! The obvious 0.2 generalization is a seqlock that owns an arbitrary owner
//! cell `T`. Under `#![forbid(unsafe_code)]` that cannot be done soundly: the
//! seqlock needs interior mutability for non-atomic `T` (an `UnsafeCell<T>`
//! with unsafe reads/writes coordinated by the version word). With only safe
//! code, the snapshot storage must be atomics — hence `[AtomicU32; WORDS]`.
//! Callers that need a multi-word cell handoff should either use
//! `SeqSnapshot` over the cell's raw words (e.g. `LwwCell` packs into two
//! words: `epoch << 16 | stamp` and `value`) or keep the cell owner-local.

use core::sync::atomic::{fence, AtomicU32, Ordering};

/// Returned by [`SeqSnapshot::try_publish`] when another publish appears to be
/// in flight (odd version or lost the version CAS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishError {
    /// The version word was odd, or `compare_exchange` lost a race.
    Busy,
}

/// Tear-free multi-word snapshot: an atomic-word seqlock.
///
/// # Preconditions
///
/// - **Single writer**: at most one context may call `publish` at a time. Two
///   concurrent writers would both load the same version and break the
///   odd/even invariant. Any number of readers may call `read` concurrently
///   with the writer and with each other. `try_publish` detects an already
///   odd version and a lost CAS, but two writers that both observe an even
///   version still race on the word writes; it is a debug/hygiene check, not
///   multi-writer support.
/// - The type system does not enforce the single-writer rule. The caller
///   owns exclusion (interrupt mask, critical section, or a single owner
///   task). Breaking it can publish a torn mix that `read` then accepts.
/// - `WORDS` words are logical state; each word is an `AtomicU32`, so no
///   `unsafe` is needed.
///
/// # Guarantee
///
/// `read(tries)` returns `Some(words)` that is either all-old or all-new with
/// respect to a completed `publish`, or `None` when the writer was in flux
/// (odd version) or changed the version on every attempt. It never returns a
/// torn mix. The worst case is bounded by `tries` attempts of at most
/// `WORDS + 2` atomic loads each.
///
/// # Ordering audit
///
/// - Writer: `store(v+1)` then `fence(Release)` makes the odd marker visible
///   before any of the relaxed word stores: a reader that sees a new word and
///   then runs its own `fence(Acquire)` must also see the odd marker. A
///   `store(v+1, Release)` alone does not do this, and tore on Armv8-A before
///   0.3.1. The trailing `store(v+2, Release)` makes the
///   word stores visible before readers that load the even version with
///   `Acquire`.
/// - Reader: `load(Acquire)` of v1 orders the subsequent relaxed word loads
///   after the even marker; `fence(Acquire)` after the word loads plus
///   `load(Acquire)` of v2 ensures no word load was reordered after the
///   validation load. Accepting only when `v1 == v2` and `v1` is even means no
///   publish overlapped the word-load window.
/// - In-flux version is odd, so a read that starts during a publish refuses
///   rather than observing a mix.
///
/// # Limit
///
/// The version is a wrapping `u32`; a full 2^32-increment ABA inside one read
/// window would be needed to hide a change, which is outside the bounded
/// retry budget in practice.
pub struct SeqSnapshot<const WORDS: usize> {
    version: AtomicU32,
    words: [AtomicU32; WORDS],
}

impl<const WORDS: usize> SeqSnapshot<WORDS> {
    pub const fn new() -> Self {
        Self {
            version: AtomicU32::new(0),
            words: [const { AtomicU32::new(0) }; WORDS],
        }
    }

    /// Current version word: even when stable, odd during a publish (or after
    /// a `try_publish` writer claimed the marker). Wrapping `u32`.
    pub fn sequence(&self) -> u32 {
        self.version.load(Ordering::Acquire)
    }

    /// True when the snapshot changed since `since` was observed with
    /// [`SeqSnapshot::sequence`] (or `try_publish`). Conservative: an odd
    /// in-flight version also reads as changed.
    pub fn has_changed(&self, since: u32) -> bool {
        self.sequence() != since
    }

    /// Single-writer publish: the version is odd while the words are in flux.
    ///
    /// The caller must ensure only one writer calls this at a time.
    /// Concurrent `publish` is undefined for the seqlock invariant: both
    /// writers can observe the same even version, both store an odd marker,
    /// and readers can accept a mix of the two writes.
    pub fn publish(&self, src: &[u32; WORDS]) {
        let v = self.version.load(Ordering::Relaxed);
        self.version.store(v.wrapping_add(1), Ordering::Relaxed);
        // A release *store* orders what came before it. Only a fence keeps the
        // word stores below from becoming visible before the odd marker.
        fence(Ordering::Release);
        for (dst, &s) in self.words.iter().zip(src.iter()) {
            dst.store(s, Ordering::Relaxed);
        }
        self.version.store(v.wrapping_add(2), Ordering::Release);
    }

    /// Single-writer publish that first claims the odd version with a
    /// compare-exchange, returning `Err(PublishError::Busy)` if the snapshot was
    /// already odd or another writer won the CAS. Returns the new even
    /// sequence token on success (same token as `sequence()` after publish).
    ///
    /// This catches overlapping `try_publish` callers, not a `try_publish`
    /// racing the unchecked `publish`; the single-writer precondition still
    /// holds. Gated on `target_has_atomic = "32"` because `compare_exchange`
    /// is unavailable on thumbv6m.
    #[cfg(target_has_atomic = "32")]
    pub fn try_publish(&self, src: &[u32; WORDS]) -> Result<u32, PublishError> {
        let v = self.version.load(Ordering::Acquire);
        if v & 1 != 0 {
            return Err(PublishError::Busy);
        }
        self.version
            .compare_exchange(v, v.wrapping_add(1), Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| PublishError::Busy)?;
        // Same reason as in `publish`.
        fence(Ordering::Release);
        for (dst, &s) in self.words.iter().zip(src.iter()) {
            dst.store(s, Ordering::Relaxed);
        }
        let next = v.wrapping_add(2);
        self.version.store(next, Ordering::Release);
        Ok(next)
    }

    /// Tear-free read. `tries` bounds the retry count so the WCET is bounded;
    /// `None` means no stable snapshot was seen within that budget
    /// (`tries == 0` always returns `None`).
    pub fn read(&self, tries: u32) -> Option<[u32; WORDS]> {
        let mut out = [0u32; WORDS];
        if self.read_into(&mut out, tries) {
            Some(out)
        } else {
            None
        }
    }

    /// Tear-free read directly into a caller-provided buffer (same semantics
    /// as [`SeqSnapshot::read`]); returns false on instability. On failure the
    /// contents of `out` are unspecified (partial words may have been written
    /// before a retry, but never returned as a snapshot).
    pub fn read_into(&self, out: &mut [u32; WORDS], tries: u32) -> bool {
        for _ in 0..tries {
            let v1 = self.version.load(Ordering::Acquire);
            if v1 & 1 != 0 {
                continue;
            }
            for (dst, src) in out.iter_mut().zip(self.words.iter()) {
                *dst = src.load(Ordering::Relaxed);
            }
            fence(Ordering::Acquire);
            let v2 = self.version.load(Ordering::Acquire);
            if v1 == v2 {
                return true;
            }
        }
        false
    }
}

impl<const WORDS: usize> Default for SeqSnapshot<WORDS> {
    fn default() -> Self {
        Self::new()
    }
}
