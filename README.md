# bare-lattice

A `#![no_std]`, zero-heap, zero-dependency CRDT kernel for hybrid MCU/MPU
boards: single-word join cells with delta extraction, a fixed-capacity cell
router, a big-endian 64-byte CAN-FD frame codec with conformance vectors, and
a tear-free atomic-word seqlock snapshot. The library is
`#![forbid(unsafe_code)]` and has **no dependencies** in any configuration
(two opt-in features add code, never crates).

## Overview

- **Owner cells** join with `&mut self` and ordinary single-word operations
  (bitwise OR, max, min, lexicographic last-writer-wins, elementwise-max
  counters, bounded sets, a bounded multi-value register). Every join is
  idempotent, commutative and associative; `join_changed` reports whether a
  join changed the cell and `Delta::delta` extracts only the part a peer
  lacks, so a sync layer can send join differences instead of full state.
- **Cross-context cells** are fixed arrays of `AtomicU32` joined with hardware
  read-modify-write operations (`fetch_or`, `fetch_max`, `fetch_min`) without
  locks or `unsafe`. `AtomicGCounter` gives the owner lane a single-writer
  load+add+store and remote lanes `fetch_max` — no CAS loop.
- **Router**: `Table<N>` binds cell ids to typed cells and `on_frame` decodes,
  dispatches and joins a wire frame in one zero-allocation call, returning
  whether the cell changed.
- **Wire framing**: one frame fits one CAN-FD payload — 8-byte header (magic,
  wire version 2, kind, cell id, big-endian epoch, payload length), up to 54
  payload bytes, 2-byte CRC-16/CCITT-FALSE trailer. All multi-byte fields are
  big-endian. Golden conformance vectors ship in `tests/vectors/` and are
  compiled into the `cts` module for third-party/MPU-side validation.
- **Snapshots**: `SeqSnapshot<WORDS>` publishes and reads a fixed array of
  atomic words through a bounded-retry seqlock: accepted reads are all-old or
  all-new, never torn. Single writer required.

## API at a glance

| Item | Size | Purpose |
|---|---|---|
| `JoinSemilattice` | — | Owner merge trait: `join`, `absorbs`, `join_changed` |
| `AtomicJoinSemilattice` | — | Cross-context merge trait (same three) |
| `Delta` | — | `delta(&self, other) -> Self`: what the peer lacks |
| `OrCell` | 4 B | Bit flags (bitwise OR) |
| `MaxCell` / `MinCell` | 4 B | Monotone max / min (min bottom: `u32::MAX`) |
| `LwwCell` | 8 B | Last writer wins on `(epoch, stamp, value)` |
| `HlcWord` | 4 B | Hybrid logical clock: `(millis << 4) \| counter` |
| `Flag` | 1 B | Monotone enable flag |
| `GCounter[N]` | 4·N B | Per-node grow-only counter (saturating `bump`) |
| `PNCounter[N]` | 8·N B | Positive/negative counter pair |
| `QuotaCounter[N]` | 8·N B | Grant/consume quota; `remaining()` saturates at 0 |
| `GSet[N]` | 8·N B | Grow-only bit set |
| `OrSet[N]` | 16·N B | Two-phase (2P) remove-wins set |
| `MvRegister[K]` | 8 + 4·K B | Bounded multi-value register (winning tag + K values) |
| `AtomicOr` / `AtomicMax` / `AtomicMin` | 4 B | Cross-context OR / max / min (`fetch_or`/`fetch_max`/`fetch_min`) |
| `AtomicMaxI32` / `AtomicMaxF32` | 4 B | Signed / float max via bias / bit-key tricks |
| `AtomicGCounter[N]` | 4·N B | Owner-lane add + remote-lane `fetch_max` |
| `CsOr` / `CsMax` | 4 B | `critical-section` feature: caller-closure fallback (no RMW needed) |
| `Dirty<C>` | cell + 4 B | Latched changed-since-broadcast flag |
| `Table<N>` / `Cell` / `Changed` | 24·N B + | Fixed-capacity id → cell router; `on_frame -> Result<Changed, DecodeError>` |
| `encode` / `encode_into` / `encode_fixed::<FRAME>` | — | Frame codec into caller buffers; single-pass CRC |
| `decode` / `decode_checked` / `Decoder` | — | Whole-frame and byte-at-a-time streaming decode |
| `DecodeError` | — | Rich errors: bad magic/version/length/CRC/payload, unbound id |
| `crc16_ccitt` / `crc16_update` | — | CRC-16/CCITT-FALSE (check value `0x29B1`), incremental |
| `cts::{VALID, INVALID, decode_hex}` | — | Compiled golden conformance vectors |
| `SeqSnapshot[WORDS]` | 4 + 4·WORDS B | Tear-free multi-word snapshot: `publish`, `try_publish`, `read`, `read_into`, `sequence`, `has_changed` |

