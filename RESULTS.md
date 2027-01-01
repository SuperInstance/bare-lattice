# RESULTS — bare-lattice prototype

## 0.3.0 — verification hardening

**Date:** 2027-01-01 UTC. **Scope:** `breakthroughs/rnd/bare-lattice` in
worktree `/home/proart/tmp/wt-grok9-bare` on branch
`grok/grok9-bare-refine-20270101`. Baseline is the published
bare-lattice 0.2.3 tarball. `publish = false` at that session. Not published in that session. Subsequently published on crates.io (max 0.3.0 at this prose correction).

PRE-REGISTRATION.md sha256
`d488fc634487e985b81f8d8f5661485a577613283ac8ad9d3cd053cb7948d2b5`
(frozen before the first 0.3.0 test; unchanged after the run).

A first freeze at 2027-01-01T02:16:10Z (sha256
`65646d3df9ebbc2aa238dc45d3696e3521296494bcc044a92a3ae22e1eacbe4f`)
stated the streaming law as `decode_checked` on the whole input. That
wording is ill-posed for a byte-at-a-time decoder. The law was corrected
once, still before any crate test. Denominators 3200 and 8000 stayed.

### What 0.3.0 adds `[measured]`

- Streaming-decoder mutation campaign in `tests/mutation.rs`.
- `fuzz/` cargo-fuzz target `stream_decode` (excluded from the package).
- `AtomicMaxF32` NaN policy rustdoc and `tests/nan_policy.rs`.
- Single-writer preconditions expanded on `SeqSnapshot::publish` /
  `try_publish` and `AtomicGCounter::bump_owner`. Signatures unchanged.
- Ready-to-apply `ci.yml` and `.github/workflows/ci.yml`: host
  test/clippy/fmt, MSRV 1.79, `thumbv6m-none-eabi` check,
  `thumbv7em-none-eabihf` build, `thumbv8m.main-none-eabihf` build.
  `dtolnay/rust-toolchain@stable` stays unpinned. Host and MSRV jobs
  also run doctests, because `cargo test --all-targets` skips them.
- `LICENSE-MIT` and `LICENSE-APACHE`. Dual license `MIT OR Apache-2.0`.
- README compiled as a doctest.

Wire v2, golden vectors, `src/frame.rs`, `src/cts.rs`, and
`AtomicMaxF32::key` / `from_key` stayed byte-identical to 0.2.3.

Golden hashes, unchanged:

- `tests/vectors/valid.txt`
  `1a34ed9cfa899828ae2f8efa412fab3f5011fa95de0019772c03f3291a8f53dc`
- `tests/vectors/invalid.txt`
  `bffcf979d1923c9ff83c72422e14b3d41557e130c9db071c6a5c5d6d46e8b874`
- `src/frame.rs`
  `bf74f85625276f02d066f7474e1a5f907e400cd87bbda316c3ef1b0d9ace18d8`
- `src/cts.rs`
  `de0ae46cf6e80f31967665f1c9c56a9f1b8e0e5533cb4b3341c45be4cfe98971`

### Gates `[measured]`

| Gate | Result |
|---|---|
| `cargo test --locked` stable 1.99.1 | **PASS** — 59 integration + 3 doctests |
| `cargo test --locked --all-features` stable | **PASS** — 61 integration + 3 doctests |
| `cargo test --locked --features crc-nibble` | **PASS** — 59 + 3 |
| `cargo test --locked --features critical-section` | **PASS** — 61 + 3 |
| `cargo +1.79.0 test --locked` | **PASS** — same counts; lock v4 readable |
| `cargo +1.79.0 test --locked --all-features` | **PASS** |
| `cargo +1.101.0 clippy --all-targets --locked -- -D warnings` | **PASS** (default and all features) |
| `cargo +1.101.0 fmt --check` | **PASS** |
| `cargo check --target thumbv6m-none-eabi` | **PASS** (default and `critical-section`) |
| `cargo build --release --target thumbv7em-none-eabihf` | **PASS** |
| `cargo build --release --target thumbv8m.main-none-eabihf` | **PASS** |
| `cargo publish` | **not run** |

Default split: cts 5, frame 14, laws 24, property 3, router 4, snapshot 5,
mutation 3, nan_policy 1, plus 2 lib doctests and 1 README doctest.
`--features critical-section` adds the 2 cs tests.

