//! Exhaustive join-semilattice law tests over the DESIGN.md §6 boundary
//! domain, delta law checks, changed-flag consistency, behaviour tests for the
//! 0.2 cells, and static footprint assertions.

use core::mem::size_of;

use bare_lattice::{
    AtomicGCounter, AtomicJoinSemilattice, AtomicMax, AtomicMaxF32, AtomicMaxI32, AtomicMin,
    AtomicOr, Delta, Dirty, Flag, GCounter, GSet, HlcWord, JoinSemilattice, LwwCell, MaxCell,
    MinCell, MvRegister, OrCell, OrSet, PNCounter, QuotaCounter, SeqSnapshot,
};

/// Boundary values covering low bytes, 16-bit edges, the sign bit and `u32`.
const DOMAIN: [u32; 12] = [
    0,
    1,
    2,
    3,
    0xFF,
    0x100,
    0xFFFF,
    0x1_0000,
    0x7FFF_FFFF,
    0x8000_0000,
    0xFFFF_FFFE,
    0xFFFF_FFFF,
];

const GCOUNTER_DOMAIN: [u32; 6] = [0, 1, 2, 0xFFFF, 0x1_0000, 0xFFFF_FFFF];

#[derive(Default, Debug, PartialEq, Eq)]
struct Violations {
    triples: u32,
    idem: u32,
    comm: u32,
    assoc: u32,
    absorbs: u32,
    changed: u32,
    delta: u32,
}

fn check_laws<T>(name: &str, vals: &[T]) -> Violations
where
    T: JoinSemilattice + Delta + Clone + PartialEq + core::fmt::Debug,
{
    let mut v = Violations::default();
    for a in vals {
        let mut x = a.clone();
        x.join(a);
        if &x != a {
            v.idem += 1;
        }
        // join_changed on self must be false (idempotent).
        let mut x = a.clone();
        if x.join_changed(a) {
            v.changed += 1;
        }
        for b in vals {
            let mut ab = a.clone();
            ab.join(b);
            // absorbs consistency: a absorbs b iff join(a, b) == a.
            if a.absorbs(b) != (ab == *a) {
                v.absorbs += 1;
            }
            // join_changed == (result != before) == !absorbs, same result as join.
            let mut ac = a.clone();
            let changed = ac.join_changed(b);
            if changed != (ab != *a) || changed == a.absorbs(b) || ac != ab {
                v.changed += 1;
            }
            let mut ba = b.clone();
            ba.join(a);
            if ab != ba {
                v.comm += 1;
            }
            // Delta law: join(b, delta(a, b)) == join(a, b).
            let mut bd = b.clone();
            bd.join(&a.delta(b));
            if bd != ab {
                v.delta += 1;
            }
            for c in vals {
                v.triples += 1;
                let mut left = a.clone();
                left.join(b);
                left.join(c);
                let mut bc = b.clone();
                bc.join(c);
                let mut right = a.clone();
                right.join(&bc);
                if left != right {
                    v.assoc += 1;
                }
            }
        }
    }
    assert_eq!(
        (v.idem, v.comm, v.assoc, v.absorbs, v.changed, v.delta),
        (0, 0, 0, 0, 0, 0),
        "{name} violated a semilattice/delta law: {v:?}"
    );
    v
}

fn lww_from(v: u32) -> LwwCell {
    LwwCell::new((v >> 16) as u16, (v & 0xFFFF) as u16, v)
}

fn gcounter_from(v: u32) -> GCounter<2> {
    let mut g = GCounter::<2>::new();
    g.bump(0, v & 0xFFFF);
    g.bump(1, v >> 16);
    g
}

fn pn_from(v: u32) -> PNCounter<2> {
    let mut p = PNCounter::<2>::new();
    p.inc(0, v & 0xFFFF);
    p.dec(1, v >> 16);
    p
}

fn quota_from(v: u32) -> QuotaCounter<2> {
    let mut q = QuotaCounter::<2>::new();
    q.grant(0, v & 0xFFFF);
    q.grant(1, v >> 16);
    let _ = q.consume(0, v & 0xFF);
    q
}

fn mv(tag: u32, xs: &[u32]) -> MvRegister<2> {
    let mut m = MvRegister::<2>::from_tag(tag);
    for &x in xs {
        m.write(tag, x);
    }
    m
}

