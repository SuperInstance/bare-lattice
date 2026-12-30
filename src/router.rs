//! Fixed-capacity cell router: a const-generic `Table<N>` maps a frame
//! cell-id byte to a typed owner cell and joins decoded frames into it.
//! Zero heap, zero allocation: the table is an array of `N` slots.
//!
//! A slot binds one `id` (header byte 3) to one [`Cell`]. `on_frame` decodes
//! the frame, finds the slot with that id, checks that the frame kind matches
//! the bound cell type, decodes the cell payload (big-endian), joins it, and
//! reports [`Changed`].
//!
//! Fixed shapes for const-generic cells inside `Cell`: `GCounter<8>`,
//! `PNCounter<4>`, `QuotaCounter<4>`, `GSet<2>`, `OrSet<2>`, `MvRegister<2>`.
//! Use the owner cells directly when a different lane/word count is needed.
//!
//! Payload conventions (all multi-byte fields big-endian):
//!
//! | kind | payload |
//! |---|---|
//! | `KIND_OR`, `KIND_MAX`, `KIND_MIN` | 4-byte `u32` |
//! | `KIND_LWW` | `u16` stamp + `u32` value (epoch comes from the frame header) |
//! | `KIND_GCOUNTER` | `4 * N` bytes, `N` lanes of `u32` |
//! | `KIND_PNCOUNTER` | `4 * N` pos lanes then `4 * N` neg lanes |
//! | `KIND_QUOTA` | `4 * N` granted lanes then `4 * N` used lanes |
//! | `KIND_HLC` | 4-byte raw `HlcWord` (`millis << 4 \| counter`) |
//! | `KIND_GSET` | `8 * N` bytes, `N` `u64` words |
//! | `KIND_ORSET` | `8 * N` added words then `8 * N` removed words |
//! | `KIND_MVREG` | `u32` tag, `u8` count (<= K), `count` `u32` values |
//! | `KIND_FLAG` | 1 byte (`0` disabled, `1` enabled) |

use crate::cell::{
    Flag, GCounter, GSet, HlcWord, JoinSemilattice, LwwCell, MaxCell, MinCell, MvRegister, OrCell,
    OrSet, PNCounter, QuotaCounter,
};
use crate::frame::{
    decode_checked, encode_with_id, DecodeError, KIND_FLAG, KIND_GCOUNTER, KIND_GSET, KIND_HLC,
    KIND_LWW, KIND_MAX, KIND_MIN, KIND_MVREG, KIND_OR, KIND_ORSET, KIND_PNCOUNTER, KIND_QUOTA,
    MAX_FRAME, MAX_PAYLOAD,
};

/// Result of routing one frame: whether the target cell changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed(pub bool);

impl Changed {
    pub const fn new(changed: bool) -> Self {
        Self(changed)
    }
    pub const fn is_changed(&self) -> bool {
        self.0
    }
}

/// Typed owner cell carried by a router slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Or(OrCell),
    Max(MaxCell),
    Min(MinCell),
    Lww(LwwCell),
    GCounter(GCounter<8>),
    PnCounter(PNCounter<4>),
    Quota(QuotaCounter<4>),
    Hlc(HlcWord),
    GSet(GSet<2>),
    OrSet(OrSet<2>),
    MvRegister(MvRegister<2>),
    Flag(Flag),
}

fn be_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn be_u64(bytes: &[u8], off: usize) -> u64 {
    u64::from_be_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
        bytes[off + 4],
        bytes[off + 5],
        bytes[off + 6],
        bytes[off + 7],
    ])
}

impl Cell {
    /// Frame kind tag for this cell variant.
    pub const fn kind(&self) -> u8 {
        match self {
            Cell::Or(_) => KIND_OR,
            Cell::Max(_) => KIND_MAX,
            Cell::Min(_) => KIND_MIN,
            Cell::Lww(_) => KIND_LWW,
            Cell::GCounter(_) => KIND_GCOUNTER,
            Cell::PnCounter(_) => KIND_PNCOUNTER,
            Cell::Quota(_) => KIND_QUOTA,
            Cell::Hlc(_) => KIND_HLC,
            Cell::GSet(_) => KIND_GSET,
            Cell::OrSet(_) => KIND_ORSET,
            Cell::MvRegister(_) => KIND_MVREG,
            Cell::Flag(_) => KIND_FLAG,
        }
    }

