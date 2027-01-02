# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Evidence labels used below: `[proved]` read directly in source or a
mathematical consequence; `[measured]` observed by a local run;
`[design]` proposal; `[inferred]` reasoned, not executed;
`[unverified]` not checkable locally.

## 0.3.1 — 2027-01-01

### Fixed

- `SeqSnapshot::publish` and `try_publish` could let a reader accept a torn
  snapshot on ARM. The odd version marker was a release store, which does not
  keep the later word stores behind it. A release fence now follows it.
  `[measured]` on a Jetson (Armv8-A, 8 words, 100,000 publishes a run):
  `host_stress_single_writer_never_tears` failed in 100 of 100 debug runs and
  25 of 100 release runs before, and in 0 of 100 of each after. x86-64 hides
  the fault, and earlier releases were only stress-tested there. Every release
  with `SeqSnapshot` before this one is affected.
- `tests/snapshot.rs` now stresses `try_publish` too.

### Changed

Present-tense unpublished claims
are corrected to publication truth: `bare-lattice` 0.3.0 is live on crates.io.
Historical build-session measurements and dated HTTP 404 records stay.

## [0.3.0] - 2027-01-01

Verification hardening. Wire v2, golden vectors, and cell bit-keys stay
byte-identical to 0.2.3. No public signature is removed.

### Added
- Streaming-decoder mutation campaign (`tests/mutation.rs`) with planted
  golden bit-flips and a seeded corpus mutator. Denominators print.
- `fuzz/` cargo-fuzz target `stream_decode` (excluded from the package).
- `AtomicMaxF32` NaN policy documentation and `tests/nan_policy.rs`.
- Single-writer preconditions expanded on `SeqSnapshot` and
  `AtomicGCounter::bump_owner`.
- Ready-to-apply `ci.yml` with host, MSRV 1.79, thumbv6m, thumbv7em and
  thumbv8m legs.
- `LICENSE-MIT` and `LICENSE-APACHE`. Dual license `MIT OR Apache-2.0`.

### Unchanged
- Wire version 2, `tests/vectors/{valid,invalid}.txt`, CRC, and
  `AtomicMaxF32::key` / `from_key`.

## [0.2.3] - 2026-12-30

### Fixed
- clippy 1.101 drift: needless_range_loop rewrite, behavior-preserving.
  `src/cell.rs` now iterates the value slice and the lane array directly
  (`&other.vals[..other.len as usize]`, `&self.lanes`) instead of indexing
  them with range loops. Frame bytes, snapshots and the pinned golden vectors
  (`tests/vectors/valid.txt`, `tests/vectors/invalid.txt`) are unchanged.

### Changed
- The published manifest is the human `Cargo.toml` again (it had been replaced
  by the cargo-normalized copy); `repository`, `homepage` and
  `documentation` values are unchanged and `.github/` is now excluded from
  the package. No behaviour change beyond the rewrite above.

## [0.2.1] - 2026-12-30

### Changed
- Metadata only: add `repository` (GitHub) and `homepage` (crates.io) links; no code changes.

## [Unreleased]

## [0.2.0] - 2026-12-29

Tester-feedback release (task bl-04; triage in `TRIAGE-TESTER.md` at the
research-area root): 53 ideas triaged, 34 adopted (17 full + 17 partial).
**Breaking: the wire format** (version 1 → 2). The Rust API is otherwise
additive — no 0.1.0 signature removed or renamed.

### Breaking

- **Wire version 2, big-endian** (`FRAME_VERSION = 2`): all multi-byte fields
  are now network-byte-order; header byte 3 carries a cell id (`0` for plain
  `encode`); new kind tags `KIND_MIN..KIND_FLAG` (5..=12). 0.1.0
  little-endian version-1 frames are rejected with
  `DecodeError::BadVersion(1)`. `[proved]` by the frame tests and the golden
  vectors, which were re-verified by an independent Python CRC-16/CCITT-FALSE
  implementation (16/16 match) `[measured]`.
- `Decoded` gained an `id` field (header cell-id byte).
- `AtomicMaxF32::key`/`from_key`/`new` are runtime functions, not `const fn`:
  `f32::to_bits`/`from_bits` are only const-stable since Rust 1.83 and the
  crate keeps MSRV 1.79. (New in 0.2.0, so no 0.1.0 caller is affected.)
