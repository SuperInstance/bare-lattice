//! CAN-FD frame codec: one frame fits in a 64-byte payload.
//!
//! Wire layout — **all multi-byte fields are big-endian** (network byte
//! order), pinned by tests and conformance vectors in 0.2.0:
//!
//! | offset | len | field |
//! |---|---|---|
//! | 0 | 1 | magic `0xB1` |
//! | 1 | 1 | version `2` |
//! | 2 | 1 | kind (built-ins `1..=12`; `0x80..=0xFF` custom) |
//! | 3 | 1 | cell id (written `0` by `encode`; `encode_with_id` for router ids) |
//! | 4 | 2 | epoch (`u16`, big-endian) |
//! | 6 | 1 | payload length (0..=54) |
//! | 7 | 1 | reserved (0) |
//! | 8 | n | payload |
//! | 8+n | 2 | CRC-16/CCITT-FALSE over header+payload (`u16`, big-endian) |
//!
//! **CRC layers.** CAN hardware already checks the link-level CRC on every
//! frame. The in-frame CRC-16 here is an *end-to-end application-layer* check:
//! it survives gateways, bridges, store-and-forward relays and MCU↔MPU
//! handoffs that recompute or regenerate link CRCs, and it validates the
//! payload all the way to the joining cell. It is not a security mechanism
//! (use an authenticated transport if the bus is untrusted).
//!
//! **Version history.** Wire version 1 was the 0.1.0 little-endian layout.
//! Wire version 2 (crate 0.2.0) is big-endian and adds the cell-id byte (0.1.0
//! always wrote flags `0`) and new kind tags. A version-1 frame is rejected
//! with [`DecodeError::BadVersion`].

/// CAN-FD payload ceiling.
pub const MAX_FRAME: usize = 64;
pub const FRAME_MAGIC: u8 = 0xB1;
pub const FRAME_VERSION: u8 = 2;
pub const HEADER_LEN: usize = 8;
pub const TRAILER_LEN: usize = 2;
/// 64 - 8 - 2.
pub const MAX_PAYLOAD: usize = MAX_FRAME - HEADER_LEN - TRAILER_LEN;

pub const KIND_OR: u8 = 1;
pub const KIND_MAX: u8 = 2;
pub const KIND_GCOUNTER: u8 = 3;
pub const KIND_LWW: u8 = 4;
pub const KIND_MIN: u8 = 5;
pub const KIND_PNCOUNTER: u8 = 6;
pub const KIND_QUOTA: u8 = 7;
pub const KIND_HLC: u8 = 8;
pub const KIND_GSET: u8 = 9;
pub const KIND_ORSET: u8 = 10;
pub const KIND_MVREG: u8 = 11;
pub const KIND_FLAG: u8 = 12;

/// First user-defined kind tag. Applications may register custom kinds in
/// `0x80..=0xFF`; built-in tags are reserved in `1..=12`.
pub const KIND_CUSTOM_MIN: u8 = 0x80;
/// Last user-defined kind tag.
pub const KIND_CUSTOM_MAX: u8 = 0xFF;

/// True for the documented custom-kind range `0x80..=0xFF`. `KIND_CUSTOM_MAX`
/// is `u8::MAX`, so the upper bound is implicit in the `u8` type.
pub const fn is_custom_kind(kind: u8) -> bool {
    kind >= KIND_CUSTOM_MIN
}

/// Maximum payload for a const-generic frame ceiling `FRAME`: the smaller of
/// `FRAME - 10` and [`MAX_PAYLOAD`]. Frames smaller than 10 bytes carry no
/// payload.
pub const fn max_payload_for<const FRAME: usize>() -> usize {
    if FRAME < HEADER_LEN + TRAILER_LEN {
        0
    } else {
        let ceiling = FRAME - HEADER_LEN - TRAILER_LEN;
        if ceiling < MAX_PAYLOAD {
            ceiling
        } else {
            MAX_PAYLOAD
        }
    }
}

// ------------------------------------------------------------------- CRC

