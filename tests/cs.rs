#![cfg(feature = "critical-section")]
//! Critical-section fallback API tests (caller-provided critical section
//! closure, no dependency). Run with `--features critical-section`.

use core::cell::Cell;

use bare_lattice::{CsMax, CsOr};

#[test]
fn cs_or_join_runs_inside_caller_section() {
    let calls = Cell::new(0u32);
    let a = CsOr::new(0b0001);
    a.join_with(&CsOr::new(0b0100), |op| {
        calls.set(calls.get() + 1);
        op();
    });
    assert_eq!(calls.get(), 1);
    assert_eq!(a.get(), 0b0101);
    assert!(a.absorbs(&CsOr::new(0b0101)));
    assert!(!a.absorbs(&CsOr::new(0b1000)));
    a.join_with(&CsOr::new(0b1000), |op| op());
    assert_eq!(a.get(), 0b1101);
    assert_eq!(calls.get(), 1);
}

#[test]
fn cs_max_join_runs_inside_caller_section() {
    let calls = Cell::new(0u32);
    let m = CsMax::new(3);
    m.join_with(&CsMax::new(8), |op| {
        calls.set(calls.get() + 1);
        op();
    });
    assert_eq!(m.get(), 8);
    m.join_with(&CsMax::new(5), |op| op());
    assert_eq!(m.get(), 8);
    assert_eq!(calls.get(), 1);
    assert!(m.absorbs(&CsMax::new(2)));
    assert!(!m.absorbs(&CsMax::new(9)));
    assert_eq!(CsMax::default().get(), 0);
}
