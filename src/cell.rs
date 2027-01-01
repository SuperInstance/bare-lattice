//! Join-semilattice cells: owner-context (`&mut self`) and atomic cells.
//!
//! Every owner cell implements [`JoinSemilattice`]. Cells whose state has a
//! natural bottom also implement [`Delta`], so a sync layer can send only the
//! portion of `self` that `other` does not already have.

use core::sync::atomic::{AtomicU32, Ordering};

/// Owner-context join. The caller has exclusive access, so `&mut self` is
/// enough and no interior mutability is needed.
pub trait JoinSemilattice {
    /// Least upper bound of `self` and `other`, applied in place.
    /// Must be idempotent, commutative and associative.
    fn join(&mut self, other: &Self);
    /// True when `other` adds nothing to `self` (delta suppression).
    fn absorbs(&self, other: &Self) -> bool;
    /// Join and report whether `self` changed (changed-flag gossip helper).
    ///
    /// The default derives the answer from [`JoinSemilattice::absorbs`] before
    /// joining; cells with a cheaper exact check override it. For every cell in
    /// this crate, `join_changed(o) == (join(a, o) != a) == !a.absorbs(o)`.
    #[inline]
    fn join_changed(&mut self, other: &Self) -> bool {
        let changed = !self.absorbs(other);
        self.join(other);
        changed
    }
}

/// Cross-context join: a single 32-bit word updated with a hardware RMW.
pub trait AtomicJoinSemilattice {
    /// Least upper bound of `self` and `other`, applied in place.
    fn join(&self, other: &Self);
    /// True when `other` adds nothing to `self`.
    fn absorbs(&self, other: &Self) -> bool;
    /// Join and report whether the value changed. On atomic cells this is a
    /// best-effort check-then-RMW pair: a concurrent writer can change the
    /// value between the check and the RMW, so the returned flag is only a hint
    /// for single-writer gossip paths (use the return value of the hardware
    /// RMW directly if exact change detection is required).
    #[inline]
    fn join_changed(&self, other: &Self) -> bool {
        let changed = !self.absorbs(other);
        self.join(other);
        changed
    }
}

/// Delta extraction: the portion of `self` that `other` does not already
/// contain. Implementations must satisfy
/// `join(other, self.delta(other)) == join(self, other)`.
pub trait Delta {
    /// Return the minimal delta; every cell returns a value built from its own
    /// bottom (OR: only new bits; Max/Min: `self` only when it wins, else
    /// bottom; Lww: `self` only when its key is greater, else bottom;
    /// counters: only grown lanes).
    fn delta(&self, other: &Self) -> Self;
}

// ------------------------------------------------------------ owner cells

/// Bit flags; join is bitwise OR. Fits one 32-bit word (4 B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OrCell(u32);

impl OrCell {
    pub const fn new(v: u32) -> Self {
        Self(v)
    }
    pub const fn get(&self) -> u32 {
        self.0
    }
    /// Overwrite the cell. Use only to initialise or replace local state; the
    /// monotone join is [`JoinSemilattice::join`].
    pub fn set(&mut self, v: u32) {
        self.0 = v;
    }
}

impl JoinSemilattice for OrCell {
    #[inline]
    fn join(&mut self, other: &Self) {
        self.0 |= other.0;
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.0 & other.0 == other.0
    }
    #[inline]
    fn join_changed(&mut self, other: &Self) -> bool {
        let changed = self.0 & other.0 != other.0;
        self.0 |= other.0;
        changed
    }
}

impl Delta for OrCell {
    #[inline]
    fn delta(&self, other: &Self) -> Self {
        Self(self.0 & !other.0)
    }
}

/// Monotone maximum; join is `max`. Fits one 32-bit word (4 B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaxCell(u32);

impl MaxCell {
    pub const fn new(v: u32) -> Self {
        Self(v)
    }
    pub const fn get(&self) -> u32 {
        self.0
    }
    /// Overwrite the cell. Use only to initialise or replace local state.
    pub fn set(&mut self, v: u32) {
        self.0 = v;
    }
}

impl JoinSemilattice for MaxCell {
    #[inline]
    fn join(&mut self, other: &Self) {
        self.0 = self.0.max(other.0);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.0 >= other.0
    }
    #[inline]
    fn join_changed(&mut self, other: &Self) -> bool {
        let before = self.0;
        self.0 = self.0.max(other.0);
        self.0 != before
    }
}

impl Delta for MaxCell {
    #[inline]
    fn delta(&self, other: &Self) -> Self {
        if self.0 > other.0 {
            *self
        } else {
            Self(0)
        }
    }
}

/// Monotone minimum; join is `min` (dual of [`MaxCell`]). Fits one 32-bit
/// word (4 B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MinCell(u32);

