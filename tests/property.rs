//! Hand-rolled SplitMix64 property tests (zero dependencies, fixed seeds):
//! ACI laws + absorbs/join_changed/delta consistency for every cell, wire
//! encode/decode/stream roundtrips, single-bit flip rejection, and typed cell
//! payload roundtrips.

use core::fmt::Debug;

use bare_lattice::{
    decode_checked, encode_into_with_id, Cell, Decoder, Delta, Flag, GCounter, GSet, HlcWord,
    JoinSemilattice, LwwCell, MaxCell, MinCell, MvRegister, OrCell, OrSet, PNCounter, QuotaCounter,
    MAX_FRAME, MAX_PAYLOAD,
};

/// SplitMix64 (Steele et al. 2014); deterministic, no external crates.
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }
    fn next_u16(&mut self) -> u16 {
        self.next_u64() as u16
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

fn check_property<T>(
    name: &str,
    seed: u64,
    pool_size: usize,
    rounds: usize,
    mut gen: impl FnMut(&mut SplitMix64) -> T,
) -> usize
where
    T: JoinSemilattice + Delta + Clone + PartialEq + Debug,
{
    let mut rng = SplitMix64::new(seed);
    let vals: Vec<T> = (0..pool_size).map(|_| gen(&mut rng)).collect();
    for round in 0..rounds {
        let a = &vals[rng.below(pool_size)];
        let b = &vals[rng.below(pool_size)];
        let c = &vals[rng.below(pool_size)];

        // Idempotence.
        let mut x = a.clone();
        x.join(a);
        assert_eq!(&x, a, "{name} idempotence round {round}");
        let mut x = a.clone();
        assert!(
            !x.join_changed(a),
            "{name} join_changed(idem) round {round}"
        );

        // Commutativity + join_changed / absorbs consistency.
        let mut ab = a.clone();
        let changed = ab.join_changed(b);
        let mut ab_plain = a.clone();
        ab_plain.join(b);
        assert_eq!(ab, ab_plain, "{name} join_changed result round {round}");
        assert_eq!(changed, ab != *a, "{name} changed flag round {round}");
        assert_eq!(changed, !a.absorbs(b), "{name} absorbs round {round}");
        let mut ba = b.clone();
        ba.join(a);
        assert_eq!(ab, ba, "{name} commutativity round {round}");

        // Associativity.
        let mut left = ab.clone();
        left.join(c);
        let mut bc = b.clone();
        bc.join(c);
        let mut right = a.clone();
        right.join(&bc);
        assert_eq!(left, right, "{name} associativity round {round}");

        // Delta law.
        let d = a.delta(b);
        let mut bd = b.clone();
        bd.join(&d);
        assert_eq!(bd, ab, "{name} delta law round {round}");
    }
    rounds
}

#[test]
fn splitmix64_aci_laws_all_cells() {
    let mut total = 0usize;
    let mut report = |name: &str, n: usize| {
        println!("property {name}: {n} rounds, 0 violations");
        total += n;
    };
    report(
        "OrCell",
        check_property("OrCell", 0x01, 64, 2000, |r| OrCell::new(r.next_u32())),
    );
    report(
        "MaxCell",
        check_property("MaxCell", 0x02, 64, 2000, |r| MaxCell::new(r.next_u32())),
    );
    report(
        "MinCell",
        check_property("MinCell", 0x03, 64, 2000, |r| MinCell::new(r.next_u32())),
    );
    report(
        "LwwCell",
        check_property("LwwCell", 0x04, 64, 2000, |r| {
            LwwCell::new(
                (r.next_u64() % 4) as u16,
                (r.next_u64() % 8) as u16,
                (r.next_u64() % 16) as u32,
            )
        }),
    );
    report(
        "GCounter<4>",
        check_property("GCounter<4>", 0x05, 64, 2000, |r| {
            let mut g = GCounter::<4>::new();
            for lane in 0..4 {
                let v = match r.next_u64() % 6 {
                    0 => u32::MAX,
                    k => k as u32,
                };
                g.bump(lane, v);
            }
            g
        }),
    );
    report(
        "PNCounter<2>",
        check_property("PNCounter<2>", 0x06, 64, 2000, |r| {
            let mut p = PNCounter::<2>::new();
            for _ in 0..2 {
                p.inc(r.below(2), r.next_u32() % 8);
                p.dec(r.below(2), r.next_u32() % 8);
            }
            p
        }),
    );
    report(
        "QuotaCounter<2>",
        check_property("QuotaCounter<2>", 0x07, 64, 2000, |r| {
            let mut q = QuotaCounter::<2>::new();
            q.grant(r.below(2), r.next_u32() % 10);
            q.grant(r.below(2), r.next_u32() % 10);
            let _ = q.consume(r.below(2), r.next_u32() % 10);
            q
        }),
    );
    report(
        "HlcWord",
        check_property("HlcWord", 0x08, 64, 2000, |r| {
            HlcWord::from_raw(r.next_u32())
        }),
    );
    report(
        "Flag",
        check_property("Flag", 0x09, 8, 2000, |r| Flag::new(r.next_u64() & 1 == 0)),
    );
    report(
        "GSet<2>",
        check_property("GSet<2>", 0x0A, 64, 2000, |r| {
            GSet::from_words([r.next_u64(), r.next_u64()])
        }),
    );
    report(
        "OrSet<2>",
        check_property("OrSet<2>", 0x0B, 64, 2000, |r| {
            OrSet::from_masks([r.next_u64(), r.next_u64()], [r.next_u64(), r.next_u64()])
        }),
    );
    report(
        "MvRegister<2>",
        check_property("MvRegister<2>", 0x0C, 64, 2000, |r| {
            let tag = (r.next_u64() % 4) as u32;
            let mut m = MvRegister::<2>::from_tag(tag);
            for _ in 0..=(r.next_u64() % 3) {
                m.write(tag, (r.next_u64() % 10) as u32);
            }
            m
        }),
    );
    println!("property total checks: {total}, violations: 0");
    assert_eq!(total, 12 * 2000);
}

#[test]
fn wire_roundtrip_and_single_bit_flip_property() {
    let mut rng = SplitMix64::new(0xC0FF_EE00_1234_5678);
    let mut frames = 0u32;
    let mut flips = 0u32;
    for round in 0..3000 {
        let len = rng.below(MAX_PAYLOAD + 1);
        let kind = match round % 3 {
            0 => 1 + (rng.next_u64() % 12) as u8,
            1 => 0x80 + (rng.next_u64() % 0x80) as u8,
            _ => (rng.next_u64() & 0xFF) as u8,
        };
        let id = (rng.next_u64() & 0xFF) as u8;
        let epoch = rng.next_u16();
        let mut payload = [0u8; MAX_PAYLOAD];
        for p in payload.iter_mut().take(len) {
            *p = (rng.next_u64() & 0xFF) as u8;
        }
        let mut frame = [0u8; MAX_FRAME];
        let n = encode_into_with_id(kind, id, epoch, &payload[..len], &mut frame).unwrap();
        assert_eq!(n, 10 + len);
        let d = decode_checked(&frame[..n]).unwrap();
        assert_eq!(
            (d.kind, d.id, d.epoch, d.payload),
            (kind, id, epoch, &payload[..len])
        );
        assert_eq!(d.payload.len(), len);

        // Streaming agrees.
        let mut dec = Decoder::new();
        let mut done = false;
        for &b in &frame[..n] {
            done = dec.push(b).unwrap();
        }
        assert!(done);
        assert_eq!(dec.decoded(), Some(d));

        // Sampled single-bit flips are always rejected.
        for _ in 0..4 {
            let bit = rng.below(n * 8);
            let mut bad = frame;
            bad[bit / 8] ^= 1 << (bit % 8);
            assert!(
                decode_checked(&bad[..n]).is_err(),
                "flip accepted: round={round} bit={bit} len={len}"
            );
            flips += 1;
        }
        frames += 1;
    }
    println!("wire property: frames={frames}, flips_rejected={flips}");
    assert_eq!(frames, 3000);
    assert_eq!(flips, 12_000);
}

fn random_cell(rng: &mut SplitMix64) -> Cell {
    match rng.next_u64() % 12 {
        0 => Cell::Or(OrCell::new(rng.next_u32())),
        1 => Cell::Max(MaxCell::new(rng.next_u32())),
        2 => Cell::Min(MinCell::new(rng.next_u32())),
        3 => Cell::Lww(LwwCell::new(0, rng.next_u16(), rng.next_u32())),
        4 => {
            let mut g = GCounter::<8>::new();
            for lane in 0..8 {
                g.bump(lane, rng.next_u32());
            }
            Cell::GCounter(g)
        }
        5 => {
            let mut p = PNCounter::<4>::new();
            for lane in 0..4 {
                p.inc(lane, rng.next_u32() % 100);
                p.dec(lane, rng.next_u32() % 100);
            }
            Cell::PnCounter(p)
        }
        6 => {
            let mut q = QuotaCounter::<4>::new();
            for lane in 0..4 {
                q.grant(lane, rng.next_u32() % 100);
                let _ = q.consume(lane, rng.next_u32() % 100);
            }
            Cell::Quota(q)
        }
        7 => Cell::Hlc(HlcWord::from_raw(rng.next_u32())),
        8 => Cell::GSet(GSet::from_words([rng.next_u64(), rng.next_u64()])),
        9 => Cell::OrSet(OrSet::from_masks(
            [rng.next_u64(), rng.next_u64()],
            [rng.next_u64(), rng.next_u64()],
        )),
        10 => {
            let tag = (rng.next_u64() % 8) as u32;
            let mut m = MvRegister::<2>::new();
            for _ in 0..3 {
                m.write(tag, (rng.next_u64() % 50) as u32);
            }
            Cell::MvRegister(m)
        }
        _ => Cell::Flag(Flag::new(rng.next_u64() & 1 == 0)),
    }
}

#[test]
fn cell_payload_roundtrip_property() {
    let mut rng = SplitMix64::new(0x5EED_0FCE_115E);
    let mut count = 0u32;
    for _ in 0..3000 {
        let cell = random_cell(&mut rng);
        let epoch = match cell {
            Cell::Lww(c) => c.epoch,
            _ => rng.next_u16(),
        };
        let id = (rng.next_u64() & 0xFF) as u8;
        let mut frame = [0u8; MAX_FRAME];
        let n = cell.encode_into(id, epoch, &mut frame).expect("fits");
        let d = decode_checked(&frame[..n]).unwrap();
        assert_eq!((d.kind, d.id, d.epoch), (cell.kind(), id, epoch));
        let decoded = Cell::decode_payload(d.kind, d.epoch, d.payload).expect("payload shape");
        assert_eq!(decoded, cell);
        count += 1;
    }
    println!("cell payload roundtrips: {count}, mismatches: 0");
    assert_eq!(count, 3000);
}