    /// Encode this cell's payload into `out`; returns the payload length.
    pub fn encode_payload(&self, epoch: u16, out: &mut [u8; MAX_PAYLOAD]) -> usize {
        match self {
            Cell::Or(c) => {
                out[..4].copy_from_slice(&c.get().to_be_bytes());
                4
            }
            Cell::Max(c) => {
                out[..4].copy_from_slice(&c.get().to_be_bytes());
                4
            }
            Cell::Min(c) => {
                out[..4].copy_from_slice(&c.get().to_be_bytes());
                4
            }
            Cell::Lww(c) => {
                let _ = epoch; // epoch is carried in the frame header
                out[..2].copy_from_slice(&c.stamp.to_be_bytes());
                out[2..6].copy_from_slice(&c.value.to_be_bytes());
                6
            }
            Cell::GCounter(c) => {
                for (i, lane) in c.lanes().iter().enumerate() {
                    out[i * 4..i * 4 + 4].copy_from_slice(&lane.to_be_bytes());
                }
                32
            }
            Cell::PnCounter(c) => {
                let (pos, neg) = c.parts();
                for (i, lane) in pos.lanes().iter().enumerate() {
                    out[i * 4..i * 4 + 4].copy_from_slice(&lane.to_be_bytes());
                }
                for (i, lane) in neg.lanes().iter().enumerate() {
                    out[16 + i * 4..16 + i * 4 + 4].copy_from_slice(&lane.to_be_bytes());
                }
                32
            }
            Cell::Quota(c) => {
                let (granted, used) = c.parts();
                for (i, lane) in granted.lanes().iter().enumerate() {
                    out[i * 4..i * 4 + 4].copy_from_slice(&lane.to_be_bytes());
                }
                for (i, lane) in used.lanes().iter().enumerate() {
                    out[16 + i * 4..16 + i * 4 + 4].copy_from_slice(&lane.to_be_bytes());
                }
                32
            }
            Cell::Hlc(c) => {
                out[..4].copy_from_slice(&c.raw().to_be_bytes());
                4
            }
            Cell::GSet(c) => {
                for (i, word) in c.words().iter().enumerate() {
                    out[i * 8..i * 8 + 8].copy_from_slice(&word.to_be_bytes());
                }
                16
            }
            Cell::OrSet(c) => {
                let (added, removed) = c.masks();
                for (i, word) in added.iter().enumerate() {
                    out[i * 8..i * 8 + 8].copy_from_slice(&word.to_be_bytes());
                }
                for (i, word) in removed.iter().enumerate() {
                    out[16 + i * 8..16 + i * 8 + 8].copy_from_slice(&word.to_be_bytes());
                }
                32
            }
            Cell::MvRegister(c) => {
                out[..4].copy_from_slice(&c.tag().to_be_bytes());
                out[4] = c.len() as u8;
                for (i, v) in c.values().iter().enumerate() {
                    out[5 + i * 4..5 + i * 4 + 4].copy_from_slice(&v.to_be_bytes());
                }
                5 + c.len() * 4
            }
            Cell::Flag(c) => {
                out[0] = u8::from(c.is_enabled());
                1
            }
        }
    }

    /// Encode this cell into a full frame with header cell `id` and `epoch`.
    pub fn encode_into(&self, id: u8, epoch: u16, out: &mut [u8; MAX_FRAME]) -> Option<usize> {
        let mut payload = [0u8; MAX_PAYLOAD];
        let len = self.encode_payload(epoch, &mut payload);
        encode_with_id(self.kind(), id, epoch, &payload[..len], out)
    }