The lock-aside procedure was pre-registered and not used. Cargo 1.79
read lockfile version 4.

Clippy 1.101 first failed on `tests/mutation.rs` `type_complexity`. The
repair is a `FrameView` alias. Decoder behaviour did not change. Mutation
denominators re-fired identically after the alias.

### Frozen 0.2.3 suite `[measured]`

K-SUITE: original default tests re-fired **57/57** (55 integration + 2
lib doctests). `--features critical-section` original **59/59**.

Existing denominators re-fired:

- 896 single-bit flips on sample lengths 0/1/17/54, 0 accepted
- 112 truncation cuts, 0 accepted
- 8 trailing-byte cases, 0 accepted
- property: 24000 law rounds, 0 violations; wire 3000 frames / 12000
  flips rejected
- snapshot model: `interleavings=495 torn_interleavings=346 accepted=3
  accepted_torn=0 refused=492`
- host stress: 100000 publishes, 0 tears. One stable run printed
  `host_stress accepted=2264 refused=12947`. Accepted/refused counts
  vary; the no-tear assertion is the frozen check.

### Mutation campaign K-MUT-1 `[measured]`

```
planted_flips=3200 caught=3200 caught/planted=3200/3200 law_violations/planted=0/3200 slice_rejected/planted=3200/3200
seeded_rounds=8000 law_violations/rounds=0/8000
invalid_goldens rejected/total=11/11
```

SplitMix64 seed `0x0D3C_0DE2_2026_0101`. Pass required caught/planted
3200/3200 and law_violations 0/3200 and 0/8000. Kills not triggered.
PRE-REGISTRATION was not retuned.

### cargo-fuzz K-FUZZ `[measured]`

`cargo +nightly fuzz run stream_decode -- -max_total_time=45` on
nightly 1.103.0-nightly, cargo-fuzz 0.13.2:

```
Done 1711826 runs in 46 second(s)
stat::number_of_executed_units: 1711826
fuzz_run=0
```

Coverage 164, features 577, corpus 110 units at DONE. Crash artifacts
**0/1** campaign (artifacts directory empty). Seed corpus started at
16 named golden frames. libFuzzer then wrote 106 hashed coverage units;
those units stay local. The 16 named seeds are the committed corpus.

`libfuzzer-sys 0.4.13` is fuzz-only. The library stays zero third-party
deps. `fuzz/` is excluded from the package.

### NaN contract K-NAN `[measured]`

`nan_contract checks=4/4`. Canonical quiet NaN `0x7FC0_0000` keys above
`+inf`. Join of `+inf` with that NaN yields NaN. `key` / `from_key`
bodies match 0.2.3.

### miri `[measured]`

`cargo +nightly miri test` with `MIRIFLAGS=-Zmiri-disable-isolation`:

| Suite | Result |
|---|---|
| cts | 5/5 |
| frame | 14/14 |
| laws | 24/24 |
| router | 4/4 |
| nan_policy | 1/1 |
| mutation | 3/3 |
| property | 3/3 |
| snapshot sequential | 4/4 |
| `host_stress_single_writer_never_tears` | skipped under miri |

Executed miri tests **58/58**. The host stress test uses threads and
100000 publishes; it is skipped under miri and disclosed. Host stress
still runs on stable and MSRV. No miri finding.

### Single-writer K-WRITER `[measured]` docs / `[design]` enforcement

`publish`, `try_publish`, and `bump_owner` keep their 0.2.3 signatures.
Docs name the precondition, the race if broken, and that `try_publish`
is not multi-writer support. The type system still does not enforce
the rule.

### Blast radius `[measured]`

- crates.io reverse dependencies of bare-lattice: **0/0**
- crates.io max version remained 0.2.3 at that fetch; 0.3.0 tarball probe 404. Subsequently published on crates.io (max 0.3.0 at this prose correction).
- no estate `Cargo.toml` depends on bare-lattice
- scratch `cargo tree` of memory-lattice 0.2.0: bare-lattice crate
  absent. memory-lattice maps this crate and does not depend on it
  (MSRV 1.79 > memory-lattice 1.70)

### Honest limits (0.3.0)