#[test]
fn or_cell_laws_exhaustive() {
    let vals: Vec<OrCell> = DOMAIN.iter().map(|&v| OrCell::new(v)).collect();
    let v = check_laws("OrCell", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn max_cell_laws_exhaustive() {
    let vals: Vec<MaxCell> = DOMAIN.iter().map(|&v| MaxCell::new(v)).collect();
    let v = check_laws("MaxCell", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn min_cell_laws_exhaustive() {
    let vals: Vec<MinCell> = DOMAIN.iter().map(|&v| MinCell::new(v)).collect();
    let v = check_laws("MinCell", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn lww_cell_laws_exhaustive() {
    let vals: Vec<LwwCell> = DOMAIN.iter().map(|&v| lww_from(v)).collect();
    // All 12 keys must be distinct for the triple loop to be meaningful.
    for i in 0..vals.len() {
        for j in (i + 1)..vals.len() {
            assert_ne!(vals[i], vals[j]);
        }
    }
    let v = check_laws("LwwCell", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn gcounter_laws_exhaustive() {
    let vals: Vec<GCounter<2>> = GCOUNTER_DOMAIN.iter().map(|&v| gcounter_from(v)).collect();
    let v = check_laws("GCounter<2>", &vals);
    assert_eq!(v.triples, 216);
}

#[test]
fn pncounter_laws_exhaustive() {
    let vals: Vec<PNCounter<2>> = GCOUNTER_DOMAIN.iter().map(|&v| pn_from(v)).collect();
    let v = check_laws("PNCounter<2>", &vals);
    assert_eq!(v.triples, 216);
}

#[test]
fn quota_counter_laws_exhaustive() {
    let vals: Vec<QuotaCounter<2>> = GCOUNTER_DOMAIN.iter().map(|&v| quota_from(v)).collect();
    let v = check_laws("QuotaCounter<2>", &vals);
    assert_eq!(v.triples, 216);
}

#[test]
fn hlc_word_laws_exhaustive() {
    let vals: Vec<HlcWord> = DOMAIN.iter().map(|&v| HlcWord::from_raw(v)).collect();
    let v = check_laws("HlcWord", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn flag_laws_exhaustive() {
    let vals = [Flag::new(false), Flag::new(true)];
    let v = check_laws("Flag", &vals);
    assert_eq!(v.triples, 8);
}

#[test]
fn gset_laws_exhaustive() {
    let vals: Vec<GSet<2>> = DOMAIN
        .iter()
        .map(|&v| GSet::from_words([v as u64, ((v as u64) << 32) ^ 0xAAAA_AAAA_AAAA_AAAA]))
        .collect();
    let v = check_laws("GSet<2>", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn orset_laws_exhaustive() {
    let vals: Vec<OrSet<2>> = DOMAIN
        .iter()
        .map(|&v| {
            OrSet::from_masks(
                [v as u64, (v as u64) << 17],
                [(!v as u64) & 0xFFFF_FFFF, (v as u64) << 5],
            )
        })
        .collect();
    let v = check_laws("OrSet<2>", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn mv_register_laws_exhaustive() {
    let vals = vec![
        mv(0, &[]),
        mv(0, &[0]),
        mv(1, &[1]),
        mv(1, &[2]),
        mv(1, &[1, 2]),
        mv(1, &[2, 3]),
        mv(1, &[3, 4]),
        mv(2, &[5]),
        mv(2, &[1, 9]),
        mv(3, &[1, 2]),
        mv(0, &[u32::MAX]),
        mv(5, &[]),
    ];
    let v = check_laws("MvRegister<2>", &vals);
    assert_eq!(v.triples, 1728);
}

#[test]
fn delta_extraction_examples() {
    // OR: only new bits.
    let a = OrCell::new(0xF0);
    let b = OrCell::new(0x3C);
    assert_eq!(a.delta(&b).get(), 0xC0);
    let mut b2 = b;
    b2.join(&a.delta(&b));
    assert_eq!(b2.get(), 0xFC);

    // Max: self only when greater, else identity 0.
    assert_eq!(MaxCell::new(10).delta(&MaxCell::new(4)).get(), 10);
    assert_eq!(MaxCell::new(4).delta(&MaxCell::new(10)).get(), 0);

    // Min: self only when smaller, else identity u32::MAX.
    assert_eq!(MinCell::new(4).delta(&MinCell::new(10)).get(), 4);
    assert_eq!(MinCell::new(10).delta(&MinCell::new(4)).get(), u32::MAX);
    assert_eq!(MinCell::default().get(), u32::MAX);

    // Lww: nothing (bottom) when dominated or tied.
    let hi = LwwCell::new(2, 5, 9);
    let lo = LwwCell::new(1, 9, 99);
    assert_eq!(hi.delta(&lo), hi);
    assert_eq!(lo.delta(&hi), LwwCell::new(0, 0, 0));

    // GCounter: only grown lanes.
    let mut g = GCounter::<3>::new();
    g.bump(0, 5);
    g.bump(2, 9);
    let mut h = GCounter::<3>::new();
    h.bump(0, 3);
    h.bump(1, 7);
    let d = g.delta(&h);
    assert_eq!(*d.lanes(), [5, 0, 9]);
    let mut h2 = h;
    h2.join(&d);
    let mut joined = g;
    joined.join(&h);
    assert_eq!(h2, joined);

    // join_changed reports the change flag and equals !absorbs.
    let mut m = MaxCell::new(2);
    assert!(!m.absorbs(&MaxCell::new(3)));
    assert!(m.join_changed(&MaxCell::new(3)));
    assert_eq!(m.get(), 3);
    assert!(m.absorbs(&MaxCell::new(3)));
    assert!(!m.join_changed(&MaxCell::new(2)));
}

#[test]
fn dirty_wrapper_tracks_changes() {
    let mut d = Dirty::new(OrCell::new(0b001));
    assert!(!d.dirty());
    assert!(d.join(&OrCell::new(0b010)));
    assert!(d.dirty());
    assert!(d.take_dirty());
    assert!(!d.dirty());
    assert!(!d.join(&OrCell::new(0b011)));
    assert!(!d.dirty());
    assert_eq!(d.cell().get(), 0b011);
    d.set_dirty();
    assert!(d.take_dirty());
    assert_eq!(d.into_inner().get(), 0b011);
}

#[test]
fn atomic_cells_join_and_absorb() {
    let o = AtomicOr::new(0b0001);
    assert!(o.absorbs(&AtomicOr::new(0b0001)));
    assert!(!o.absorbs(&AtomicOr::new(0b0100)));
    o.join(&AtomicOr::new(0b0100));
    assert_eq!(o.get(), 0b0101);
    assert!(o.absorbs(&AtomicOr::new(0b0001)));
    assert!(o.absorbs(&AtomicOr::new(0b0100)));
    assert!(!o.join_changed(&AtomicOr::new(0b0101)));
    assert!(o.join_changed(&AtomicOr::new(0b1000)));
    assert_eq!(o.get(), 0b1101);

    let m = AtomicMax::new(7);
    assert!(m.absorbs(&AtomicMax::new(3)));
    assert!(!m.absorbs(&AtomicMax::new(12)));
    m.join(&AtomicMax::new(12));
    m.join(&AtomicMax::new(5));
    assert_eq!(m.get(), 12);
    assert!(m.absorbs(&AtomicMax::new(12)));

    let n = AtomicMin::new(9);
    n.join(&AtomicMin::new(4));
    n.join(&AtomicMin::new(7));
    assert_eq!(n.get(), 4);
    assert!(n.absorbs(&AtomicMin::new(9)));
    assert_eq!(AtomicMin::default().get(), u32::MAX);
}

#[test]
fn biased_atomic_max_i32() {
    let m = AtomicMaxI32::new(-5);
    assert_eq!(m.get(), -5);
    m.join(&AtomicMaxI32::new(3));
    assert_eq!(m.get(), 3);
    m.join(&AtomicMaxI32::new(-10));
    assert_eq!(m.get(), 3);
    assert!(m.absorbs(&AtomicMaxI32::new(-100)));
    assert!(!m.absorbs(&AtomicMaxI32::new(4)));
    // Order edges: MIN is bottom, MAX is top.
    let e = AtomicMaxI32::new(i32::MAX);
    e.join(&AtomicMaxI32::new(i32::MIN));
    assert_eq!(e.get(), i32::MAX);
    let lo = AtomicMaxI32::new(i32::MIN);
    lo.join(&AtomicMaxI32::new(i32::MAX));
    assert_eq!(lo.get(), i32::MAX);
}

#[test]
fn monotone_atomic_max_f32() {
    let ordered: [f32; 8] = [
        f32::NEG_INFINITY,
        -10.5,
        -1.0,
        -0.0,
        0.0,
        1.0,
        10.5,
        f32::INFINITY,
    ];
    for i in 0..ordered.len() - 1 {
        assert!(
            AtomicMaxF32::key(ordered[i]) < AtomicMaxF32::key(ordered[i + 1]),
            "key order broke between {} and {}",
            ordered[i],
            ordered[i + 1]
        );
    }
    for v in ordered {
        let k = AtomicMaxF32::key(v);
        assert_eq!(AtomicMaxF32::from_key(k).to_bits(), v.to_bits());
    }
    let m = AtomicMaxF32::new(-1.5);
    m.join(&AtomicMaxF32::new(-3.0));
    assert_eq!(m.get().to_bits(), (-1.5f32).to_bits());
    m.join(&AtomicMaxF32::new(2.25));
    assert_eq!(m.get(), 2.25);
    assert!(m.absorbs(&AtomicMaxF32::new(-100.0)));
    assert!(!m.absorbs(&AtomicMaxF32::new(3.0)));
}

#[test]
fn atomic_gcounter_owner_and_remote_lanes() {
    let c = AtomicGCounter::<4>::new();
    assert_eq!(c.bump_owner(3), 3);
    assert_eq!(c.bump_owner(4), 7);
    assert_eq!(c.bump_owner(u32::MAX), u32::MAX); // saturates
    assert!(c.merge_remote_lane(1, 5));
    assert!(!c.merge_remote_lane(0, 99)); // owner lane is never remote-written
    assert!(!c.merge_remote_lane(4, 1)); // out of range
    c.merge_remote(&[99, 4, 6, 0]);
    assert_eq!(c.get(0), u32::MAX);
    assert_eq!(c.get(1), 5);
    assert_eq!(c.get(2), 6);
    assert_eq!(c.get(3), 0);
    assert!(c.total() >= u32::MAX as u64 + 11);
    let d = AtomicGCounter::<4>::default();
    assert_eq!(d.total(), 0);
}

#[test]
fn hlc_word_packs_and_ticks() {
    let h = HlcWord::new(123, 14);
    assert_eq!(h.raw(), (123 << 4) | 14);
    assert_eq!(h.millis(), 123);
    assert_eq!(h.counter(), 14);
    let mut t = h;
    assert_eq!(t.tick(), HlcWord::new(123, 15));
    assert_eq!(t.tick(), HlcWord::new(124, 0));
    let mut j = HlcWord::new(123, 1);
    j.join(&HlcWord::new(123, 9));
    assert_eq!(j, HlcWord::new(123, 9));
    j.join(&HlcWord::new(122, 15));
    assert_eq!(j, HlcWord::new(123, 9));
    let masked = HlcWord::new(u32::MAX, 0xFF);
    assert_eq!(masked.millis(), HlcWord::MAX_MILLIS);
    assert_eq!(masked.counter(), 15);
    assert_eq!(HlcWord::default().raw(), 0);
}

#[test]
fn flag_gset_orset_mv_behaviour() {
    let mut f = Flag::new(false);
    assert!(f.enable());
    assert!(!f.enable());
    assert!(f.is_enabled());
    let mut f2 = Flag::new(false);
    assert!(f2.join_changed(&f));
    assert!(f2.is_enabled());

    let mut g = GSet::<2>::new();
    assert!(g.is_empty());
    assert!(g.insert(0));
    assert!(g.insert(127));
    assert!(!g.insert(127));
    assert!(!g.insert(128));
    assert!(g.contains(0) && g.contains(127) && !g.contains(1));

    let mut s = OrSet::<2>::new();
    assert!(s.add(3));
    assert!(s.contains(3));
    assert!(s.remove(3));
    assert!(!s.contains(3));
    assert!(!s.add(3) || !s.contains(3)); // remove-wins: re-add cannot restore
    assert!(!s.contains(3));
    assert!(!s.add(200));
    let mut s2 = OrSet::<2>::new();
    s2.add(3);
    s.join(&s2);
    assert!(!s.contains(3));

    // MvRegister: bounded K-smallest set at the winning tag.
    let mut m = MvRegister::<2>::new();
    assert!(m.write(1, 5));
    assert!(m.write(1, 3));
    assert!(m.write(1, 4)); // 5 is dropped (K=2 keeps 3,4)
    assert_eq!(m.values(), &[3, 4]);
    assert!(!m.write(1, 5)); // larger value rejected when full
    assert!(m.write(2, 9)); // higher tag replaces
    assert_eq!(m.values(), &[9]);
    assert!(!m.write(1, 1)); // lower tag ignored
    let mut lhs = m;
    lhs.join(&m);
    assert_eq!(lhs, m);
    // The dropped value is absorbed when the set is already full.
    let full = mv(1, &[3, 4]);
    let big = mv(1, &[5]);
    assert!(full.absorbs(&big));
    let merged = mv(1, &[1, 4]);
    assert_eq!(merged.values(), &[1, 4]);
    let mut joined = full;
    joined.join(&merged);
    assert_eq!(joined.values(), &[1, 3]);
}

#[test]
fn quota_counter_saturates_at_zero() {
    let mut q = QuotaCounter::<2>::new();
    q.grant(0, 10);
    assert_eq!(q.remaining(), 10);
    assert_eq!(q.consume(1, 4), 4);
    assert_eq!(q.remaining(), 6);
    assert_eq!(q.consume(1, 100), 6);
    assert_eq!(q.remaining(), 0);
    assert_eq!(q.consume(0, 1), 0);
    // Two concurrent consumers on different lanes can jointly over-consume;
    // the joined readout clamps at 0.
    let base = QuotaCounter::<2>::new();
    let mut a = base;
    let mut b = base;
    a.grant(0, 10);
    b.grant(0, 10);
    assert_eq!(a.consume(0, 8), 8);
    assert_eq!(b.consume(1, 8), 8);
    a.join(&b);
    assert_eq!(a.remaining(), 0);
}

#[test]
fn pncounter_net_and_saturation() {
    let mut p = PNCounter::<2>::new();
    p.inc(0, 10);
    p.dec(1, 3);
    assert_eq!(p.net(), 7);
    p.dec(1, 100);
    assert_eq!(p.net(), -93);
    let mut h = PNCounter::<2>::new();
    h.inc(1, 200);
    p.join(&h);
    assert_eq!(p.net(), 107);
    assert_eq!(PNCounter::<2>::default().net(), 0);
}

#[test]
fn gcounter_bump_saturates() {
    let mut g = GCounter::<2>::new();
    g.bump(0, u32::MAX);
    g.bump(0, 5);
    assert_eq!(g.get(0), u32::MAX);
    assert_eq!(g.get(1), 0);
    assert_eq!(g.total(), u32::MAX as u64);
    assert_eq!(GCounter::<2>::default().total(), 0);
}

#[allow(dead_code)]
struct ExampleState {
    or: [OrCell; 8],
    lww: [LwwCell; 8],
    gc: GCounter<8>,
    snap: SeqSnapshot<8>,
    tx: [u8; bare_lattice::MAX_FRAME],
    rx: [u8; bare_lattice::MAX_FRAME],
}

#[test]
fn footprints_match_design_table() {
    assert_eq!(size_of::<OrCell>(), 4);
    assert_eq!(size_of::<MaxCell>(), 4);
    assert_eq!(size_of::<MinCell>(), 4);
    assert_eq!(size_of::<HlcWord>(), 4);
    assert_eq!(size_of::<Flag>(), 1);
    assert_eq!(size_of::<AtomicOr>(), 4);
    assert_eq!(size_of::<AtomicMax>(), 4);
    assert_eq!(size_of::<AtomicMin>(), 4);
    assert_eq!(size_of::<AtomicMaxI32>(), 4);
    assert_eq!(size_of::<AtomicMaxF32>(), 4);
    assert_eq!(size_of::<AtomicGCounter<4>>(), 16);
    assert_eq!(size_of::<LwwCell>(), 8);
    assert_eq!(size_of::<GCounter<8>>(), 32);
    assert_eq!(size_of::<PNCounter<2>>(), 16);
    assert_eq!(size_of::<QuotaCounter<2>>(), 16);
    assert_eq!(size_of::<GSet<2>>(), 16);
    assert_eq!(size_of::<OrSet<2>>(), 32);
    assert_eq!(size_of::<MvRegister<2>>(), 16);
    assert_eq!(size_of::<Dirty<OrCell>>(), 8);
    assert_eq!(size_of::<SeqSnapshot<8>>(), 36);
    assert_eq!(size_of::<SeqSnapshot<4>>(), 20);
    // DESIGN §6 example MCU state: 32 + 64 + 32 + 36 + 128 = 292 B.
    assert_eq!(
        size_of::<[OrCell; 8]>()
            + size_of::<[LwwCell; 8]>()
            + size_of::<GCounter<8>>()
            + size_of::<SeqSnapshot<8>>()
            + 2 * size_of::<[u8; bare_lattice::MAX_FRAME]>(),
        292
    );
    assert_eq!(size_of::<ExampleState>(), 292);
}