impl MinCell {
    /// Identity / bottom for `min` is `u32::MAX`.
    pub const fn new(v: u32) -> Self {
        Self(v)
    }
    pub const fn get(&self) -> u32 {
        self.0
    }
    /// Overwrite the cell. Use only to initialise or replace local state.
    pub fn set(&mut self, v: u32) {
        self.0 = v;
    }
}

impl Default for MinCell {
    fn default() -> Self {
        Self(u32::MAX)
    }
}

impl JoinSemilattice for MinCell {
    #[inline]
    fn join(&mut self, other: &Self) {
        self.0 = self.0.min(other.0);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.0 <= other.0
    }
    #[inline]
    fn join_changed(&mut self, other: &Self) -> bool {
        let before = self.0;
        self.0 = self.0.min(other.0);
        self.0 != before
    }
}

impl Delta for MinCell {
    #[inline]
    fn delta(&self, other: &Self) -> Self {
        if self.0 < other.0 {
            *self
        } else {
            Self(u32::MAX)
        }
    }
}

/// Per-node grow-only counter. Join is elementwise max; the local increment
/// saturates so a lane can never wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GCounter<const N: usize> {
    lanes: [u32; N],
}

impl<const N: usize> GCounter<N> {
    pub const fn new() -> Self {
        Self { lanes: [0; N] }
    }
    pub const fn from_lanes(lanes: [u32; N]) -> Self {
        Self { lanes }
    }
    pub const fn lanes(&self) -> &[u32; N] {
        &self.lanes
    }
    pub const fn get(&self, lane: usize) -> u32 {
        self.lanes[lane]
    }
    /// Local increment of one lane; saturating so the lane never wraps.
    pub fn bump(&mut self, lane: usize, by: u32) {
        self.lanes[lane] = self.lanes[lane].saturating_add(by);
    }
    /// Sum of all lanes, widened to `u64`; saturates only if the true sum
    /// exceeds `u64::MAX` (requires `N >= 2^32` all-max lanes).
    pub fn total(&self) -> u64 {
        self.lanes
            .iter()
            .fold(0u64, |acc, &v| acc.saturating_add(v as u64))
    }
}

impl<const N: usize> Default for GCounter<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> JoinSemilattice for GCounter<N> {
    fn join(&mut self, other: &Self) {
        for (a, b) in self.lanes.iter_mut().zip(other.lanes.iter()) {
            *a = (*a).max(*b);
        }
    }
    fn absorbs(&self, other: &Self) -> bool {
        self.lanes
            .iter()
            .zip(other.lanes.iter())
            .all(|(a, b)| a >= b)
    }
    fn join_changed(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (a, b) in self.lanes.iter_mut().zip(other.lanes.iter()) {
            if *b > *a {
                *a = *b;
                changed = true;
            }
        }
        changed
    }
}

impl<const N: usize> Delta for GCounter<N> {
    fn delta(&self, other: &Self) -> Self {
        let mut out = Self::new();
        for i in 0..N {
            if self.lanes[i] > other.lanes[i] {
                out.lanes[i] = self.lanes[i];
            }
        }
        out
    }
}

/// Positive/negative counter: two [`GCounter`]s joined componentwise. The
/// net value may decrease when a negative lane grows, but the *state* join is
/// still a join-semilattice (the value is a non-monotone readout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PNCounter<const N: usize> {
    pos: GCounter<N>,
    neg: GCounter<N>,
}

impl<const N: usize> PNCounter<N> {
    pub const fn new() -> Self {
        Self {
            pos: GCounter::new(),
            neg: GCounter::new(),
        }
    }
    pub const fn from_parts(pos: GCounter<N>, neg: GCounter<N>) -> Self {
        Self { pos, neg }
    }
    pub const fn parts(&self) -> (&GCounter<N>, &GCounter<N>) {
        (&self.pos, &self.neg)
    }
    /// Local increment of the positive lanes (saturating).
    pub fn inc(&mut self, lane: usize, by: u32) {
        self.pos.bump(lane, by);
    }
    /// Local increment of the negative lanes (saturating).
    pub fn dec(&mut self, lane: usize, by: u32) {
        self.neg.bump(lane, by);
    }
    /// Net value `sum(pos) - sum(neg)`, saturated to `i64`.
    pub fn net(&self) -> i64 {
        let p = self.pos.total().min(i64::MAX as u64) as i64;
        let n = self.neg.total().min(i64::MAX as u64) as i64;
        p.saturating_sub(n)
    }
}

impl<const N: usize> Default for PNCounter<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> JoinSemilattice for PNCounter<N> {
    fn join(&mut self, other: &Self) {
        self.pos.join(&other.pos);
        self.neg.join(&other.neg);
    }
    fn absorbs(&self, other: &Self) -> bool {
        self.pos.absorbs(&other.pos) && self.neg.absorbs(&other.neg)
    }
    fn join_changed(&mut self, other: &Self) -> bool {
        let p = self.pos.join_changed(&other.pos);
        let n = self.neg.join_changed(&other.neg);
        p || n
    }
}