#[cfg(not(feature = "crc-nibble"))]
#[inline]
fn crc16_byte(crc: u16, b: u8) -> u16 {
    let mut crc = crc ^ ((b as u16) << 8);
    for _ in 0..8 {
        crc = if crc & 0x8000 != 0 {
            (crc << 1) ^ 0x1021
        } else {
            crc << 1
        };
    }
    crc
}

#[cfg(feature = "crc-nibble")]
const fn make_nibble_table() -> [u16; 16] {
    let mut table = [0u16; 16];
    let mut i = 0;
    while i < 16 {
        let mut crc = (i as u16) << 12;
        let mut j = 0;
        while j < 4 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
            j += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

/// 16-entry nibble table: 32 bytes of flash (zero RAM with `crc-nibble`).
#[cfg(feature = "crc-nibble")]
pub const CRC16_NIBBLE_TABLE: [u16; 16] = make_nibble_table();

#[cfg(feature = "crc-nibble")]
#[inline]
fn crc16_byte(crc: u16, b: u8) -> u16 {
    let mut crc = crc ^ ((b as u16) << 8);
    crc = (crc << 4) ^ CRC16_NIBBLE_TABLE[(crc >> 12) as usize];
    crc = (crc << 4) ^ CRC16_NIBBLE_TABLE[(crc >> 12) as usize];
    crc
}

/// Feed bytes into an existing CRC-16/CCITT-FALSE state (start at `0xFFFF`).
pub fn crc16_update(mut crc: u16, data: &[u8]) -> u16 {
    for &b in data {
        crc = crc16_byte(crc, b);
    }
    crc
}

/// CRC-16/CCITT-FALSE over `data`. Bitwise by default; the `crc-nibble`
/// feature swaps in a 32-byte `const` nibble table (same result, fewer
/// per-byte shifts).
pub fn crc16_ccitt(data: &[u8]) -> u16 {
    crc16_update(0xFFFF, data)
}

// ---------------------------------------------------------------- encode

/// Encode one frame into a caller-provided slice. Returns the byte count
/// (`HEADER_LEN + payload.len() + TRAILER_LEN`), or `None` when the payload
/// exceeds `MAX_PAYLOAD` or `out` is too small. Writes the cell id as `0`.
/// The CRC is computed in a single pass while the header/payload are written.
pub fn encode_into(kind: u8, epoch: u16, payload: &[u8], out: &mut [u8]) -> Option<usize> {
    encode_into_with_id(kind, 0, epoch, payload, out)
}

/// Like [`encode_into`] but writes `id` into the header cell-id byte
/// (offset 3), for the router/table path.
pub fn encode_into_with_id(
    kind: u8,
    id: u8,
    epoch: u16,
    payload: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    if payload.len() > MAX_PAYLOAD {
        return None;
    }
    let body = HEADER_LEN + payload.len();
    let n = body + TRAILER_LEN;
    if out.len() < n {
        return None;
    }
    out[0] = FRAME_MAGIC;
    out[1] = FRAME_VERSION;
    out[2] = kind;
    out[3] = id;
    out[4..6].copy_from_slice(&epoch.to_be_bytes());
    out[6] = payload.len() as u8;
    out[7] = 0; // reserved
    out[HEADER_LEN..body].copy_from_slice(payload);
    let crc = crc16_update(crc16_update(0xFFFF, &out[..HEADER_LEN]), payload);
    out[body..n].copy_from_slice(&crc.to_be_bytes());
    Some(n)
}

/// Encode one frame into a fixed 64-byte buffer. Returns the byte count
/// (`HEADER_LEN + payload.len() + TRAILER_LEN`), or `None` when the payload
/// exceeds `MAX_PAYLOAD`.
pub fn encode(kind: u8, epoch: u16, payload: &[u8], out: &mut [u8; MAX_FRAME]) -> Option<usize> {
    encode_into(kind, epoch, payload, &mut out[..])
}

/// Fixed-buffer encode with a cell id (see [`encode_into_with_id`]).
pub fn encode_with_id(
    kind: u8,
    id: u8,
    epoch: u16,
    payload: &[u8],
    out: &mut [u8; MAX_FRAME],
) -> Option<usize> {
    encode_into_with_id(kind, id, epoch, payload, &mut out[..])
}

/// Const-generic frame ceiling: encode into a `[u8; FRAME]` buffer, rejecting
/// payloads longer than [`max_payload_for::<FRAME>()`]. Use a smaller `FRAME`
/// for RS-485 or custom radios that do not carry a 64-byte CAN-FD payload.
pub fn encode_fixed<const FRAME: usize>(
    kind: u8,
    epoch: u16,
    payload: &[u8],
    out: &mut [u8; FRAME],
) -> Option<usize> {
    if payload.len() > max_payload_for::<FRAME>() {
        return None;
    }
    encode_into(kind, epoch, payload, &mut out[..])
}

// ---------------------------------------------------------------- decode

/// Decoded frame view into the input buffer. `id` is the header cell-id byte
/// at offset 3 (`0` for frames written by `encode`/`encode_into`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decoded<'a> {
    pub kind: u8,
    pub id: u8,
    pub epoch: u16,
    pub payload: &'a [u8],
}

/// Rich decode failure: names the check that failed and carries the offending
/// values for logic-analyser diagnostics. `BadLength` reports the declared
/// payload length and the actual frame buffer length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Buffer shorter than the 8-byte header + 2-byte trailer (cannot even
    /// hold an empty frame).
    TooShort { len: usize },
    /// Byte 0 is not `0xB1`.
    BadMagic(u8),
    /// Byte 1 is not the supported wire version `2`.
    BadVersion(u8),
    /// Declared payload length exceeds `MAX_PAYLOAD` (54).
    PayloadTooLong { declared: usize },
    /// Buffer length differs from `HEADER_LEN + declared + TRAILER_LEN`.
    BadLength { declared: usize, actual: usize },
    /// CRC-16 over header+payload does not match the trailer.
    /// `expected` is the computed CRC, `actual` is the stored trailer.
    BadCrc { expected: u16, actual: u16 },
    /// The payload shape does not match the cell kind (router path); or the
    /// cell id/kind does not match the bound slot.
    BadPayload,
    /// Router: no bound table slot matches `(kind, id)`.
    Unbound { kind: u8, id: u8 },
}