All mutable state is a single 32-bit atom or a fixed-size array; there is no
allocator and no dependency. Sizes are pinned by compile-time `size_of`
assertions in the crate root.

## Quick start

```rust
use bare_lattice::*;

// Owner context: plain cells, exclusive access.
let mut flags = OrCell::new(0b0001);
flags.join(&OrCell::new(0b0100));
assert_eq!(flags.get(), 0b0101);
assert!(flags.absorbs(&OrCell::new(0b0001))); // idempotent re-merge

// Delta: send only what the peer lacks.
let delta = flags.delta(&OrCell::new(0b0001));
assert_eq!(delta.get(), 0b0100);

// Cross context: one 32-bit word, hardware-atomic join, no unsafe.
let shared = AtomicMax::new(7);
shared.join(&AtomicMax::new(12));
assert_eq!(shared.get(), 12);

// Wire: fits one CAN-FD payload; version 2 is big-endian.
let mut frame = [0u8; MAX_FRAME];
let n = encode(KIND_OR, 3, &[0xAA, 0x55], &mut frame).unwrap();
let d = decode_checked(&frame[..n]).unwrap();
assert_eq!((d.kind, d.id, d.epoch, d.payload), (KIND_OR, 0, 3, &[0xAAu8, 0x55][..]));

// Router: fixed table, id -> cell, zero allocation.
let mut table = Table::<4>::new();
assert!(table.bind(1, Cell::Or(OrCell::new(0))));
let n = Cell::Or(OrCell::new(0b0101)).encode_into(1, 9, &mut frame).unwrap();
assert_eq!(table.on_frame(&frame[..n]).unwrap(), Changed(true));
assert_eq!(table.on_frame(&frame[..n]).unwrap(), Changed(false)); // idempotent

// Snapshot: bounded retries; None on instability, never torn.
let snap = SeqSnapshot::<4>::new();
snap.publish(&[1, 2, 3, 4]);
assert_eq!(snap.read(4), Some([1, 2, 3, 4]));
```

## Wire format (version 2)

All multi-byte fields are **big-endian** (network byte order):

| offset | len | field |
|---|---|---|
| 0 | 1 | magic `0xB1` |
| 1 | 1 | wire version `2` |
| 2 | 1 | kind (built-ins `1..=12`; custom `0x80..=0xFF`) |
| 3 | 1 | cell id (`0` for plain `encode`) |
| 4 | 2 | epoch (`u16`) |
| 6 | 1 | payload length (0..=54) |
| 7 | 1 | reserved (0) |
| 8 | n | payload |
| 8+n | 2 | CRC-16/CCITT-FALSE over header+payload |

Version-1 (0.1.0, little-endian) frames are rejected with
`DecodeError::BadVersion(1)`. The in-frame CRC is an **end-to-end
application-layer** check: CAN hardware already CRCs the link, but this CRC
survives gateways, bridges and MCU↔MPU handoffs that regenerate link CRCs.
It detects accidents, not attackers. `FRAME_VERSION` is a semver surface:
bump rules live in the rustdoc and CHANGELOG.

## Features (all default-off, none add dependencies)