impl<const N: usize> Delta for PNCounter<N> {
    fn delta(&self, other: &Self) -> Self {
        Self {
            pos: self.pos.delta(&other.pos),
            neg: self.neg.delta(&other.neg),
        }
    }
}

/// Bounded quota counter: grants and consumption are both grow-only
/// per-lane counters; `remaining()` saturates at 0. Concurrent consumers that
/// each see the same grant can jointly over-consume, and the joined readout
/// clamps to 0 rather than going negative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuotaCounter<const N: usize> {
    granted: GCounter<N>,
    used: GCounter<N>,
}

impl<const N: usize> QuotaCounter<N> {
    pub const fn new() -> Self {
        Self {
            granted: GCounter::new(),
            used: GCounter::new(),
        }
    }
    pub const fn from_parts(granted: GCounter<N>, used: GCounter<N>) -> Self {
        Self { granted, used }
    }
    pub const fn parts(&self) -> (&GCounter<N>, &GCounter<N>) {
        (&self.granted, &self.used)
    }
    /// Add quota to a grant lane (saturating).
    pub fn grant(&mut self, lane: usize, by: u32) {
        self.granted.bump(lane, by);
    }
    /// Remaining quota, saturating at 0.
    pub fn remaining(&self) -> u64 {
        self.granted.total().saturating_sub(self.used.total())
    }
    /// Consume up to `by` quota on a local used lane; returns what was taken.
    /// Never drives the local remaining below 0.
    pub fn consume(&mut self, lane: usize, by: u32) -> u32 {
        let rem = self.remaining().min(u32::MAX as u64) as u32;
        let take = by.min(rem);
        self.used.bump(lane, take);
        take
    }
}

impl<const N: usize> Default for QuotaCounter<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> JoinSemilattice for QuotaCounter<N> {
    fn join(&mut self, other: &Self) {
        self.granted.join(&other.granted);
        self.used.join(&other.used);
    }
    fn absorbs(&self, other: &Self) -> bool {
        self.granted.absorbs(&other.granted) && self.used.absorbs(&other.used)
    }
    fn join_changed(&mut self, other: &Self) -> bool {
        let g = self.granted.join_changed(&other.granted);
        let u = self.used.join_changed(&other.used);
        g || u
    }
}

impl<const N: usize> Delta for QuotaCounter<N> {
    fn delta(&self, other: &Self) -> Self {
        Self {
            granted: self.granted.delta(&other.granted),
            used: self.used.delta(&other.used),
        }
    }
}

/// Last-writer-wins register ordered by `(epoch, stamp, value)`.
///
/// The key is a lexicographic TOTAL order, so the join is `max` and the
/// semilattice laws hold. `epoch` must come from a source that does not wrap
/// within the mission; `stamp` is an intra-epoch counter that may wrap freely
/// because `epoch` dominates it. Fits 8 B.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LwwCell {
    pub epoch: u16,
    pub stamp: u16,
    pub value: u32,
}

impl LwwCell {
    pub const fn new(epoch: u16, stamp: u16, value: u32) -> Self {
        Self {
            epoch,
            stamp,
            value,
        }
    }
    const fn key(&self) -> (u16, u16, u32) {
        (self.epoch, self.stamp, self.value)
    }
}

impl JoinSemilattice for LwwCell {
    #[inline]
    fn join(&mut self, other: &Self) {
        if other.key() > self.key() {
            *self = *other;
        }
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.key() >= other.key()
    }
    #[inline]
    fn join_changed(&mut self, other: &Self) -> bool {
        if other.key() > self.key() {
            *self = *other;
            true
        } else {
            false
        }
    }
}

impl Delta for LwwCell {
    #[inline]
    fn delta(&self, other: &Self) -> Self {
        if self.key() > other.key() {
            *self
        } else {
            Self::new(0, 0, 0)
        }
    }
}

/// Hybrid logical clock packed into one word: `(millis << 4) | counter`.
///
/// 28 bits of milliseconds (wraps after ~3.1 days) and a 4-bit intra-ms
/// counter (0..=15). Join is numeric max, so a word is also a one-word
/// monotone timestamp cell. `millis` is the caller's monotone physical clock;
/// this type does not read a clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct HlcWord(u32);

impl HlcWord {
    /// Largest representable millisecond value (`2^28 - 1`).
    pub const MAX_MILLIS: u32 = u32::MAX >> 4;
    /// Number of counter bits.
    pub const COUNTER_BITS: u32 = 4;

