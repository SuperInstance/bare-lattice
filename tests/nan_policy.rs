//! AtomicMaxF32 NaN contract. The bit-key is unchanged from 0.2.3.
//! NaN is not IEEE-ordered; the cell still joins on the raw bit-key.

use bare_lattice::{AtomicJoinSemilattice, AtomicMaxF32};

#[test]
fn atomic_max_f32_nan_contract() {
    let nan = f32::from_bits(0x7FC0_0000);
    assert!(nan.is_nan());

    let mut checks = 0u32;

    // 1. Non-NaN order already covered by laws::monotone_atomic_max_f32;
    //    re-check the infinities that bound the finite range.
    assert!(AtomicMaxF32::key(f32::NEG_INFINITY) < AtomicMaxF32::key(f32::INFINITY));
    checks += 1;

    // 2. Canonical quiet NaN keys strictly above +inf. That is the
    //    documented "does not order NaN" contract: a NaN can win a join
    //    against every finite value and against +inf.
    assert!(
        AtomicMaxF32::key(nan) > AtomicMaxF32::key(f32::INFINITY),
        "quiet NaN key {:#010x} must sit above +inf key {:#010x}",
        AtomicMaxF32::key(nan),
        AtomicMaxF32::key(f32::INFINITY)
    );
    checks += 1;

    // 3. Join of +inf with that NaN yields NaN.
    let cell = AtomicMaxF32::new(f32::INFINITY);
    cell.join(&AtomicMaxF32::new(nan));
    assert!(cell.get().is_nan(), "NaN join must be able to surface NaN");
    checks += 1;

    // 4. Bit-key roundtrip preserves the NaN payload bits.
    let k = AtomicMaxF32::key(nan);
    assert_eq!(AtomicMaxF32::from_key(k).to_bits(), nan.to_bits());
    checks += 1;

    println!("nan_contract checks={checks}/4");
    assert_eq!(checks, 4);
}
