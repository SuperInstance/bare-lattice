//! Router/Table tests: fixed-capacity registry, typed cell payload
//! roundtrips for every Cell variant, idempotent on_frame, and error paths.

use bare_lattice::{
    encode_with_id, Cell, Changed, DecodeError, Flag, GCounter, GSet, HlcWord, JoinSemilattice,
    LwwCell, MaxCell, MinCell, MvRegister, OrCell, OrSet, PNCounter, QuotaCounter, Table,
    MAX_FRAME,
};

fn g4(xs: [u32; 4]) -> GCounter<4> {
    GCounter::from_lanes(xs)
}

fn g8(xs: [u32; 8]) -> GCounter<8> {
    GCounter::from_lanes(xs)
}

#[test]
fn table_bind_replace_full_unbind() {
    let mut t = Table::<2>::new();
    assert!(t.is_empty());
    assert_eq!(t.len(), 0);
    assert!(t.bind(1, Cell::Or(OrCell::new(0))));
    assert!(t.bind(2, Cell::Max(MaxCell::new(0))));
    assert!(!t.bind(3, Cell::Min(MinCell::default()))); // full
    assert_eq!(t.len(), 2);
    // Re-binding an existing id replaces its cell.
    assert!(t.bind(1, Cell::Or(OrCell::new(7))));
    assert_eq!(t.get(1), Some(&Cell::Or(OrCell::new(7))));
    assert!(t.get(9).is_none());
    if let Some(Cell::Max(m)) = t.get_mut(2) {
        m.join(&MaxCell::new(9));
    } else {
        panic!("slot 2 must be Max");
    }
    assert_eq!(t.get(2), Some(&Cell::Max(MaxCell::new(9))));
    assert!(t.unbind(1));
    assert!(!t.unbind(1));
    assert_eq!(t.len(), 1);
    assert!(t.bind(3, Cell::Flag(Flag::new(true))));
    assert_eq!(t.len(), 2);
}

#[test]
fn every_cell_variant_roundtrips_through_on_frame() {
    let mv = {
        let mut m = MvRegister::<2>::new();
        m.write(9, 30);
        m.write(9, 10);
        m
    };
    let pn = PNCounter::from_parts(g4([1, 2, 0, 0]), g4([0, 0, 3, 4]));
    let quota = QuotaCounter::from_parts(g4([10, 0, 5, 0]), g4([2, 1, 0, 0]));
    let cases: Vec<(Cell, Cell, Cell)> = vec![
        (
            Cell::Or(OrCell::new(0)),
            Cell::Or(OrCell::new(0b1010)),
            Cell::Or(OrCell::new(0b1010)),
        ),
        (
            Cell::Max(MaxCell::new(0)),
            Cell::Max(MaxCell::new(42)),
            Cell::Max(MaxCell::new(42)),
        ),
        (
            Cell::Min(MinCell::default()),
            Cell::Min(MinCell::new(5)),
            Cell::Min(MinCell::new(5)),
        ),
        (
            Cell::Lww(LwwCell::new(0, 0, 0)),
            Cell::Lww(LwwCell::new(7, 3, 0xCAFE_BABE)),
            Cell::Lww(LwwCell::new(7, 3, 0xCAFE_BABE)),
        ),
        (
            Cell::GCounter(GCounter::new()),
            Cell::GCounter(g8([0, 1, 2, 3, 4, 5, 6, 7])),
            Cell::GCounter(g8([0, 1, 2, 3, 4, 5, 6, 7])),
        ),
        (
            Cell::PnCounter(PNCounter::new()),
            Cell::PnCounter(pn),
            Cell::PnCounter(pn),
        ),
        (
            Cell::Quota(QuotaCounter::new()),
            Cell::Quota(quota),
            Cell::Quota(quota),
        ),
        (
            Cell::Hlc(HlcWord::default()),
            Cell::Hlc(HlcWord::new(1000, 5)),
            Cell::Hlc(HlcWord::new(1000, 5)),
        ),
        (
            Cell::GSet(GSet::new()),
            Cell::GSet(GSet::from_words([0b101, 1 << 63])),
            Cell::GSet(GSet::from_words([0b101, 1 << 63])),
        ),
        (
            Cell::OrSet(OrSet::new()),
            Cell::OrSet(OrSet::from_masks([0b111, 0], [0b100, 0])),
            Cell::OrSet(OrSet::from_masks([0b111, 0], [0b100, 0])),
        ),
        (
            Cell::MvRegister(MvRegister::new()),
            Cell::MvRegister(mv),
            Cell::MvRegister(mv),
        ),
        (
            Cell::Flag(Flag::new(false)),
            Cell::Flag(Flag::new(true)),
            Cell::Flag(Flag::new(true)),
        ),
    ];

    for (target, sample, expected) in cases {
        let id = sample.kind();
        let mut table = Table::<1>::new();
        assert!(table.bind(id, target));
        let mut frame = [0u8; MAX_FRAME];
        let n = sample.encode_into(id, 7, &mut frame).expect("fits");
        assert!(n <= MAX_FRAME);
        assert_eq!(table.on_frame(&frame[..n]), Ok(Changed(true)));
        assert_eq!(table.on_frame(&frame[..n]), Ok(Changed(false)));
        assert_eq!(table.get(id), Some(&expected));
    }
}