- `MvRegister<K>` equality now treats two empty registers as equal at any
  tags (bottom semantics, matching the documented "tag is metadata when
  len == 0"); this was required for the commutativity/delta laws to hold.

### Added

- **Delta extraction + changed flags** (`[proved]` by exhaustive law loops
  `[measured]` 0 violations): `join_changed(&mut self, &Self) -> bool` on both
  join traits (default derived from `absorbs`, exact per-cell overrides), the
  `Delta` trait (`delta(&self, other) -> Self`: Or new bits, Max/Min winner,
  Lww bottom when dominated, counters only-grown lanes) with the law
  `join(b, delta(a,b)) == join(a,b)` checked over 12-value boundary domains
  (1728 triples per family), and `Dirty<C>` (latched changed-since-broadcast
  flag, 8 B over `OrCell`).
- **Router** (`[measured]` 4 tests): const-generic `Table<N>` mapping
  cell-id → typed `Cell` (`Or`, `Max`, `Min`, `Lww`, `GCounter<8>`,
  `PnCounter<4>`, `Quota<4>`, `Hlc`, `GSet<2>`, `OrSet<2>`, `MvRegister<2>`,
  `Flag`), `on_frame(&mut self, &[u8]) -> Result<Changed, DecodeError>` with
  `Unbound { kind, id }` / `BadPayload` diagnostics; zero allocation.
- **New cells** (`[measured]` per-cell law tests): `MinCell`/`AtomicMin`
  (bottom `u32::MAX`), `PNCounter<N>`, `QuotaCounter<N>` (remaining
  saturates at 0), `AtomicGCounter<N>` (owner lane single-writer load +
  saturating add + store, remote lanes `fetch_max`, no CAS loop, no `unsafe`),
  biased `AtomicMaxI32` (`^ 0x8000_0000`) and `AtomicMaxF32` (monotone IEEE
  bit-key; NaN not supported for ordering, documented), `HlcWord`
  (`millis << 4 | counter` in u32, 28-bit ms + 4-bit counter, `tick()`
  rollover), `GSet<N>`, `OrSet<N>` (2P remove-wins), `MvRegister<K>` (bounded
  multi-value register), `Flag` (monotone enable).
- **Conformance vectors** (`[measured]`): `tests/vectors/{valid,invalid}.txt`
  (16 valid + 11 invalid golden frames) compiled into `bare_lattice::cts`
  (`VALID`/`INVALID` + `decode_hex`) so an MPU-side or third-party decoder
  can validate the same wire format without the filesystem.
- **Property tests** (`[measured]` 0 violations): hand-rolled SplitMix64 PRNG,
  fixed seeds, ACI + absorbs + changed-flag + delta laws for all 12 cell
  families (2000 rounds each) and encode∘decode/streaming roundtrips on
  random kinds/ids/payloads.
- **Streaming codec**: `Decoder` byte-at-a-time state machine (incremental
  CRC, error → reset-and-resume), `crc16_update` incremental API, rich
  `DecodeError` enum (`TooShort`/`BadMagic`/`BadVersion`/`PayloadTooLong`/
  `BadLength`/`BadCrc`/`BadPayload`/`Unbound` with offending values).
- **Sink + const-generic encoding**: `encode_into`/`encode_into_with_id`
  into caller-chosen slices, `encode_fixed::<FRAME>` +
  `max_payload_for::<FRAME>()` for sub-64-byte MTUs; single-pass CRC while
  writing.
- **SeqSnapshot upgrades**: ordering audit in rustdoc, `try_publish`
  (CAS-claimed odd version → `PublishError::Busy`, gated
  `target_has_atomic = "32"`), `read_into`, `sequence()` +
  `has_changed(since)`.
- **Features (default-off, zero dependencies)**: `crc-nibble` (32 B const
  nibble table; measured x86-64: bitwise 1.79 ns/B vs nibble 3.24 ns/B — the
  tester's ~4x claim did not reproduce on this host), `critical-section`
  (`CsOr`/`CsMax` caller-closure fallbacks for targets without RMW atomics).
- **Custom-kind namespace**: `KIND_CUSTOM_MIN/MAX` (0x80..=0xFF),
  `is_custom_kind`, header cell-id byte.

### Changed

- RMW atomic joins are gated on `target_has_atomic = "32"`: on thumbv6m
  (no `target_has_atomic` cfgs `[measured]` via `rustc --print cfg`) the
  `fetch_*` joins are absent at compile time while load/store atomics remain;
  use feature `critical-section` there. `[measured]` `cargo check --target
  thumbv6m-none-eabi` passes (default and feature).
- CRC layers documented: CAN hardware CRC is link-level; the in-frame
  CRC-16 is an end-to-end application-layer check across gateways/bridges,
  not a security mechanism.

### Known limits

- No hardware WCET; no ARMv6-M hardware run (critical-section fallback is
  compile/link-tested only). `[unverified]`
- No Kani, loom, cargo-fuzz, miri or CI matrix yet; torn-freedom evidence
  remains the 0.1.0 model + host stress. `[unverified]`
- MSRV 1.79 declared and clippy-MSRV-lint-clean, not exercised on a 1.79
  toolchain. `[unverified]`
- Single-writer preconditions (`SeqSnapshot`, `AtomicGCounter` owner lane)
  documented, not type-enforced. `[design]`

## [0.1.0] - 2026-12-29

Initial publication-ready release of the D1 MVP: a `#![no_std]`,
zero-dependency, `#![forbid(unsafe_code)]` CRDT kernel for hybrid MCU/MPU
boards.

### Added

- **Owner-context join cells** (`[proved]` by implementation, `[measured]` on
  a finite boundary domain): `OrCell`, `MaxCell`, `LwwCell` (lexicographic
  total order on `(epoch, stamp, value)`), and `GCounter[N]` (elementwise
  max, saturating `bump`, widened `total`), implementing
  `JoinSemilattice` with `join` and `absorbs`.
- **Cross-context atomic cells** (`[proved]` by implementation): `AtomicOr`
  (`fetch_or`) and `AtomicMax` (`fetch_max`), one aligned `AtomicU32`
  each, implementing `AtomicJoinSemilattice`.
- **CAN-FD frame codec** (`[proved]` checks, `[measured]` tests):
  `MAX_FRAME = 64`, `HEADER_LEN = 8`, `TRAILER_LEN = 2`,
  `MAX_PAYLOAD = 54`, kind tags `KIND_OR`..`KIND_LWW`, magic `0xB1`,
  version `1`, bitwise CRC-16/CCITT-FALSE via `crc16_ccitt`, and
  `encode` / `decode` with exact-length and integrity checks.
- **Tear-free snapshot** (`[proved]` in source, `[measured]` in model and
  host stress): `SeqSnapshot[WORDS]`, a bounded-retry atomic-word seqlock
  with single-writer precondition; `read(tries)` returns all-old, all-new,
  or `None`, never a torn mix.
- **Compile-time footprint assertions** (`[measured]`): `size_of` and frame
  layout constants checked in `src/lib.rs` and tests.
- **Tests** (`[measured]`): 19 integration tests plus 2 doctests; law loops
  over 12-value boundary domains (1728 triples each for `OrCell`, `MaxCell`,
  `LwwCell`; 216 for `GCounter[2]`) with 0 violations; frame rejection of
  896 bit flips, 112 truncations, 8 trailing-byte, 7 wrong magic/version, and
  4 length-mismatch cases; snapshot deterministic interleaving model
  (L=4/span=8: 495 interleavings, 0 accepted torn) and host stress over
  100,000 publishes (0 tears observed).
- **Cross-target build** (`[measured]`): `thumbv8m.main-none-eabihf` release
  build succeeds with no allocator symbols; `AtomicOr::join` and
  `AtomicMax::join` lower to the `ldaex`/`stlex` exclusive loop in emitted
  assembly.
- **Package metadata**: description, `documentation`, `readme`, MIT
  `license`, keywords, categories, and publishable manifest
  (`publish = false` removed).

### Known limits

- **No hardware WCET measured** (`[unverified]`): the board was detached; no
  cycles were measured and emitted-assembly instruction counts are not timing.
  Target thresholds remain `[design]` / `[unverified]`.
- **Single-writer precondition on `SeqSnapshot`** (`[design]`): documented,
  not enforced by the type system; two concurrent `publish` callers break
  the odd/even invariant.
- **Torn-snapshot evidence is model + host stress** (`[measured]`): the
  deterministic interleaving model fixes writer progress and a single total
  order; the x86-64 thread stress is supplementary and not a proof for the
  target memory model.
- **Atomic joins cover single words only** (`[design]`): `LwwCell` and
  `GCounter` have no cross-context atomic join; single-copy atomicity of
  aligned 32-bit accesses on Armv8-M is an architecture premise, not tested
  on hardware (`[unverified]` on target).
- **Finite law domains** (`[measured]`): laws are exhaustively checked on the
  12-value boundary domain (6 for `GCounter[2]`), not all 2^32 values; the
  algebraic laws hold by construction (`[proved]`).
- **Version ABA** (`[inferred]`): the wrapping `u32` snapshot version leaves
  a theoretical 2^32-increment ABA inside one read window; not exercised.
- **No real consumer bridge** (`[unverified]`): no adapter to the target
  system (`csfl-sync` boundary) was built or compiled.