/// Decode exactly one frame with a rich error. Checks magic, version, payload
/// length, exact frame length, and CRC-16 (big-endian trailer).
pub fn decode_checked(buf: &[u8]) -> Result<Decoded<'_>, DecodeError> {
    if buf.len() < HEADER_LEN + TRAILER_LEN {
        return Err(DecodeError::TooShort { len: buf.len() });
    }
    if buf[0] != FRAME_MAGIC {
        return Err(DecodeError::BadMagic(buf[0]));
    }
    if buf[1] != FRAME_VERSION {
        return Err(DecodeError::BadVersion(buf[1]));
    }
    let len = buf[6] as usize;
    if len > MAX_PAYLOAD {
        return Err(DecodeError::PayloadTooLong { declared: len });
    }
    let total = HEADER_LEN + len + TRAILER_LEN;
    if buf.len() != total {
        return Err(DecodeError::BadLength {
            declared: len,
            actual: buf.len(),
        });
    }
    let body = HEADER_LEN + len;
    let expected = crc16_ccitt(&buf[..body]);
    let actual = u16::from_be_bytes([buf[body], buf[body + 1]]);
    if expected != actual {
        return Err(DecodeError::BadCrc { expected, actual });
    }
    Ok(Decoded {
        kind: buf[2],
        id: buf[3],
        epoch: u16::from_be_bytes([buf[4], buf[5]]),
        payload: &buf[HEADER_LEN..body],
    })
}

/// Decode exactly one frame, discarding the error detail. Rejects a wrong
/// magic/version, a payload length above `MAX_PAYLOAD`, any length mismatch
/// (truncation or trailing bytes), and any CRC-16 mismatch.
pub fn decode(buf: &[u8]) -> Option<Decoded<'_>> {
    decode_checked(buf).ok()
}

// ------------------------------------------------------- streaming decode

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecState {
    Header(usize),
    Payload(usize),
    Trailer(usize),
    Done,
}

