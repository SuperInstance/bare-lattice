# bare-lattice 0.3.0 — PRE-REGISTRATION (verification hardening)

Written before the first 0.3.0 test run. Baseline sources are the published
bare-lattice 0.2.3 tarball (crates.io max version 0.2.3 at freeze time,
rust-version 1.79, not yanked). No 0.3.0 test has been run. Kill tokens
below are not re-tuned after measurement.

A first freeze at 2027-01-01T02:16:10Z (sha256
`65646d3df9ebbc2aa238dc45d3696e3521296494bcc044a92a3ae22e1eacbe4f`) stated
the streaming law as "`decode_checked(B)` on the whole input `B`". That
wording is ill-posed for a byte-at-a-time decoder: a valid frame plus a
trailing byte is `BadLength` for `decode_checked` and a completed prefix
for `Decoder`. The law below was corrected once, still before any crate
test. Denominators 3200 and 8000 are unchanged.

frozen_utc: 2027-01-01T02:16:40Z

## Frozen 0.2.3 kill tokens and goldens

These stay exactly as the 0.2.3 suite recorded them. A moved golden or a
vanished negative control is a failed freeze, even if a new 0.3.0 check
passes.

1. Default-feature suite re-fires identically: 55 integration tests
   (cts 5, frame 14, laws 24, property 3, router 4, snapshot 5) plus 2
   lib doctests. `--features critical-section` adds the 2 cs tests.
   `--features crc-nibble` keeps the same 55 + 2. Any original test that
   fails, or whose frozen assertion moves, kills the re-fire claim.
2. Golden files stay byte-identical:
   - `tests/vectors/valid.txt` sha256
     `1a34ed9cfa899828ae2f8efa412fab3f5011fa95de0019772c03f3291a8f53dc`
     (16 valid frames)
   - `tests/vectors/invalid.txt` sha256
     `bffcf979d1923c9ff83c72422e14b3d41557e130c9db071c6a5c5d6d46e8b874`
     (11 invalid frames)
   - compiled `src/cts.rs` hex strings stay identical to those files.
3. Wire v2 stays byte-identical. `FRAME_MAGIC = 0xB1`, `FRAME_VERSION = 2`,
   `MAX_FRAME = 64`, `MAX_PAYLOAD = 54`, header 8, trailer 2, big-endian
   multi-byte fields. `src/frame.rs` encode/decode/CRC logic is not
   rewritten. A valid golden re-encodes to the same bytes.
4. Existing frame rejection denominators stay:
   - 896 single-bit flips on sample lengths 0/1/17/54, 0 accepted
   - 112 truncation cuts, 0 accepted
   - 8 trailing-byte cases, 0 accepted
   - property wire suite: 3000 frames, 12000 sampled flips rejected
5. Snapshot model stays: 495 interleavings, 346 torn, accepted_torn 0,
   accepted + refused = 495. Host stress 100_000 publishes, 0 tears.
6. Law loops stay 0 violations on the frozen boundary domains
   (1728 triples per 12-value family; 216 for 6-value counters).
7. `#![forbid(unsafe_code)]`, `#![no_std]`, zero library dependencies.
   MSRV stays 1.79. `FRAME_VERSION` is not bumped.

## New 0.3.0 kills

K-SUITE. The 0.2.3 suite re-fires identically (item 1–7 above).
Denominator: original default tests **57/57** (55 + 2 doctests). Feature
`critical-section`: **59/59**. A missing original test, a moved golden, or
a wire-byte change kills the refine.

K-MUT-1. Streaming-decoder mutation campaign finds 0 law violations.

Law, frozen:
- Feeding any byte string to a fresh `Decoder` must not panic.
- Exact-frame oracle: if `B` is a complete candidate whose length equals
  `HEADER_LEN + declared + TRAILER_LEN` once the header is present, or
  whose length is the golden length under test, then
  `stream_accepts(B) == decode_checked(B).is_ok()`, and when both accept,
  `decoded()` equals the `decode_checked` view.
- Same-length single-bit flip of a valid golden is an exact-frame
  candidate: streaming acceptance must match `decode_checked`.
- After any `push` error the decoder is reset; a following valid golden
  still completes and matches `decode_checked`.
- A longer stream may complete a valid prefix. Prefix completion is not
  a `decode_checked` failure of the whole buffer.

Planted campaign, frozen:
- Corpus: the 16 valid golden frames.
- Plant every single-bit flip of every corpus frame.
- Denominator: 16 frames, bit counts
  112+112+112+112+128+336+336+336+112+208+336+184+88+96+80+512
  = **3200** planted flips.