    /// Pack `(millis & MAX_MILLIS, counter & 0x0F)`; excessive bits are masked.
    pub const fn new(millis: u32, counter: u8) -> Self {
        Self(((millis & Self::MAX_MILLIS) << Self::COUNTER_BITS) | (counter as u32 & 0x0F))
    }
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    pub const fn raw(&self) -> u32 {
        self.0
    }
    pub const fn millis(&self) -> u32 {
        self.0 >> Self::COUNTER_BITS
    }
    pub const fn counter(&self) -> u8 {
        (self.0 & 0x0F) as u8
    }
    /// Advance the logical clock: increment counter, rolling over into the
    /// next millisecond after 15. The millisecond field wraps at `MAX_MILLIS`;
    /// callers own the external monotone millisecond source.
    pub fn tick(&mut self) -> Self {
        let ms = self.millis();
        let c = self.counter();
        if c < 15 {
            *self = Self::new(ms, c + 1);
        } else {
            *self = Self::new(ms.wrapping_add(1) & Self::MAX_MILLIS, 0);
        }
        *self
    }
}

impl JoinSemilattice for HlcWord {
    #[inline]
    fn join(&mut self, other: &Self) {
        self.0 = self.0.max(other.0);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.0 >= other.0
    }
    #[inline]
    fn join_changed(&mut self, other: &Self) -> bool {
        let before = self.0;
        self.0 = self.0.max(other.0);
        self.0 != before
    }
}

impl Delta for HlcWord {
    #[inline]
    fn delta(&self, other: &Self) -> Self {
        if self.0 > other.0 {
            *self
        } else {
            Self(0)
        }
    }
}

/// Monotone enable flag: once enabled, join keeps it enabled. Disabling is not
/// monotone; use an epoch/LWW cell if reset is required. Fits 1 byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flag(bool);

impl Flag {
    pub const fn new(enabled: bool) -> Self {
        Self(enabled)
    }
    pub const fn is_enabled(&self) -> bool {
        self.0
    }
    /// Enable locally; returns true iff this call changed the flag.
    pub fn enable(&mut self) -> bool {
        let changed = !self.0;
        self.0 = true;
        changed
    }
}

impl JoinSemilattice for Flag {
    #[inline]
    fn join(&mut self, other: &Self) {
        self.0 |= other.0;
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.0 >= other.0
    }
    #[inline]
    fn join_changed(&mut self, other: &Self) -> bool {
        let before = self.0;
        self.0 |= other.0;
        self.0 != before
    }
}

impl Delta for Flag {
    #[inline]
    fn delta(&self, other: &Self) -> Self {
        Self(self.0 && !other.0)
    }
}

/// Grow-only set over a fixed bit universe of `64 * N` elements. Join is
/// bitwise OR; there is no removal. Fits `8 * N` bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GSet<const N: usize> {
    words: [u64; N],
}

impl<const N: usize> GSet<N> {
    pub const fn new() -> Self {
        Self { words: [0; N] }
    }
    pub const fn from_words(words: [u64; N]) -> Self {
        Self { words }
    }
    pub const fn words(&self) -> &[u64; N] {
        &self.words
    }
    /// Insert element `idx`; false if out of range or already present.
    pub fn insert(&mut self, idx: usize) -> bool {
        let word = idx / 64;
        if word >= N {
            return false;
        }
        let mask = 1u64 << (idx % 64);
        let changed = self.words[word] & mask == 0;
        self.words[word] |= mask;
        changed
    }
    pub fn contains(&self, idx: usize) -> bool {
        let word = idx / 64;
        word < N && (self.words[word] >> (idx % 64)) & 1 == 1
    }
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&w| w == 0)
    }
}

impl<const N: usize> Default for GSet<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> JoinSemilattice for GSet<N> {
    fn join(&mut self, other: &Self) {
        for (a, b) in self.words.iter_mut().zip(other.words.iter()) {
            *a |= *b;
        }
    }
    fn absorbs(&self, other: &Self) -> bool {
        self.words
            .iter()
            .zip(other.words.iter())
            .all(|(a, b)| a & b == *b)
    }
    fn join_changed(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (a, b) in self.words.iter_mut().zip(other.words.iter()) {
            let merged = *a | *b;
            if merged != *a {
                *a = merged;
                changed = true;
            }
        }
        changed
    }
}

impl<const N: usize> Delta for GSet<N> {
    fn delta(&self, other: &Self) -> Self {
        let mut out = Self::new();
        for i in 0..N {
            out.words[i] = self.words[i] & !other.words[i];
        }
        out
    }
}

/// Two-phase (2P) observed-remove set-lite over a fixed bit universe of
/// `64 * N` elements: `added` and `removed` are both grow-only OR masks, and
/// an element is present iff added and not removed. Removal is one-shot
/// (remove-wins): re-adding a removed element cannot restore it. This is not a
/// full ORSWOT (no per-element dots); it answers the common "delete once"
/// case in two fixed bitsets (`16 * N` bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrSet<const N: usize> {
    added: [u64; N],
    removed: [u64; N],
}