- No hardware WCET. No board run. Thumb legs are compile/check only.
  `[unverified]`
- No Kani. Named in the audit line; out of this task scope. `[design]`
- CRC-16 detects accidents, not attackers. `[design]`
- Single-writer is not type-enforced. `[design]`
- `AtomicMaxF32` NaN handling is a documented bit-key contract, not
  IEEE numeric max. `[measured]` contract test
- Finite law domains stay finite. `[measured]`
- cargo-fuzz campaign is 45 seconds on this host, not a continuous
  fuzz farm. `[measured]` for this run
- miri host_stress skipped. `[measured]` skip

---

## 0.2.0 — tester-feedback release (task bl-04, re-dispatch)

**Date:** 2026-12-30 UTC / 2026-12-29–30 AKST. **Scope:** `prototype/` only
(+ `TRIAGE-TESTER.md` at the area root, one OFIX-STATUS row, measurement
scaffolding under `scratch/asm-consumer/`). No publish, no network mutation,
no git operations.

### Prior state found on re-dispatch `[measured]`

The previous attempt died mid-flight (provider outage) leaving **consistent
partial work**, not corruption: `Cargo.toml` already at 0.2.0 with the
`crc-nibble`/`critical-section` features, all 0.2.0 sources present
(mtime 23:27–23:33), golden vectors written, but: no `TRIAGE-TESTER.md`,
CHANGELOG still 0.1.0-only, and the tree did not build — `tests/router.rs`
missed a `JoinSemilattice` import (compile error), and once compiling,
three tests failed: a wrong `MaxCell` delta example, the golden-vector
`-`/`""` empty-hex mismatch, and two real `MvRegister` law violations
(commutativity 2, delta 2). Fixes applied: the import; the example (start
below the joined value); `-` normalized to empty hex in the vector parser;
and `MvRegister` equality made tag-insensitive while `len == 0` (empty
registers are bottom — matching the type's own documented "tag is metadata"
semantics; the derived equality distinguished `(tag=5,∅)` from `(tag=0,∅)`
and broke commutativity/delta). Clippy/fmt leftovers (5 MSRV/lint errors,
~20 fmt diffs) were cleaned; `AtomicMaxF32::key/from_key/new` dropped `const`
to keep MSRV 1.79 (const `f32::to_bits` needs 1.83).

### What was built `[measured]`

| File | LOC | Contents |
|---|---|---|
| `src/lib.rs` | 159 | crate docs + 2 doctests, re-exports, 21 compile-time `size_of`/frame assertions |
| `src/cell.rs` | 1305 | traits (`JoinSemilattice`/`AtomicJoinSemilattice`/`Delta`), 12 owner cells, 6 atomic cells, `AtomicGCounter`, `Dirty`, `CsOr`/`CsMax` |
| `src/frame.rs` | 441 | wire v2 big-endian codec, rich `DecodeError`, streaming `Decoder`, single-pass CRC, `crc-nibble` table, `encode_fixed::<FRAME>` |
| `src/router.rs` | 448 | `Table<N>`, typed `Cell` enum, `on_frame -> Result<Changed, DecodeError>` |
| `src/snapshot.rs` | 168 | seqlock + ordering audit, `try_publish`, `read_into`, `sequence`, `has_changed` |
| `src/cts.rs` | 173 | compiled golden vectors (16 valid + 11 invalid) + `decode_hex` |
| `tests/laws.rs` | 585 | 24 exhaustive law tests + delta/changed laws + behaviour tests |
| `tests/frame.rs` | 392 | 14 codec tests incl. endian pins and streaming |
| `tests/property.rs` | 320 | 3 SplitMix64 property tests (fixed seeds) |
| `tests/snapshot.rs` | 253 | 5 seqlock tests |
| `tests/router.rs` | 189 | 4 router tests |
| `tests/cts.rs` | 173 | 5 conformance tests |
| `tests/cs.rs` | 41 | 2 critical-section tests (feature-gated) |
| `tests/vectors/` | 32 | 16 valid + 11 invalid golden frames (hex) + README |
| `examples/crc_bench.rs` | 38 | CRC throughput probe (both modes) |

Zero dependencies in every configuration; `#![no_std]`;
`#![forbid(unsafe_code)]`; MSRV declared 1.79.