    /// Decode a payload of `kind` into a fresh cell; `epoch` is the frame
    /// header epoch (used by `Lww`). Returns `BadPayload` on shape mismatch.
    pub fn decode_payload(kind: u8, epoch: u16, payload: &[u8]) -> Result<Self, DecodeError> {
        match kind {
            KIND_OR => {
                if payload.len() != 4 {
                    return Err(DecodeError::BadPayload);
                }
                Ok(Cell::Or(OrCell::new(be_u32(payload, 0))))
            }
            KIND_MAX => {
                if payload.len() != 4 {
                    return Err(DecodeError::BadPayload);
                }
                Ok(Cell::Max(MaxCell::new(be_u32(payload, 0))))
            }
            KIND_MIN => {
                if payload.len() != 4 {
                    return Err(DecodeError::BadPayload);
                }
                Ok(Cell::Min(MinCell::new(be_u32(payload, 0))))
            }
            KIND_LWW => {
                if payload.len() != 6 {
                    return Err(DecodeError::BadPayload);
                }
                let stamp = u16::from_be_bytes([payload[0], payload[1]]);
                let value = be_u32(payload, 2);
                Ok(Cell::Lww(LwwCell::new(epoch, stamp, value)))
            }
            KIND_GCOUNTER => {
                if payload.len() != 32 {
                    return Err(DecodeError::BadPayload);
                }
                let mut lanes = [0u32; 8];
                for (i, lane) in lanes.iter_mut().enumerate() {
                    *lane = be_u32(payload, i * 4);
                }
                Ok(Cell::GCounter(GCounter::from_lanes(lanes)))
            }
            KIND_PNCOUNTER => {
                if payload.len() != 32 {
                    return Err(DecodeError::BadPayload);
                }
                let mut pos = [0u32; 4];
                let mut neg = [0u32; 4];
                for i in 0..4 {
                    pos[i] = be_u32(payload, i * 4);
                    neg[i] = be_u32(payload, 16 + i * 4);
                }
                Ok(Cell::PnCounter(PNCounter::from_parts(
                    GCounter::from_lanes(pos),
                    GCounter::from_lanes(neg),
                )))
            }
            KIND_QUOTA => {
                if payload.len() != 32 {
                    return Err(DecodeError::BadPayload);
                }
                let mut granted = [0u32; 4];
                let mut used = [0u32; 4];
                for i in 0..4 {
                    granted[i] = be_u32(payload, i * 4);
                    used[i] = be_u32(payload, 16 + i * 4);
                }
                Ok(Cell::Quota(QuotaCounter::from_parts(
                    GCounter::from_lanes(granted),
                    GCounter::from_lanes(used),
                )))
            }
            KIND_HLC => {
                if payload.len() != 4 {
                    return Err(DecodeError::BadPayload);
                }
                Ok(Cell::Hlc(HlcWord::from_raw(be_u32(payload, 0))))
            }
            KIND_GSET => {
                if payload.len() != 16 {
                    return Err(DecodeError::BadPayload);
                }
                let mut words = [0u64; 2];
                for (i, word) in words.iter_mut().enumerate() {
                    *word = be_u64(payload, i * 8);
                }
                Ok(Cell::GSet(GSet::from_words(words)))
            }
            KIND_ORSET => {
                if payload.len() != 32 {
                    return Err(DecodeError::BadPayload);
                }
                let mut added = [0u64; 2];
                let mut removed = [0u64; 2];
                for i in 0..2 {
                    added[i] = be_u64(payload, i * 8);
                    removed[i] = be_u64(payload, 16 + i * 8);
                }
                Ok(Cell::OrSet(OrSet::from_masks(added, removed)))
            }
            KIND_MVREG => {
                if payload.len() < 5 {
                    return Err(DecodeError::BadPayload);
                }
                let tag = be_u32(payload, 0);
                let count = payload[4] as usize;
                if count > 2 || payload.len() != 5 + count * 4 {
                    return Err(DecodeError::BadPayload);
                }
                let mut reg = MvRegister::<2>::from_tag(tag);
                for i in 0..count {
                    reg.write(tag, be_u32(payload, 5 + i * 4));
                }
                Ok(Cell::MvRegister(reg))
            }
            KIND_FLAG => match payload {
                [0] => Ok(Cell::Flag(Flag::new(false))),
                [1] => Ok(Cell::Flag(Flag::new(true))),
                _ => Err(DecodeError::BadPayload),
            },
            _ => Err(DecodeError::BadPayload),
        }
    }