impl<const N: usize> OrSet<N> {
    pub const fn new() -> Self {
        Self {
            added: [0; N],
            removed: [0; N],
        }
    }
    pub const fn from_masks(added: [u64; N], removed: [u64; N]) -> Self {
        Self { added, removed }
    }
    pub const fn masks(&self) -> (&[u64; N], &[u64; N]) {
        (&self.added, &self.removed)
    }
    fn bit(idx: usize) -> Option<(usize, u64)> {
        let word = idx / 64;
        if word >= N {
            None
        } else {
            Some((word, 1u64 << (idx % 64)))
        }
    }
    /// Add an element; false if out of range or the add bit was already set.
    pub fn add(&mut self, idx: usize) -> bool {
        if let Some((word, mask)) = Self::bit(idx) {
            let changed = self.added[word] & mask == 0;
            self.added[word] |= mask;
            changed
        } else {
            false
        }
    }
    /// Tombstone an element; false if out of range or already removed.
    pub fn remove(&mut self, idx: usize) -> bool {
        if let Some((word, mask)) = Self::bit(idx) {
            let changed = self.removed[word] & mask == 0;
            self.added[word] |= mask;
            self.removed[word] |= mask;
            changed
        } else {
            false
        }
    }
    /// Present iff added and not removed.
    pub fn contains(&self, idx: usize) -> bool {
        if let Some((word, mask)) = Self::bit(idx) {
            self.added[word] & mask != 0 && self.removed[word] & mask == 0
        } else {
            false
        }
    }
}

impl<const N: usize> Default for OrSet<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> JoinSemilattice for OrSet<N> {
    fn join(&mut self, other: &Self) {
        for i in 0..N {
            self.added[i] |= other.added[i];
            self.removed[i] |= other.removed[i];
        }
    }
    fn absorbs(&self, other: &Self) -> bool {
        for i in 0..N {
            if self.added[i] & other.added[i] != other.added[i]
                || self.removed[i] & other.removed[i] != other.removed[i]
            {
                return false;
            }
        }
        true
    }
    fn join_changed(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for i in 0..N {
            let a = self.added[i] | other.added[i];
            let r = self.removed[i] | other.removed[i];
            if a != self.added[i] || r != self.removed[i] {
                self.added[i] = a;
                self.removed[i] = r;
                changed = true;
            }
        }
        changed
    }
}

impl<const N: usize> Delta for OrSet<N> {
    fn delta(&self, other: &Self) -> Self {
        let mut out = Self::new();
        for i in 0..N {
            out.added[i] = self.added[i] & !other.added[i];
            out.removed[i] = self.removed[i] & !other.removed[i];
        }
        out
    }
}

/// Multi-value register-lite with a bounded payload: one winning tag plus up
/// to `K` values tied at that tag (canonicalised to the `K` smallest values in
/// ascending order). A higher tag drops all older values; equal tags union
/// values, truncating deterministically to `K` so the join stays associative.
///
/// Equality: while `len == 0` the tag is metadata only, so two empty
/// registers are equal at any tags — an empty register is the lattice bottom
/// and joining one with any other register never changes the state.
#[derive(Clone, Copy, Debug)]
pub struct MvRegister<const K: usize> {
    tag: u32,
    len: u8,
    vals: [u32; K],
}

impl<const K: usize> PartialEq for MvRegister<K> {
    fn eq(&self, other: &Self) -> bool {
        if self.len == 0 || other.len == 0 {
            // Bottom: with no values the recorded tag cannot distinguish.
            return self.len == other.len;
        }
        self.tag == other.tag
            && self.len == other.len
            && self.vals[..self.len as usize] == other.vals[..other.len as usize]
    }
}

impl<const K: usize> Eq for MvRegister<K> {}