### Gates `[measured]` (rustc/cargo 1.99.1, x86-64)

| Gate | Result |
|---|---|
| `cargo test` (debug) | **PASS** — 55 integration (cts 5, frame 14, laws 24, property 3, router 4, snapshot 5) + 2 doctests |
| `cargo test --release` | **PASS** — same counts |
| `cargo test --features critical-section` | **PASS** — +2 (cs.rs) = 59 |
| `cargo test --features crc-nibble` | **PASS** — 57 (vectors pin the nibble CRC) |
| `cargo test --features "critical-section crc-nibble"` | **PASS** — 59 |
| `cargo clippy --all-targets -- -D warnings` | **PASS** (default and both features) |
| `cargo fmt --check` | **PASS** |
| `RUSTDOCFLAGS='-D warnings' cargo doc --no-deps` | **PASS** |
| `cargo package --allow-dirty --no-verify` | **PASS** — 24 files, 179.0 KiB / 47.8 KiB compressed |
| extracted `.crate` test run | **PASS** — debug + release, 55 + 2 each (`Cargo.toml.orig` moved aside first) |
| `cargo build --target thumbv8m.main-none-eabihf --release` | **PASS** |
| `cargo check --target thumbv6m-none-eabi` | **PASS** (default and `critical-section`) |
| `cargo publish` | **not run** (per task) |

### Law tests `[measured]` — 0 violations everywhere

Exhaustive triple loops (idempotence, commutativity, associativity,
`absorbs` consistency, `join_changed` consistency, delta law
`join(b, delta(a,b)) == join(a,b)`):

| Family | Domain | Triples | Violations (all six laws) |
|---|---|---|---|
| `OrCell`, `MaxCell`, `MinCell`, `LwwCell`, `HlcWord`, `Flag`, `GSet<2>`, `OrSet<2>` | 12-value boundary | 1728 each | 0 |
| `MvRegister<2>` | 12 constructed states | 1728 | 0 (after the bottom-equality fix) |
| `GCounter<2>`, `PNCounter<2>`, `QuotaCounter<2>` | 6-value | 216 each | 0 |

Property tests (hand-rolled SplitMix64, fixed seeds 0x01..=0x0C, 2000 rounds
per family): same law set + encode∘decode and streaming roundtrips on random
kinds/ids/payloads (seeds 0xC0FFEE0012345678, 0x5EED0FCE115E): **0
violations** `[measured]`.

### Frame + conformance tests `[measured]`

- Wire v2 pinned big-endian: byte-exact mixed-type frame test; a
  little-endian v1-style frame is rejected (`BadVersion(1)`).
- Rejections, 0 accepted corrupt frames: **896** single-bit flips (frame
  lengths 0/1/17/54 → 112 bytes × 8 bits), **112** truncation cuts, **8**
  trailing-byte cases, **8** re-signed wrong-magic/wrong-version cases (CRC
  valid), **4** declared-length mismatches, length-55 rejected at encode and
  decode; roundtrip for every payload length 0..=54.
- CRC-16/CCITT-FALSE check value `crc16_ccitt(b"123456789") == 0x29B1`;`
  incremental `crc16_update` equals whole-buffer CRC.
- Golden vectors: 16 valid + 11 invalid; file↔compiled-module agreement,
  decode + byte-identical re-encode + streaming agreement for valid ones,
  named-error rejection for invalid ones. **Independent verification:** a
  separately written Python CRC-16/CCITT-FALSE implementation re-checked all
  16 valid frames' CRC + declared length: 16/16 match `[measured]`.

### CRC tradeoff measurement `[measured]` (x86-64, release, 2M iters × 64 B)

| Mode | ns/B | MiB/s |
|---|---|---|
| bitwise (default) | 1.79 | 531.9 |
| `crc-nibble` (32 B table) | 3.24 | 294.7 |

The tester's "~4x" nibble claim **did not reproduce on this host**; the
feature ships with these numbers documented instead. On-target difference
`[unverified]` (no hardware).

### Cross-target evidence `[measured]`

- `rustc --print cfg --target thumbv6m-none-eabi`: **no `target_has_atomic`
  cfgs** → the `fetch_*` joins are absent at compile time (`target_has_atomic
  = "32"` gating); load/store atomics remain; `cargo check` passes with and
  without the `critical-section` feature.
- `thumbv8m.main-none-eabihf` release build passes. The lib-only asm does not
  monomorphize the trait-impl joins (no in-crate caller), so a measurement
  scaffold (`scratch/asm-consumer/`, `#[no_mangle]` probe calling every
  atomic join) was built for the target: its asm contains **9 `ldaex` / 9
  `stlex`**, e.g. `AtomicOr::join` → `ldaex r2,[r1] / orrs r2,r0 / stlex
  r3,r2,[r1] / cmp r3,#0 / bne` and `AtomicMax::join` → `ldaex / cmp / it ls /
  movls / stlex / cmp / bne` loops `[measured]`.