| Feature | Effect |
|---|---|
| `crc-nibble` | 32-byte `const` CRC nibble table instead of the bitwise loop. Measured on x86-64 (release, rustc 1.99.1): bitwise 1.79 ns/B vs nibble 3.24 ns/B — the table did **not** win on this host; evaluate on your target. |
| `critical-section` | `CsOr`/`CsMax`: joins run inside a caller-provided critical-section closure (`join_with(&other, \|op\| ...)`, e.g. wire `interrupt::free`). For targets without 32-bit RMW atomics. |

## Target matrix

- **Armv8-M mainline (Cortex-M33/M55/M85, `thumbv8m.main-none-eabihf`)**:
  full support. Release build passes; `fetch_or`/`fetch_max`/`fetch_min`
  lower to `ldaex`/`stlex` exclusive loops (verified in emitted assembly).
- **Armv7E-M (Cortex-M4/M7, `thumbv7em-none-eabihf`)**: 32-bit RMW atomics
  are present; release build is a CI leg. No hardware run yet.
- **Armv6-M (Cortex-M0/M0+, `thumbv6m-none-eabi`)**: no 32-bit RMW atomics —
  the `fetch_*` joins are absent at compile time (`target_has_atomic`
  gating), load/store atomics remain. Use feature `critical-section`
  (`CsOr`/`CsMax`). `cargo check` passes; no hardware run yet.
- **Host (x86-64/aarch64)**: full support; all tests run here.

MSRV: **1.79** (declared; `AtomicMaxF32::key`/`from_key` stay runtime fns to
keep it — const `f32::to_bits` needs 1.83).

## Conventions and honest limits

- **No heap, no `std`, no `unsafe`.** `#![no_std]` +
  `#![forbid(unsafe_code)]` at the crate root; zero dependencies in every
  configuration.
- **Single-writer preconditions** are documented, not type-enforced:
  `SeqSnapshot::publish`/`try_publish` and `AtomicGCounter::bump_owner`.
  One writer owns `publish`. Two concurrent publishers can both observe
  the same even version and break the odd/even invariant; `read` can then
  accept a torn mix. `try_publish` rejects an already-odd version and a
  lost CAS; it is not multi-writer support. `bump_owner` is load + add +
  store on lane 0; a second concurrent owner loses increments. Remote
  `fetch_max` lanes may run concurrently. Exclusion is the caller's job
  (interrupt mask, critical section, or one owner task).
- **Atomic joins cover 32-bit words only.** Multi-word handoff goes through
  `SeqSnapshot` over raw words; there is no generic `SnapshotCell<T>` — a
  seqlock owning a non-atomic `T` would need `unsafe`, which this crate
  forbids.
- **`AtomicMaxF32` does not order NaN.** IEEE numeric max is undefined for
  NaN, and this cell does not invent one. The bit-key maps a positive
  quiet NaN above `+inf` and a negative NaN below `-inf`, so a NaN can win
  a join and `get` can return NaN. Keep NaN out of sensor data. The
  contract is pinned in `tests/nan_policy.rs`; the bit-key is unchanged
  from 0.2.3.
- **Finite law domains.** Semilattice/delta/changed laws are checked
  exhaustively over 12-value boundary domains (1728 triples per family) and
  by seeded property tests (2000 rounds per family), not all 2^32 values;
  the algebraic laws hold by construction.
- **No hardware WCET, no Kani.** Thumb builds are compile/check only. The
  `critical-section` fallback is compile/link-tested only. Torn-snapshot
  evidence is the deterministic interleaving model plus host stress.
  0.3.0 adds a streaming-decoder mutation campaign, a `fuzz/` cargo-fuzz
  target, miri on the core tests, and a ready-to-apply `ci.yml` with
  thumbv6m / thumbv7em / thumbv8m legs. Measured denominators live in
  `RESULTS.md`.

Design notes and measurement records live off-repo (in the research area that
produced this crate); this README is self-contained for users of the crate.

## License

MIT OR Apache-2.0 — see [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).