impl<const K: usize> MvRegister<K> {
    pub const fn new() -> Self {
        Self {
            tag: 0,
            len: 0,
            vals: [0; K],
        }
    }
    /// Empty register at an explicit tag (tag is only metadata when len == 0).
    pub const fn from_tag(tag: u32) -> Self {
        Self {
            tag,
            len: 0,
            vals: [0; K],
        }
    }
    pub const fn tag(&self) -> u32 {
        self.tag
    }
    pub fn values(&self) -> &[u32] {
        &self.vals[..self.len as usize]
    }
    pub fn len(&self) -> usize {
        self.len as usize
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Write a `(tag, value)` pair. Returns true iff the canonical state
    /// changed. Lower tags are ignored; higher tags replace the state; equal
    /// tags insert into the bounded value set (keeping the `K` smallest).
    pub fn write(&mut self, tag: u32, value: u32) -> bool {
        if K == 0 {
            let changed = self.len != 0 || (self.len == 0 && tag > self.tag);
            self.tag = self.tag.max(tag);
            self.len = 0;
            return changed;
        }
        if self.len == 0 {
            self.tag = tag;
            self.vals[0] = value;
            self.len = 1;
            return true;
        }
        if tag < self.tag {
            return false;
        }
        if tag > self.tag {
            self.tag = tag;
            self.len = 1;
            self.vals[0] = value;
            return true;
        }
        let n = self.len as usize;
        if self.vals[..n].contains(&value) {
            return false;
        }
        if n < K {
            let mut i = n;
            while i > 0 && self.vals[i - 1] > value {
                self.vals[i] = self.vals[i - 1];
                i -= 1;
            }
            self.vals[i] = value;
            self.len += 1;
            true
        } else if value < self.vals[K - 1] {
            let mut i = n - 1;
            while i > 0 && self.vals[i - 1] > value {
                self.vals[i] = self.vals[i - 1];
                i -= 1;
            }
            self.vals[i] = value;
            true
        } else {
            false
        }
    }
}

impl<const K: usize> Default for MvRegister<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const K: usize> JoinSemilattice for MvRegister<K> {
    fn join(&mut self, other: &Self) {
        if other.len == 0 {
            return;
        }
        if self.len == 0 {
            *self = *other;
            return;
        }
        if other.tag > self.tag {
            *self = *other;
            return;
        }
        if other.tag < self.tag {
            return;
        }
        let t = self.tag;
        for &v in &other.vals[..other.len as usize] {
            self.write(t, v);
        }
    }
    fn absorbs(&self, other: &Self) -> bool {
        let mut merged = *self;
        merged.join(other);
        merged == *self
    }
    fn join_changed(&mut self, other: &Self) -> bool {
        let before = *self;
        self.join(other);
        *self != before
    }
}

impl<const K: usize> Delta for MvRegister<K> {
    fn delta(&self, other: &Self) -> Self {
        if self.len == 0 {
            return Self::new();
        }
        if other.len == 0 || self.tag > other.tag {
            return *self;
        }
        if self.tag < other.tag {
            return Self::new();
        }
        let mut out = Self::new();
        for i in 0..self.len as usize {
            let v = self.vals[i];
            if !other.vals[..other.len as usize].contains(&v) {
                out.write(self.tag, v);
            }
        }
        out
    }
}

/// Dirty-join wrapper: tracks whether a cell changed since the last broadcast.
/// The inner cell stays a plain owner cell; `take_dirty` clears the flag.
#[derive(Clone, Debug)]
pub struct Dirty<C> {
    cell: C,
    dirty: bool,
}

impl<C> Dirty<C> {
    pub const fn new(cell: C) -> Self {
        Self { cell, dirty: false }
    }
    pub const fn cell(&self) -> &C {
        &self.cell
    }
    pub fn into_inner(self) -> C {
        self.cell
    }
    /// True when the inner cell changed since construction or the last clear.
    pub const fn dirty(&self) -> bool {
        self.dirty
    }
    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }
    /// Return and clear the dirty flag.
    pub fn take_dirty(&mut self) -> bool {
        let d = self.dirty;
        self.dirty = false;
        d
    }
    /// Mark dirty unconditionally (e.g. after a local `cell_mut` mutation).
    pub fn set_dirty(&mut self) {
        self.dirty = true;
    }
}

impl<C: JoinSemilattice> Dirty<C> {
    /// Join `other` into the wrapped cell; returns whether the cell changed
    /// and latches the dirty flag for a later `take_dirty`.
    pub fn join(&mut self, other: &C) -> bool {
        let changed = self.cell.join_changed(other);
        self.dirty |= changed;
        changed
    }
}

impl<C: Default> Default for Dirty<C> {
    fn default() -> Self {
        Self::new(C::default())
    }
}

// ---------------------------------------------------------- atomic cells
//
// On targets without 32-bit RMW atomics (e.g. thumbv6m / Cortex-M0) the
// `AtomicU32` load/store API still exists, but `fetch_or`/`fetch_max`/
// `fetch_min`/`compare_exchange` do not. RMW joins are therefore gated on
// `target_has_atomic = "32"`; on such targets use the feature-gated
// `CsOr`/`CsMax` critical-section wrappers below.

/// Cross-context OR cell: one word (4 B), one `fetch_or`.
#[derive(Debug, Default)]
pub struct AtomicOr(AtomicU32);

impl AtomicOr {
    pub const fn new(v: u32) -> Self {
        Self(AtomicU32::new(v))
    }
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }
}

#[cfg(target_has_atomic = "32")]
impl AtomicJoinSemilattice for AtomicOr {
    #[inline]
    fn join(&self, other: &Self) {
        self.0.fetch_or(other.get(), Ordering::AcqRel);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.get() & other.get() == other.get()
    }
}