### Footprints `[measured]` (compile-time `const` assertions)

`OrCell`/`MaxCell`/`MinCell`/`HlcWord`/`AtomicOr`/`AtomicMax`/`AtomicMin`/
`AtomicMaxI32`/`AtomicMaxF32` 4 B each; `Flag` 1 B; `LwwCell` 8 B;
`AtomicGCounter<4>` 16 B; `GCounter<8>` 32 B; `PNCounter<2>`/`QuotaCounter<2>`/
`GSet<2>`/`MvRegister<2>` 16 B; `OrSet<2>` 32 B; `Dirty<OrCell>` 8 B;
`SeqSnapshot<4>` 20 B, `SeqSnapshot<8>` 36 B; `MAX_FRAME` 64 = 8 + 54 + 2.

### Package

`bare-lattice-0.2.0.crate`: 24 files. Exact uncompressed/compressed size and
sha256 are recorded in the `outside-fixes/OFIX-STATUS.md` bl-04 row (single
source of truth: this file ships inside the tarball, so pinning its own hash
here would be circular). Extracted-package `cargo test` +
`cargo test --release`: PASS (55 + 2 each). Not published at that 0.2.0 package session. Subsequently published on crates.io.

### Honest limits (0.2.0)

- No hardware WCET; board detached. Emitted-asm instruction counts are not
  timing. `[unverified]`
- `critical-section` fallback compile/link-tested only; no ARMv6-M hardware
  run. `[unverified]`
- No Kani, loom, cargo-fuzz, miri or CI matrix; torn-freedom evidence remains
  the 0.1.0 deterministic interleaving model (495 interleavings, 0 accepted
  torn) + host stress (100,000 publishes, 0 tears). `[measured]`/`[unverified]`
- MSRV 1.79 declared + clippy-MSRV-lint-clean, not exercised on a real 1.79
  toolchain. `[unverified]`
- Single-writer preconditions (`SeqSnapshot`, `AtomicGCounter` owner lane)
  documented, not type-enforced. `[design]`
- `AtomicMaxF32` does not order NaN (documented data contract). `[proved]`
  by the bit-key case analysis.
- Wire v2 ships ahead of INFRA-PLAN §5's placement of `FRAME_VERSION` 2 in
  0.3.0 (recorded in `TRIAGE-TESTER.md` discrepancy #4 for bl-05 to
  reconcile).

---

# History: 0.1.0 D1 MVP (task bl-02)

**Date:** 2026-12-29 AKST. **Scope:** this directory only (`prototype/`); nothing else modified.
**Evidence labels:** `[proved]` read directly in source or a mathematical consequence; `[measured]`
observed by a local run; `[design]` proposal; `[inferred]` reasoned, not executed;
`[unverified]` not checkable locally.

## What was built

Crate `bare-lattice` (`publish = false` at the prototype session, edition 2021, zero dependencies, `#![no_std]`,
`#![forbid(unsafe_code)]`), evolved from `scratch/api-sketch/`:

