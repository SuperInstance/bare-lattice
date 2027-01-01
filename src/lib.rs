//! # bare-lattice
//!
//! A zero-heap, `#![no_std]` CRDT kernel for hybrid MCU/MPU boards:
//! single-word join cells, a <= 64-byte CAN-FD frame codec, a fixed-capacity
//! cell router, and an atomic-word seqlock snapshot for multi-word state.
//!
//! Design boundaries (see `DESIGN.md` in this research area):
//!
//! - **Owner cells** (`OrCell`, `MaxCell`, `MinCell`, `LwwCell`, `GCounter`,
//!   `PNCounter`, `QuotaCounter`, `HlcWord`, `Flag`, `GSet`, `OrSet`,
//!   `MvRegister`) join through `JoinSemilattice` with `&mut self`; every join
//!   is idempotent, commutative and associative, so merge order does not
//!   matter. `join_changed` reports whether a join changed the cell and
//!   `Delta::delta` extracts only the part the peer lacks.
//! - **Cross-context cells** (`AtomicOr`, `AtomicMax`, `AtomicMin`,
//!   `AtomicMaxI32`, `AtomicMaxF32`, `AtomicGCounter`) are fixed arrays of
//!   `AtomicU32` joined with `fetch_or` / `fetch_max` / `fetch_min` (or a
//!   single-writer load+add+store for the owner lane of `AtomicGCounter`); no
//!   `unsafe`, no lock, no CAS loop. On targets without 32-bit RMW atomics
//!   (thumbv6m) the RMW joins are absent; enable feature `critical-section`
//!   for the caller-synchronised `CsOr` / `CsMax` fallback.
//! - **Wire** (`encode` / `decode` / `Decoder`): one frame fits a 64-byte
//!   CAN-FD payload: 8-byte header, up to 54 payload bytes, CRC-16 trailer.
//!   All multi-byte fields are big-endian (wire version 2).
//! - **Router** (`Table<N>` / `Cell` / `on_frame`): fixed-capacity id -> cell
//!   dispatch with decoded cell payloads; zero allocation.
//! - **Snapshot** (`SeqSnapshot`): a bounded-retry seqlock over atomic words;
//!   readers observe all-old, all-new, or `None` (never a torn snapshot). It
//!   requires a single writer.
//!
//! The crate is `#![no_std]`, has zero dependencies by default, and forbids
//! `unsafe`.
//!
//! ```
//! use bare_lattice::*;
//!
//! // Owner context: plain cells, exclusive access.
//! let mut flags = OrCell::new(0b0001);
//! flags.join(&OrCell::new(0b0100));
//! assert_eq!(flags.get(), 0b0101);
//! assert!(flags.absorbs(&OrCell::new(0b0001))); // idempotent re-merge
//!
//! // Cross context: one 32-bit word, hardware-atomic join, no unsafe.
//! let shared = AtomicMax::new(7);
//! shared.join(&AtomicMax::new(12));
//! assert_eq!(shared.get(), 12);
//!
//! // Wire: fits one CAN-FD payload; version 2 is big-endian.
//! let mut frame = [0u8; MAX_FRAME];
//! let n = encode(KIND_OR, 3, &[0xAA, 0x55], &mut frame).unwrap();
//! assert!(n <= MAX_FRAME);
//! let d = decode_checked(&frame[..n]).unwrap();
//! assert_eq!((d.kind, d.epoch, d.payload), (KIND_OR, 3, &[0xAAu8, 0x55][..]));
//! assert_eq!(d.id, 0);
//!
//! // Delta: only the bits the peer lacks, and a changed flag.
//! let mut a = OrCell::new(0b0100);
//! let mut b = OrCell::new(0b0001);
//! let delta = a.delta(&b);
//! assert_eq!(delta.get(), 0b0100);
//! assert!(b.join_changed(&delta));
//! assert_eq!(b.get(), 0b0101); // join(b, delta(a,b)) == join(a, b)
//! assert!(!b.join_changed(&OrCell::new(0b0101)));
//!
//! // Router: fixed table, id -> cell, zero allocation.
//! let mut table = Table::<4>::new();
//! assert!(table.bind(1, Cell::Or(OrCell::new(0))));
//! let mut f = [0u8; MAX_FRAME];
//! let n = Cell::Or(OrCell::new(0b0101)).encode_into(1, 9, &mut f).unwrap();
//! assert_eq!(table.on_frame(&f[..n]).unwrap(), Changed(true));
//! assert_eq!(table.on_frame(&f[..n]).unwrap(), Changed(false));
//!
//! // Snapshot: bounded retries; None on instability, never torn.
//! let snap = SeqSnapshot::<4>::new();
//! snap.publish(&[1, 2, 3, 4]);
//! assert_eq!(snap.read(4), Some([1, 2, 3, 4]));
//! ```
//!
//! `LwwCell` is ordered by the lexicographic total order
//! `(epoch, stamp, value)`; `GCounter` merges by elementwise maximum:
//!
//! ```
//! use bare_lattice::*;
//!
//! let mut lww = LwwCell::new(1, 0, 10);
//! lww.join(&LwwCell::new(1, 5, 20)); // same epoch, higher stamp wins
//! assert_eq!((lww.epoch, lww.stamp, lww.value), (1, 5, 20));
//! lww.join(&LwwCell::new(0, 9, 99)); // lower epoch loses
//! assert_eq!((lww.epoch, lww.stamp, lww.value), (1, 5, 20));
//!
//! let mut g = GCounter::<2>::new();
//! g.bump(0, 3);
//! let mut h = GCounter::<2>::new();
//! h.bump(1, 7);
//! g.join(&h);
//! assert_eq!((g.get(0), g.get(1), g.total()), (3, 7, 10));
//! ```
//!
//! # Wire version history
//!
//! `FRAME_VERSION` is `2` in 0.2.0: the wire is big-endian and header byte 3
//! carries a cell id (`0` for plain `encode`). 0.1.0 frames (version 1,
//! little-endian) are rejected with [`DecodeError::BadVersion`].