/// Cross-context MAX cell: one word (4 B), one `fetch_max`.
#[derive(Debug, Default)]
pub struct AtomicMax(AtomicU32);

impl AtomicMax {
    pub const fn new(v: u32) -> Self {
        Self(AtomicU32::new(v))
    }
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }
}

#[cfg(target_has_atomic = "32")]
impl AtomicJoinSemilattice for AtomicMax {
    #[inline]
    fn join(&self, other: &Self) {
        self.0.fetch_max(other.get(), Ordering::AcqRel);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.get() >= other.get()
    }
}

/// Cross-context MIN cell: one word (4 B), one `fetch_min`.
#[derive(Debug)]
pub struct AtomicMin(AtomicU32);

impl AtomicMin {
    pub const fn new(v: u32) -> Self {
        Self(AtomicU32::new(v))
    }
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }
}

impl Default for AtomicMin {
    fn default() -> Self {
        Self(AtomicU32::new(u32::MAX))
    }
}

#[cfg(target_has_atomic = "32")]
impl AtomicJoinSemilattice for AtomicMin {
    #[inline]
    fn join(&self, other: &Self) {
        self.0.fetch_min(other.get(), Ordering::AcqRel);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.get() <= other.get()
    }
}

/// Cross-context signed maximum using the unsigned bias trick: store
/// `value as u32 ^ 0x8000_0000`, so `fetch_max` on the biased word orders
/// `i32` values exactly (`i32::MIN -> 0`, `i32::MAX -> u32::MAX`). 4 B.
#[derive(Debug, Default)]
pub struct AtomicMaxI32(AtomicU32);

impl AtomicMaxI32 {
    #[inline]
    const fn bias(v: i32) -> u32 {
        (v as u32) ^ 0x8000_0000
    }
    #[inline]
    const fn unbias(b: u32) -> i32 {
        (b ^ 0x8000_0000) as i32
    }
    pub const fn new(v: i32) -> Self {
        Self(AtomicU32::new(Self::bias(v)))
    }
    pub fn get(&self) -> i32 {
        Self::unbias(self.0.load(Ordering::Acquire))
    }
}

#[cfg(target_has_atomic = "32")]
impl AtomicJoinSemilattice for AtomicMaxI32 {
    #[inline]
    fn join(&self, other: &Self) {
        self.0.fetch_max(Self::bias(other.get()), Ordering::AcqRel);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        self.get() >= other.get()
    }
}

/// Cross-context float maximum using the monotone IEEE-754 bit-key transform:
/// negative values have all bits inverted, non-negative values have the sign
/// bit set; the resulting `u32` is order-isomorphic to `f32` for all non-NaN
/// values (including `-0.0 < +0.0` and infinities). 4 B.
///
/// # NaN policy
///
/// `AtomicMaxF32` does **not** order NaN. IEEE-754 numeric max is undefined
/// for NaN, and this cell does not invent an ordering. [`AtomicMaxF32::key`]
/// maps every `f32`, including NaN, by the same bit transform used for
/// finite values:
///
/// - a positive quiet NaN (`0x7FC0_0000`) keys **above** `+inf`
/// - a negative NaN keys **below** `-inf`
/// - distinct NaN payloads stay distinct keys
///
/// The cell therefore still joins as a total order on `u32` keys, and
/// `get` may return a NaN if a NaN key won. Callers that need numeric max
/// must keep NaN out of the input (sensor pipelines should reject or
/// quarantine NaN before `join`). This contract is pinned by
/// `tests/nan_policy.rs`. The bit-key itself is the 0.2.3 function.
#[derive(Debug, Default)]
pub struct AtomicMaxF32(AtomicU32);

impl AtomicMaxF32 {
    /// Monotone bit key. Not `const fn`: `f32::to_bits`/`from_bits` are only
    /// const-stable since Rust 1.83 and this crate keeps MSRV 1.79.
    #[inline]
    pub fn key(v: f32) -> u32 {
        let bits = v.to_bits();
        if bits & 0x8000_0000 != 0 {
            !bits
        } else {
            bits | 0x8000_0000
        }
    }
    #[inline]
    pub fn from_key(key: u32) -> f32 {
        let bits = if key & 0x8000_0000 != 0 {
            key ^ 0x8000_0000
        } else {
            !key
        };
        f32::from_bits(bits)
    }
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(Self::key(v)))
    }
    pub fn get(&self) -> f32 {
        Self::from_key(self.0.load(Ordering::Acquire))
    }
}

#[cfg(target_has_atomic = "32")]
impl AtomicJoinSemilattice for AtomicMaxF32 {
    #[inline]
    fn join(&self, other: &Self) {
        self.0.fetch_max(Self::key(other.get()), Ordering::AcqRel);
    }
    #[inline]
    fn absorbs(&self, other: &Self) -> bool {
        Self::key(self.get()) >= Self::key(other.get())
    }
}