| File | LOC | Contents |
|---|---|---|
| `Cargo.toml` | 13 | package metadata, no dependencies, `opt-level = 2` release |
| `src/lib.rs` | 99 | re-exports, crate docs + 2 doctests, const `size_of`/frame assertions |
| `src/cell.rs` | 203 | `JoinSemilattice`, `AtomicJoinSemilattice`, `OrCell`, `MaxCell`, `LwwCell`, `GCounter<N>`, `AtomicOr`, `AtomicMax` |
| `src/frame.rs` | 104 | CAN-FD codec: magic/version/kind/epoch/len header, payload, CRC-16/CCITT-FALSE trailer |
| `src/snapshot.rs` | 81 | `SeqSnapshot<WORDS>` atomic-word seqlock (single-writer precondition documented) |
| `tests/laws.rs` | 189 | exhaustive law loops + `size_of` assertions |
| `tests/frame.rs` | 168 | roundtrip, bit-flip, truncation, trailing, header tamper, length-55 rejection |
| `tests/snapshot.rs` | 204 | sequential API, deterministic C5-style interleaving model, host stress |

All state is single 32-bit atoms or fixed arrays; no heap, no `unsafe`, no dependencies.

## Build / test results `[measured]`

Toolchain: `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)`.

- `cargo fmt -- --check`: clean (exit 0).
- `cargo clippy --all-targets -- -D warnings`: clean (exit 0).
- `cargo test` (debug) and `cargo test --release`: **19 tests passed, 0 failed** in both:
  - `tests/laws.rs`: 7 tests
  - `tests/frame.rs`: 7 tests
  - `tests/snapshot.rs`: 3 tests
  - lib unit tests: 0 (none placed in the `no_std` lib)
  - doctests: 2 passed
- `cargo build --target thumbv8m.main-none-eabihf --release`: exit 0.
- `cargo build --target thumbv8m.main-none-eabihf --release --emit asm`: **rejected by cargo**
  (`error: unexpected argument '--emit' found`); used the equivalent
  `cargo rustc --target thumbv8m.main-none-eabihf --release --lib -- --emit asm` (exit 0),
  producing `target/thumbv8m.main-none-eabihf/release/deps/bare_lattice-b96ed397e4bd0471.s`.
- `cargo tree`: `bare-lattice v0.0.0` only (zero dependencies) `[measured]`.

## Law tests `[measured]`

Exhaustive triple loops over the 12-value boundary domain
`[0, 1, 2, 3, 0xFF, 0x100, 0xFFFF, 0x1_0000, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFE, 0xFFFF_FFFF]`:

| Cell | Domain | Triples | Idempotence violations | Commutativity violations | Associativity violations | `absorbs` mismatches |
|---|---|---|---|---|---|---|
| `OrCell` | 12 | 1728 | 0 | 0 | 0 | 0 |
| `MaxCell` | 12 | 1728 | 0 | 0 | 0 | 0 |
| `LwwCell` | 12 distinct keys | 1728 | 0 | 0 | 0 | 0 |
| `GCounter<2>` | 6 | 216 | 0 | 0 | 0 | 0 |

- `absorbs` consistency checked on every ordered pair: `a.absorbs(&b) == (join(a,b) == a)` — 0 mismatches.
- `LwwCell` keys are `(epoch, stamp, value)` from `(v>>16, v&0xFFFF, v)`; all 12 asserted distinct; the
  key is a lexicographic total order, so the laws hold `[proved]` from the implementation and
  `[measured]` on the boundary domain.
- Additional tested behavior: saturating `GCounter::bump` at `u32::MAX`, `AtomicOr`/`AtomicMax`
  join + `absorbs`, and `MAX_FRAME`/`MAX_PAYLOAD` constants (all pass).
- `size_of` numbers (asserted in `tests/laws.rs` and compile-time `const _` in `src/lib.rs`),
  all pass `[measured]`:

| Item | Bytes |
|---|---|
| `OrCell`, `MaxCell`, `AtomicOr`, `AtomicMax` | 4 each |
| `LwwCell` | 8 |
| `GCounter<8>` | 32 |
| `SeqSnapshot<8>` | 36 |
| `SeqSnapshot<4>` | 20 |
| Example MCU state (8 OrCell + 8 LwwCell + GCounter<8> + SeqSnapshot<8> + 2×64 B frames) | 292 |

## Frame tests `[measured]`

- Constants: `MAX_FRAME == 64`, `MAX_PAYLOAD == 54`, `HEADER_LEN == 8`, `TRAILER_LEN == 2`,
  `KIND_OR/MAX/GCOUNTER/LWW == 1/2/3/4`; `8 + 54 + 2 == 64`.