    /// Join a frame payload into this cell; returns whether the cell changed.
    /// Rejects a kind that does not match the bound cell type.
    pub fn join_payload(
        &mut self,
        kind: u8,
        epoch: u16,
        payload: &[u8],
    ) -> Result<bool, DecodeError> {
        if self.kind() != kind {
            return Err(DecodeError::BadPayload);
        }
        let incoming = Self::decode_payload(kind, epoch, payload)?;
        Ok(match (self, incoming) {
            (Cell::Or(a), Cell::Or(b)) => a.join_changed(&b),
            (Cell::Max(a), Cell::Max(b)) => a.join_changed(&b),
            (Cell::Min(a), Cell::Min(b)) => a.join_changed(&b),
            (Cell::Lww(a), Cell::Lww(b)) => a.join_changed(&b),
            (Cell::GCounter(a), Cell::GCounter(b)) => a.join_changed(&b),
            (Cell::PnCounter(a), Cell::PnCounter(b)) => a.join_changed(&b),
            (Cell::Quota(a), Cell::Quota(b)) => a.join_changed(&b),
            (Cell::Hlc(a), Cell::Hlc(b)) => a.join_changed(&b),
            (Cell::GSet(a), Cell::GSet(b)) => a.join_changed(&b),
            (Cell::OrSet(a), Cell::OrSet(b)) => a.join_changed(&b),
            (Cell::MvRegister(a), Cell::MvRegister(b)) => a.join_changed(&b),
            (Cell::Flag(a), Cell::Flag(b)) => a.join_changed(&b),
            _ => return Err(DecodeError::BadPayload),
        })
    }
}

/// One bound slot: cell `id` (header byte 3) and its typed cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub id: u8,
    pub cell: Cell,
}

/// Fixed-capacity registry mapping cell ids to typed owner cells. `N` slots,
/// no heap. Each id is unique; binding an existing id replaces its cell.
#[derive(Clone, Copy, Debug)]
pub struct Table<const N: usize> {
    slots: [Option<Slot>; N],
}

impl<const N: usize> Table<N> {
    pub const fn new() -> Self {
        Self { slots: [None; N] }
    }
    /// Bind `id` to `cell`: replaces an existing binding for the same id,
    /// else uses the first free slot. Returns false when the table is full.
    pub fn bind(&mut self, id: u8, cell: Cell) -> bool {
        let mut free = None;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            match slot {
                Some(existing) if existing.id == id => {
                    existing.cell = cell;
                    return true;
                }
                None if free.is_none() => free = Some(i),
                _ => {}
            }
        }
        if let Some(i) = free {
            self.slots[i] = Some(Slot { id, cell });
            true
        } else {
            false
        }
    }
    /// Remove the binding for `id` if present.
    pub fn unbind(&mut self, id: u8) -> bool {
        for slot in self.slots.iter_mut() {
            if matches!(slot, Some(s) if s.id == id) {
                *slot = None;
                return true;
            }
        }
        false
    }
    pub fn get(&self, id: u8) -> Option<&Cell> {
        self.slots
            .iter()
            .flatten()
            .find(|s| s.id == id)
            .map(|s| &s.cell)
    }
    pub fn get_mut(&mut self, id: u8) -> Option<&mut Cell> {
        self.slots
            .iter_mut()
            .flatten()
            .find(|s| s.id == id)
            .map(|s| &mut s.cell)
    }
    /// Number of bound slots.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Decode `bytes` as one frame, route it to the slot with the frame's cell
    /// id, and join the payload. Returns whether the cell changed.
    ///
    /// Errors: any wire error from `decode_checked`, `BadPayload` when the
    /// frame kind does not match the bound cell type or the payload shape is
    /// wrong, and `Unbound` when no slot has that cell id.
    pub fn on_frame(&mut self, bytes: &[u8]) -> Result<Changed, DecodeError> {
        // `decode_checked` and the router agree on HEADER_LEN offsets; the
        // layout is pinned by the const assertions in the crate root.
        let frame = decode_checked(bytes)?;
        for slot in self.slots.iter_mut().flatten() {
            if slot.id == frame.id {
                if slot.cell.kind() != frame.kind {
                    return Err(DecodeError::BadPayload);
                }
                let changed = slot
                    .cell
                    .join_payload(frame.kind, frame.epoch, frame.payload)?;
                return Ok(Changed(changed));
            }
        }
        Err(DecodeError::Unbound {
            kind: frame.kind,
            id: frame.id,
        })
    }
}

impl<const N: usize> Default for Table<N> {
    fn default() -> Self {
        Self::new()
    }
}