#![no_std]
#![forbid(unsafe_code)]

mod cell;
pub mod cts;
mod frame;
mod router;
mod snapshot;

pub use cell::{
    AtomicGCounter, AtomicJoinSemilattice, AtomicMax, AtomicMaxF32, AtomicMaxI32, AtomicMin,
    AtomicOr, Delta, Dirty, Flag, GCounter, GSet, HlcWord, JoinSemilattice, LwwCell, MaxCell,
    MinCell, MvRegister, OrCell, OrSet, PNCounter, QuotaCounter,
};
#[cfg(feature = "critical-section")]
pub use cell::{CsMax, CsOr};
#[cfg(feature = "crc-nibble")]
pub use frame::CRC16_NIBBLE_TABLE;
pub use frame::{
    crc16_ccitt, crc16_update, decode, decode_checked, encode, encode_fixed, encode_into,
    encode_into_with_id, encode_with_id, is_custom_kind, max_payload_for, DecodeError, Decoded,
    Decoder, FRAME_MAGIC, FRAME_VERSION, HEADER_LEN, KIND_CUSTOM_MAX, KIND_CUSTOM_MIN, KIND_FLAG,
    KIND_GCOUNTER, KIND_GSET, KIND_HLC, KIND_LWW, KIND_MAX, KIND_MIN, KIND_MVREG, KIND_OR,
    KIND_ORSET, KIND_PNCOUNTER, KIND_QUOTA, MAX_FRAME, MAX_PAYLOAD, TRAILER_LEN,
};
pub use router::{Cell, Changed, Slot, Table};
pub use snapshot::{PublishError, SeqSnapshot};

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

// Compile-time footprint and frame checks (DESIGN.md §6 SRAM table + 0.2 cells).
const _: () = {
    assert!(core::mem::size_of::<OrCell>() == 4);
    assert!(core::mem::size_of::<MaxCell>() == 4);
    assert!(core::mem::size_of::<MinCell>() == 4);
    assert!(core::mem::size_of::<HlcWord>() == 4);
    assert!(core::mem::size_of::<Flag>() == 1);
    assert!(core::mem::size_of::<AtomicOr>() == 4);
    assert!(core::mem::size_of::<AtomicMax>() == 4);
    assert!(core::mem::size_of::<AtomicMin>() == 4);
    assert!(core::mem::size_of::<AtomicMaxI32>() == 4);
    assert!(core::mem::size_of::<AtomicMaxF32>() == 4);
    assert!(core::mem::size_of::<AtomicGCounter<4>>() == 16);
    assert!(core::mem::size_of::<LwwCell>() == 8);
    assert!(core::mem::size_of::<GCounter<8>>() == 32);
    assert!(core::mem::size_of::<PNCounter<2>>() == 16);
    assert!(core::mem::size_of::<QuotaCounter<2>>() == 16);
    assert!(core::mem::size_of::<GSet<2>>() == 16);
    assert!(core::mem::size_of::<OrSet<2>>() == 32);
    assert!(core::mem::size_of::<MvRegister<2>>() == 16);
    assert!(core::mem::size_of::<Dirty<OrCell>>() == 8);
    assert!(core::mem::size_of::<SeqSnapshot<8>>() == 36);
    assert!(core::mem::size_of::<SeqSnapshot<4>>() == 20);
    assert!(MAX_FRAME == 64);
    assert!(MAX_PAYLOAD == 54);
    assert!(MAX_FRAME == HEADER_LEN + MAX_PAYLOAD + TRAILER_LEN);
};