- Roundtrip: all lengths `0..=54` (55 frames) encode then decode with exact kind/epoch/payload/length;
  `encode` rejects a 55-byte payload; every returned length is `<= 64`.
- Single-bit flips: sampled frames of lengths 0, 1, 17, 54 → 80 + 88 + 216 + 512 = **896 flips**, all rejected.
- Truncation: same lengths → 10 + 11 + 27 + 64 = **112 truncation cuts**, all rejected.
- Trailing bytes: same lengths × {`0x00`, `0xFF`} = **8 cases**, all rejected.
- Wrong magic (4 values) and wrong version (3 values) with CRC-16 recomputed to be valid: **7 cases**, all
  rejected; control re-signed valid frame accepted.
- Declared payload-length mismatch (header length byte 0/16/18/54 on a 17-byte-payload frame): **4 cases**,
  all rejected.
- Length 55: `encode` None; forged 65-byte frame with declared length 55 and valid CRC rejected by
  `decode` both as 65-byte slice and as 64-byte slice.
- **Accepted corrupt frames = 0** across 1030 rejection assertions + 55 roundtrips.

## Snapshot tests `[measured]`

- `SeqSnapshot<8>`: initial all-zero read, two publishes read back exactly with `tries = 1` and `tries = 4`,
  `read(0) == None`, `Default` starts at zero.
- **Deterministic interleaving model (primary)**, C5 style with L = 4, span = 8:
  exhaustive over all monotone tuples `4 <= c0 <= c1 <= c2 <= c3 <= 12`:
  - `interleavings = 495` (matches C(8+4, 4) and the C5 grid)
  - `torn_interleavings = 346` (matches the C5 L=4/span=8 torn count)
  - `accepted = 3` (the three stable snapshots at c = 4, 8, 12)
  - `accepted_torn = 0`
  - `refused = 492` (all interruptions return `None`)
  Model mirrors `read(1)`: accept only if v1 is even and v1 == v2; writer progress at the version loads is
  taken as c0 / c3 (the placement least favourable to detection).
- **Host stress (secondary)**, 1 writer thread publishing `[g; 8]` 100,000 times, 1 reader looping
  `read(8)` until the writer is done and one more snapshot is accepted:
  - sampled run: `host_stress accepted=408 refused=12457`;
  - every accepted snapshot had all 8 words equal (0 tears observed); final read == `Some([100_000; 8])`.
  - The accepted/refused split depends on host scheduling; the no-tear checks are the assertions.

## Cross-target asm evidence `[measured]` / `[inferred]`

Target `thumbv8m.main-none-eabihf` was already installed. Rustc 1.99.1 release asm
(`bare_lattice-b96ed397e4bd0471.s`):

- Atomic joins lower to the Armv8-M exclusive loop:
  - `AtomicOr::join` (asm lines 343–347): `ldaex r2, [r0]` / `orrs r2, r1` / `stlex r3, r2, [r0]` / `cmp r3, #0` / `bne`
  - `AtomicMax::join` (asm lines 393–399): `ldaex r2, [r0]` / `cmp r2, r1` / `it ls` / `movls r2, r1` / `stlex r3, r2, [r0]` / `cmp r3, #0` / `bne`
- No allocator symbols: no `alloc`/`__rust_`/`malloc` in the asm or rlib; the only undefined symbol in
  the rlib is `__aeabi_memcpy` (compiler-builtins memcpy for slice copies in encode/decode, not an
  allocator).
- Static instruction counts from the emitted asm `[measured]` (release, `opt-level = 2`; counts are
  instructions in the emitted function body, **not cycles** and never executed):

| Function | Instructions |
|---|---|
| `frame::decode` | 93 |
| `frame::encode` | 78 |
| `LwwCell::join` | 20 |
| `LwwCell::absorbs` | 21 |
| `AtomicOr::join` | 9 |
| `AtomicOr::absorbs` | 10 |
| `AtomicMax::join` | 11 |
| `AtomicMax::absorbs` | 9 |
| `AtomicOr::get` (aliased by `AtomicMax::get`) | 4 |

- Note: `SeqSnapshot<WORDS>` and `GCounter<const N>` are const-generic and are not instantiated in the
  lib-only asm; `OrCell`/`MaxCell`/`GCounter` joins are likewise not in this rlib codegen unit. Their
  evidence is compile success + host tests, not asm inspection `[unverified at asm level]`.