#[test]
fn lww_epoch_comes_from_the_frame_header() {
    let mut table = Table::<1>::new();
    assert!(table.bind(4, Cell::Lww(LwwCell::new(0, 0, 0))));
    let mut frame = [0u8; MAX_FRAME];
    // The payload carries stamp+value only; frame epoch 0x0012 must win.
    let sample = Cell::Lww(LwwCell::new(0, 5, 99));
    let n = sample.encode_into(4, 0x0012, &mut frame).unwrap();
    assert_eq!(table.on_frame(&frame[..n]), Ok(Changed(true)));
    assert_eq!(table.get(4), Some(&Cell::Lww(LwwCell::new(0x0012, 5, 99))));
}

#[test]
fn router_error_paths() {
    // Unbound id.
    let mut table = Table::<2>::new();
    assert!(table.bind(1, Cell::Or(OrCell::new(0))));
    let mut frame = [0u8; MAX_FRAME];
    let n = Cell::Or(OrCell::new(1))
        .encode_into(9, 0, &mut frame)
        .unwrap();
    assert_eq!(
        table.on_frame(&frame[..n]),
        Err(DecodeError::Unbound {
            kind: bare_lattice::KIND_OR,
            id: 9
        })
    );

    // Kind mismatch on a bound id.
    let n = Cell::Max(MaxCell::new(1))
        .encode_into(1, 0, &mut frame)
        .unwrap();
    assert_eq!(table.on_frame(&frame[..n]), Err(DecodeError::BadPayload));

    // Payload shape mismatch for a bound kind.
    let n = encode_with_id(bare_lattice::KIND_OR, 1, 0, &[1, 2, 3], &mut frame).unwrap();
    assert_eq!(table.on_frame(&frame[..n]), Err(DecodeError::BadPayload));

    // Invalid flag byte.
    let mut t2 = Table::<1>::new();
    assert!(t2.bind(5, Cell::Flag(Flag::new(false))));
    let n = encode_with_id(bare_lattice::KIND_FLAG, 5, 0, &[2], &mut frame).unwrap();
    assert_eq!(t2.on_frame(&frame[..n]), Err(DecodeError::BadPayload));

    // Unknown custom kind.
    let n = encode_with_id(0x80, 1, 0, &[0], &mut frame).unwrap();
    assert_eq!(table.on_frame(&frame[..n]), Err(DecodeError::BadPayload));

    // Wire error propagates before routing.
    let mut bad = [0u8; MAX_FRAME];
    let n = Cell::Or(OrCell::new(1))
        .encode_into(1, 0, &mut bad)
        .unwrap();
    bad[n - 1] ^= 1;
    assert!(matches!(
        table.on_frame(&bad[..n]),
        Err(DecodeError::BadCrc { .. })
    ));
}