- caught = mutants whose streaming outcome matches the exact-frame law.
- Pass requires **caught/planted = 3200/3200** and
  **law_violations/planted = 0/3200**. The test prints both ratios.

Supporting seeded mutation, frozen (not a substitute for the 3200):
- SplitMix64 seed `0x0D3C_0DE2_2026_0101`
- 8000 rounds. Each round picks a corpus frame and applies 1..=3
  mutations drawn from: bit flip, byte replace, truncate, append 1..=4
  bytes, overwrite a random byte.
- Oracle: no panic; if the mutant is still the original golden length,
  exact-frame agreement with `decode_checked`; if truncated, the stream
  must not complete; if appended, a completed prefix must itself be a
  `decode_checked` success.
- Pass requires **law_violations/rounds = 0/8000**. Printed.

Invalid goldens: streaming reject or non-complete **11/11**. Printed.

K-FUZZ. cargo-fuzz target `stream_decode` on the streaming decoder.
If cargo-fuzz cannot build or run (missing clang/libFuzzer, install
blocked), the hand-rolled campaign above is the executed harness and
the limit is disclosed. Any crash, timeout-as-hang, or sanitizer abort
is a finding to disclose, not to tune away. A crash kills a "0 crash"
claim; it does not authorize changing decoder behaviour to hide it.

K-NAN. `AtomicMaxF32` does not order NaN. The bit-key stays the 0.2.3
function. Documentation states the contract. A contract test pins:
- non-NaN order already in `monotone_atomic_max_f32` stays
- canonical quiet NaN `f32::from_bits(0x7FC0_0000)` has a key strictly
  greater than `+inf` key
- join of `+inf` with that NaN yields a NaN (`get().is_nan()`)
- `from_key(key(nan)).to_bits() == nan.to_bits()`
Changing `key`/`from_key` to "fix" NaN kills the freeze (wire/cell
behaviour must stay). The test prints the four checks as **n/4**.

K-WRITER. Single-writer preconditions stay documented, not type-enforced.
`SeqSnapshot::publish` / `try_publish` and `AtomicGCounter::bump_owner`
keep their 0.2.3 signatures. Docs name the precondition, the race if
broken, and that `try_publish` is not multi-writer support.

## Supporting checks, frozen as deliverables

- miri on the core unsafe-free tests (`laws`, `frame`, `cts`, `router`,
  `property`, sequential `snapshot` tests). `host_stress` may be skipped
  under miri if the thread stress cannot finish; skip is disclosed.
  A miri finding is disclosed, not tuned away.
- CI matrix proposal as ready-to-apply `ci.yml`: host test/clippy/fmt,
  MSRV 1.79 test, `thumbv6m-none-eabi` check, `thumbv7em-none-eabihf`
  build, `thumbv8m.main-none-eabihf` build. `dtolnay/rust-toolchain@stable`
  stays unpinned.
- LICENSE-MIT and LICENSE-APACHE added. Library stays zero third-party
  deps. `fuzz/` is excluded from the published package; libfuzzer-sys,
  if used, is fuzz-only and disclosed.
- `publish = false`. This session does not publish.

## Honest limits, frozen as non-claims

- No hardware WCET. No board run. thumb builds are compile/check only.
- No Kani. Kani was named in the audit line and is out of this task
  scope; it stays `[design]`.
- CRC-16 detects accidents, not attackers. A theoretical CRC collision
  that turns one valid frame into another valid frame is a CRC limit,
  not a decoder disagreement, if streaming and `decode_checked` agree.
- Single-writer is not type-enforced.
- `AtomicMaxF32` NaN handling is a documented bit-key contract, not
  IEEE numeric max.
- Finite law domains stay finite.
- memory-lattice maps this crate and does not depend on it.

## Gates, frozen

`cargo test --locked` on stable; `cargo +1.79.0 test --locked`;
`cargo +1.101.0 clippy --all-targets -- -D warnings`; `cargo fmt --check`.

MSRV lock procedure, frozen: Cargo.lock in the 0.2.3 tarball is version 4.
`cargo +1.79.0 metadata --locked` already read that lock in this session
before any crate test. If a later `cargo +1.79.0 test --locked` cannot
read the lock:
1. record sha256 of `Cargo.lock`
2. move `Cargo.lock` to `Cargo.lock.aside`
3. run `cargo +1.79.0 test` without `--locked`
4. restore `Cargo.lock` byte-identical and verify the sha256
That procedure is not a behaviour change.

`#![forbid(unsafe_code)]`. Zero library dependencies. `publish = false`.