## Kill conditions (DESIGN.md §6), checked one by one

| # | Kill condition | Status |
|---|---|---|
| 1 | Law violation > 0 | **Not triggered** — 0 violations: 1728 triples each for Or/Max/Lww, 216 for GCounter<2>, absorbs 0 mismatches `[measured]`. |
| 2 | Corrupt/truncated frame accepted or frame > 64 B | **Not triggered** — 0 accepted across 1030 tamper/truncation/bit-flip/header cases; `MAX_FRAME == 64` const-asserted; length 55 rejected both at encode and decode `[measured]`. |
| 3 | `size_of` mismatch | **Not triggered** — all table sizes asserted at compile time and in tests: 4/4/4/4, 8, 32, 36, 20, 292 B `[measured]`. |
| 4 | Dependency, `alloc`, or `unsafe` in the build | **Not triggered** — `cargo tree` single package; `#![forbid(unsafe_code)]`; no `unsafe` token in src/tests except the forbid attribute and docs; no alloc symbols in rlib/asm; only `__aeabi_memcpy` undefined `[measured]`. |
| 5 | Accepted torn snapshot > 0 | **Not triggered** — deterministic model: 0 accepted torn over 495 interleavings; 492 interrupted interleavings returned `None`; host stress 0 tears over 100,000 publishes `[measured]`. |
| 6 | Hardware WCET over threshold (or 2× after one optimization attempt) | **Not checked — unverified.** Board detached; no cycles measured. Only static instruction counts above `[inferred]`; DESIGN thresholds (join mean ≤ 40 / max ≤ 64, Lww ≤ 50, frame ≤ 5,000, snapshot tries=4/WORDS=8 ≤ 300 cycles) remain `[design]`/`[unverified]`. |
| 7 | No real consumer bridge within scope | **Not checked in bl-02 — out of scope.** No csfl-sync adapter built; DESIGN §3 boundary remains `[design]`/`[unverified]`. |
| 8 | Name taken at publish | **Not triggered / not re-checked** — crate had `publish = false` at that prototype session; no network used; DESIGN.md recorded the crates.io name free at bl-01 `[measured there]`. Subsequently published on crates.io. |
| 9 | Single-copy-atomicity premise contradicted on target | **Not tested — unverified.** No hardware run; premise (Armv8-M single-copy atomic ≤32-bit aligned access) is not contradicted locally, only unchecked. |

## Honest limits `[design]` / `[unverified]`

- **No hardware WCET or on-target execution.** No cycles, no DWT->CYCCNT run, no board actions. Instruction
  counts are static emitted-asm counts, not timing; the asm was never executed on the target.
- **Seqlock model scope.** The deterministic interleaving model abstracts `read(1)` under a fixed writer
  progress at the two version loads and a single total order; it does not model multi-try retry timing,
  memory-model reordering on Armv8-M, or reader/writer overlap of multiple concurrent readers. The host
  thread stress runs on x86-64 (TSO) and is supplementary; it is not a proof for the target memory model.
- **Host stress counts are scheduling-dependent** (accepted/refused vary per run); only the no-tear
  invariants are deterministic. The test loop guarantees at least one accepted snapshot after the writer
  finishes, so it does not flake on `accepted > 0`.
- **Finite law domains.** Triple loops cover the 12-value boundary domain (and 6 values for GCounter<2>),
  not all 2^32 values. The operations' laws hold by construction (bitwise OR, max, lexicographic total
  order, elementwise max), but the exhaustive evidence is finite.
- **Single-writer precondition is not enforced by the type system.** Only documented; two concurrent
  `publish` callers would break the odd/even invariant.
- **Version wrap/ABA.** `version` is a wrapping `u32`; a full 2^32-increment ABA within one read window
  is theoretically possible and documented as a limit; not exercised.
- **`cargo build --emit asm` CLI form** is not accepted by cargo 1.99.1; the equivalent
  `cargo rustc -- --emit asm` was used. The asm covers the library codegen unit only; const-generic
  `SeqSnapshot` and `GCounter` methods are not monomorphized there.
- **No csfl-sync integration, no publish, no network, no hardware.**