/// Cross-context grow-only counter: `N` atomic lanes. Lane 0 is the owner's
/// own lane and is updated with a plain load + saturating add + store (single
/// writer per lane, so no CAS loop is needed). Remote lanes are merged with
/// `fetch_max`; `merge_remote` never writes lane 0. Fits `4 * N` bytes.
#[derive(Debug)]
pub struct AtomicGCounter<const N: usize> {
    lanes: [AtomicU32; N],
}

impl<const N: usize> AtomicGCounter<N> {
    pub const fn new() -> Self {
        Self {
            lanes: [const { AtomicU32::new(0) }; N],
        }
    }
    pub fn get(&self, lane: usize) -> u32 {
        self.lanes[lane].load(Ordering::Acquire)
    }
    /// Owner-lane increment (lane 0): single-writer load + saturating add +
    /// store. Do not call concurrently with another writer on lane 0.
    ///
    /// # Single-writer precondition
    ///
    /// Lane 0 has exactly one writer. `bump_owner` is a plain
    /// load + saturating add + store, not a CAS loop and not `fetch_add`.
    /// Two concurrent `bump_owner` callers can lose an increment. Remote
    /// lanes are merged with `fetch_max` and may run concurrently with the
    /// owner and with each other. The type system does not enforce the
    /// owner-lane precondition.
    pub fn bump_owner(&self, by: u32) -> u32 {
        let cur = self.lanes[0].load(Ordering::Relaxed);
        let next = cur.saturating_add(by);
        self.lanes[0].store(next, Ordering::Release);
        next
    }
    /// Total across all lanes (saturating sum in `u64`).
    pub fn total(&self) -> u64 {
        let mut sum = 0u64;
        for lane in &self.lanes {
            sum = sum.saturating_add(lane.load(Ordering::Acquire) as u64);
        }
        sum
    }
}

impl<const N: usize> Default for AtomicGCounter<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_has_atomic = "32")]
impl<const N: usize> AtomicGCounter<N> {
    /// Merge one remote lane with `fetch_max` (no CAS loop). Lane 0 is the
    /// owner's lane and is ignored; returns false if `lane == 0` or out of
    /// range.
    pub fn merge_remote_lane(&self, lane: usize, value: u32) -> bool {
        if lane == 0 || lane >= N {
            return false;
        }
        self.lanes[lane].fetch_max(value, Ordering::AcqRel);
        true
    }
    /// Merge remote lanes from a snapshot; lane 0 is skipped.
    pub fn merge_remote(&self, remote: &[u32; N]) {
        for (i, lane) in self.lanes.iter().enumerate().skip(1) {
            lane.fetch_max(remote[i], Ordering::AcqRel);
        }
    }
}

// ------------------------------------------- critical-section fallbacks

/// Critical-section OR cell (feature `critical-section`): no `fetch_or`, so
/// the read-modify-write runs inside a caller-provided critical section.
///
/// The crate does not depend on the `critical-section` crate. The caller
/// supplies the section as `cs: impl FnOnce(&mut dyn FnMut())`; `join_with`
/// passes a closure that performs the load/OR/store, e.g.
/// `or.join_with(&other, |f| interrupt::free(|| f()))`. This compiles on
/// targets without RMW atomics (thumbv6m) and uses only safe code.
#[cfg(feature = "critical-section")]
#[derive(Debug, Default)]
pub struct CsOr(AtomicU32);

#[cfg(feature = "critical-section")]
impl CsOr {
    pub const fn new(v: u32) -> Self {
        Self(AtomicU32::new(v))
    }
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }
    pub fn absorbs(&self, other: &Self) -> bool {
        self.get() & other.get() == other.get()
    }
    /// Perform the OR inside the caller's critical section.
    pub fn join_with(&self, other: &Self, cs: impl FnOnce(&mut dyn FnMut())) {
        let mut op = || {
            let v = self.get() | other.get();
            self.0.store(v, Ordering::Release);
        };
        cs(&mut op);
    }
}

/// Critical-section MAX cell (feature `critical-section`), same contract as
/// [`CsOr`].
#[cfg(feature = "critical-section")]
#[derive(Debug, Default)]
pub struct CsMax(AtomicU32);

#[cfg(feature = "critical-section")]
impl CsMax {
    pub const fn new(v: u32) -> Self {
        Self(AtomicU32::new(v))
    }
    pub fn get(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }
    pub fn absorbs(&self, other: &Self) -> bool {
        self.get() >= other.get()
    }
    /// Perform the max inside the caller's critical section.
    pub fn join_with(&self, other: &Self, cs: impl FnOnce(&mut dyn FnMut())) {
        let mut op = || {
            let v = self.get().max(other.get());
            self.0.store(v, Ordering::Release);
        };
        cs(&mut op);
    }
}