/// Byte-at-a-time frame decoder for UART/ISR contexts. Feed one byte with
/// [`Decoder::push`]; when it returns `Ok(true)` a complete valid frame is
/// available from [`Decoder::decoded`]. The CRC is updated incrementally as
/// header and payload bytes arrive.
///
/// On any error the decoder resets and the offending byte is consumed; the
/// caller can keep pushing the next byte as the start of a new frame. A
/// successful frame stays readable until the next `push` (which restarts
/// assembly) or an explicit [`Decoder::reset`].
#[derive(Clone, Debug)]
pub struct Decoder {
    state: DecState,
    header: [u8; HEADER_LEN],
    payload: [u8; MAX_PAYLOAD],
    declared: usize,
    payload_len: usize,
    crc: u16,
    trailer: [u8; TRAILER_LEN],
}

impl Decoder {
    pub const fn new() -> Self {
        Self {
            state: DecState::Header(0),
            header: [0; HEADER_LEN],
            payload: [0; MAX_PAYLOAD],
            declared: 0,
            payload_len: 0,
            crc: 0xFFFF,
            trailer: [0; TRAILER_LEN],
        }
    }
    pub fn reset(&mut self) {
        *self = Self::new();
    }
    /// True after `push` returned `Ok(true)` until the next `push`/`reset`.
    pub fn is_complete(&self) -> bool {
        self.state == DecState::Done
    }
    /// The completed frame, or `None` while still assembling.
    pub fn decoded(&self) -> Option<Decoded<'_>> {
        if self.state == DecState::Done {
            Some(Decoded {
                kind: self.header[2],
                id: self.header[3],
                epoch: u16::from_be_bytes([self.header[4], self.header[5]]),
                payload: &self.payload[..self.declared],
            })
        } else {
            None
        }
    }
    /// Feed one byte. Returns `Ok(true)` when that byte completes a valid
    /// frame (`decoded()` is then `Some`), `Ok(false)` while more bytes are
    /// needed, or `Err(e)` after validating magic/version/length/CRC (the
    /// decoder resets so the caller can resume with the next byte).
    pub fn push(&mut self, byte: u8) -> Result<bool, DecodeError> {
        if self.state == DecState::Done {
            self.reset();
        }
        match self.state {
            DecState::Header(i) => {
                match i {
                    0 if byte != FRAME_MAGIC => {
                        self.reset();
                        return Err(DecodeError::BadMagic(byte));
                    }
                    1 if byte != FRAME_VERSION => {
                        self.reset();
                        return Err(DecodeError::BadVersion(byte));
                    }
                    6 => {
                        let declared = byte as usize;
                        if declared > MAX_PAYLOAD {
                            self.reset();
                            return Err(DecodeError::PayloadTooLong { declared });
                        }
                        self.declared = declared;
                    }
                    _ => {}
                }
                self.header[i] = byte;
                self.crc = crc16_update(self.crc, &[byte]);
                if i + 1 == HEADER_LEN {
                    self.payload_len = 0;
                    self.state = if self.declared == 0 {
                        DecState::Trailer(0)
                    } else {
                        DecState::Payload(0)
                    };
                } else {
                    self.state = DecState::Header(i + 1);
                }
                Ok(false)
            }
            DecState::Payload(i) => {
                self.payload[i] = byte;
                self.payload_len += 1;
                self.crc = crc16_update(self.crc, &[byte]);
                self.state = if self.payload_len == self.declared {
                    DecState::Trailer(0)
                } else {
                    DecState::Payload(i + 1)
                };
                Ok(false)
            }
            DecState::Trailer(i) => {
                self.trailer[i] = byte;
                if i + 1 == TRAILER_LEN {
                    let actual = u16::from_be_bytes(self.trailer);
                    if actual != self.crc {
                        let expected = self.crc;
                        self.reset();
                        return Err(DecodeError::BadCrc { expected, actual });
                    }
                    self.state = DecState::Done;
                    Ok(true)
                } else {
                    self.state = DecState::Trailer(i + 1);
                    Ok(false)
                }
            }
            DecState::Done => Ok(false),
        }
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}
