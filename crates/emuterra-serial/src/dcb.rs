//! The **DCB fields** of a serial line — the Windows side's half, written in
//! **ordinary Rust types** so that it can be tested on every platform.
//!
//! # Why this module is pure
//!
//! The Windows `DCB` is a struct of a dozen fields, half of them bit fields
//! packed into one `DWORD`. Building it is the part of the Windows port that
//! can be **wrong in a way nobody notices**: a parity code that is off by one,
//! a stop-bit code that means 1.5 instead of 2, a flow bit that is set when
//! the person asked for none.
//!
//! So the **fields** live here, in a module that has **no Windows API in it
//! at all** — no `windows-sys` type, no `unsafe`, no `cfg(windows)`. The
//! module is compiled on **every** platform, the round trip is a test that
//! runs on **Linux**, and the Windows module beside it only *fills in* the
//! struct the real API wants.
//!
//! # The rules
//!
//! 1. **The codes are the Win32 ones**, written out here with the header
//!    they come from (`winbase.h`), because the `DCB`'s own `Parity` and
//!    `StopBits` bytes use them.
//! 2. **The inverse is total**: every field this module can produce comes
//!    back to a [`LineSettings`] — the parity code, the stop bits, the data
//!    bits and the flow control all survive the round trip.
//! 3. **The flow bits are named**, not a number: `fOutxCtsFlow` is
//!    `outx_cts_flow` here, and the `DWORD` the API wants is packed from
//!    those names by [`DcbFields::flags`].

use crate::settings::{FlowControl, LineSettings, Parity};

/// The `DCB.Parity` codes — the byte `winbase.h` documents as
/// *"0-4=None,Odd,Even,Mark,Space"*.
pub const DCB_PARITY_NONE: u8 = 0;
/// The `DCB.Parity` code for **odd** parity.
pub const DCB_PARITY_ODD: u8 = 1;
/// The `DCB.Parity` code for **even** parity.
pub const DCB_PARITY_EVEN: u8 = 2;

/// The `DCB.StopBits` code for **one** stop bit.
pub const DCB_STOP_BITS_ONE: u8 = 0;
/// The `DCB.StopBits` code for **one and a half** stop bits.
pub const DCB_STOP_BITS_ONE_POINT_FIVE: u8 = 1;
/// The `DCB.StopBits` code for **two** stop bits.
pub const DCB_STOP_BITS_TWO: u8 = 2;

/// The `fRtsControl` code that **disables** the RTS line.
pub const RTS_CONTROL_DISABLE: u8 = 0;
/// The `fRtsControl` code that **enables** the RTS line.
pub const RTS_CONTROL_ENABLE: u8 = 1;
/// The `fRtsControl` code that makes RTS **handshake**.
pub const RTS_CONTROL_HANDSHAKE: u8 = 2;

/// The `fDtrControl` code that **disables** the DTR line.
pub const DTR_CONTROL_DISABLE: u8 = 0;
/// The `fDtrControl` code that **enables** the DTR line.
pub const DTR_CONTROL_ENABLE: u8 = 1;
/// The `fDtrControl` code that makes DTR **handshake**.
pub const DTR_CONTROL_HANDSHAKE: u8 = 2;

/// The bit of the `DWORD` that says the line carries **binary** data.
///
/// A serial line carries eight-bit bytes with no eighth bit to strip, so the
/// bit is always set — `winbase.h` calls the field `fBinary` and a `DCB`
/// that leaves it clear asks for seven-bit data in a byte.
pub const DCB_FLAG_BINARY: u32 = 1 << 0;
/// The bit of the `DWORD` that says a **parity bit** is used.
pub const DCB_FLAG_PARITY: u32 = 1 << 1;
/// The bit of the `DWORD` that turns on **CTS handshaking** on output.
pub const DCB_FLAG_OUTX_CTS_FLOW: u32 = 1 << 2;
/// The bit of the `DWORD` that turns on **DSR handshaking** on output.
pub const DCB_FLAG_OUTX_DSR_FLOW: u32 = 1 << 3;
/// The bit of the `DWORD` that says the **DSR** line is sensitive.
pub const DCB_FLAG_DSR_SENSITIVITY: u32 = 1 << 6;
/// The bit of the `DWORD` that turns on **XON/XOFF** on output.
pub const DCB_FLAG_OUT_X: u32 = 1 << 8;
/// The bit of the `DWORD` that turns on **XON/XOFF** on input.
pub const DCB_FLAG_IN_X: u32 = 1 << 9;
/// The mask of the two bits that hold the **DTR** control code.
pub const DCB_FLAG_DTR_CONTROL: u32 = 0b11 << 4;
/// The mask of the two bits that hold the **RTS** control code.
pub const DCB_FLAG_RTS_CONTROL: u32 = 0b11 << 12;

/// The parity of a line, in the `DCB`'s own vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DcbParity {
    /// No parity bit — `NOPARITY`.
    None,
    /// An odd parity bit — `ODDPARITY`.
    Odd,
    /// An even parity bit — `EVENPARITY`.
    Even,
}

impl DcbParity {
    /// The `DCB.Parity` byte of this parity.
    pub fn code(self) -> u8 {
        match self {
            DcbParity::None => DCB_PARITY_NONE,
            DcbParity::Odd => DCB_PARITY_ODD,
            DcbParity::Even => DCB_PARITY_EVEN,
        }
    }

    /// The parity of a `DCB.Parity` byte.
    ///
    /// A code this crate does not know (`MARKPARITY` and `SPACEPARITY` are
    /// in the header and are **not** in the schema) is **no parity** — the
    /// schema has no word for them, so a line with one is a line whose
    /// parity this program cannot express.
    pub fn from_code(code: u8) -> DcbParity {
        match code {
            DCB_PARITY_ODD => DcbParity::Odd,
            DCB_PARITY_EVEN => DcbParity::Even,
            _ => DcbParity::None,
        }
    }
}

/// The stop bits of a line, in the `DCB`'s own vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DcbStopBits {
    /// One stop bit — the code `0`.
    One,
    /// One and a half stop bits — `ONE5STOPBITS`.
    OnePointFive,
    /// Two stop bits — `TWOSTOPBITS`.
    Two,
}

impl DcbStopBits {
    /// The `DCB.StopBits` byte of these stop bits.
    pub fn code(self) -> u8 {
        match self {
            DcbStopBits::One => DCB_STOP_BITS_ONE,
            DcbStopBits::OnePointFive => DCB_STOP_BITS_ONE_POINT_FIVE,
            DcbStopBits::Two => DCB_STOP_BITS_TWO,
        }
    }

    /// The stop bits of a `DCB.StopBits` byte.
    pub fn from_code(code: u8) -> DcbStopBits {
        match code {
            DCB_STOP_BITS_ONE_POINT_FIVE => DcbStopBits::OnePointFive,
            DCB_STOP_BITS_TWO => DcbStopBits::Two,
            _ => DcbStopBits::One,
        }
    }
}

/// The **flow control** of a line, as the `DCB`'s flag names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DcbFlow {
    /// `fOutxCtsFlow` — CTS handshaking on output.
    pub outx_cts_flow: bool,
    /// `fOutxDsrFlow` — DSR handshaking on output.
    pub outx_dsr_flow: bool,
    /// `fDsrSensitivity` — the DSR line is sensitive.
    pub dsr_sensitivity: bool,
    /// `fOutX` — output XON/XOFF.
    pub out_x: bool,
    /// `fInX` — input XON/XOFF.
    pub in_x: bool,
    /// `fRtsControl` — 0 disable, 1 enable, 2 handshake.
    pub rts_control: u8,
    /// `fDtrControl` — 0 disable, 1 enable, 2 handshake.
    pub dtr_control: u8,
}

impl DcbFlow {
    /// The flow control of a line that has **none**.
    ///
    /// RTS is **off** (a person who asked for no handshake wants no
    /// handshake) and DTR is **on** (a device that is powered by DTR would
    /// otherwise go to sleep the moment the port opened).
    pub fn none() -> DcbFlow {
        DcbFlow {
            outx_cts_flow: false,
            outx_dsr_flow: false,
            dsr_sensitivity: false,
            out_x: false,
            in_x: false,
            rts_control: RTS_CONTROL_DISABLE,
            dtr_control: DTR_CONTROL_ENABLE,
        }
    }

    /// The `DWORD` of flow bits the API wants.
    ///
    /// The bit positions are the ones `winbase.h` gives the `DCB`'s bit
    /// fields, packed from the least significant bit up in the order the
    /// header declares them.
    pub fn flags(&self) -> u32 {
        let mut flags = 0;
        if self.outx_cts_flow {
            flags |= DCB_FLAG_OUTX_CTS_FLOW;
        }
        if self.outx_dsr_flow {
            flags |= DCB_FLAG_OUTX_DSR_FLOW;
        }
        if self.dsr_sensitivity {
            flags |= DCB_FLAG_DSR_SENSITIVITY;
        }
        if self.out_x {
            flags |= DCB_FLAG_OUT_X;
        }
        if self.in_x {
            flags |= DCB_FLAG_IN_X;
        }
        flags |= ((self.dtr_control as u32) & 0b11) << 4;
        flags |= ((self.rts_control as u32) & 0b11) << 12;
        flags
    }

    /// The flow bits of a `DWORD` the API read back.
    pub fn from_flags(flags: u32) -> DcbFlow {
        DcbFlow {
            outx_cts_flow: flags & DCB_FLAG_OUTX_CTS_FLOW != 0,
            outx_dsr_flow: flags & DCB_FLAG_OUTX_DSR_FLOW != 0,
            dsr_sensitivity: flags & DCB_FLAG_DSR_SENSITIVITY != 0,
            out_x: flags & DCB_FLAG_OUT_X != 0,
            in_x: flags & DCB_FLAG_IN_X != 0,
            rts_control: ((flags & DCB_FLAG_RTS_CONTROL) >> 12) as u8,
            dtr_control: ((flags & DCB_FLAG_DTR_CONTROL) >> 4) as u8,
        }
    }
}

/// The **fields** of a `DCB`, in ordinary Rust types.
///
/// This is what [`dcb_fields`] produces and what the Windows module fills
/// into the real struct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DcbFields {
    /// `DCB.BaudRate` — the speed in bits per second.
    pub baud_rate: u32,
    /// `DCB.ByteSize` — the number of data bits (5…8).
    pub byte_size: u8,
    /// The parity of the line.
    pub parity: DcbParity,
    /// The stop bits of the line.
    pub stop_bits: DcbStopBits,
    /// The flow control of the line.
    pub flow: DcbFlow,
}

impl DcbFields {
    /// The `DWORD` of flags the API wants — the parity bit, the binary bit
    /// and the flow bits, packed.
    pub fn flags(&self) -> u32 {
        let mut flags = DCB_FLAG_BINARY;
        if self.parity != DcbParity::None {
            flags |= DCB_FLAG_PARITY;
        }
        flags | self.flow.flags()
    }

    /// The fields of a `DCB` the API read back.
    pub fn from_raw(
        baud_rate: u32,
        byte_size: u8,
        parity: u8,
        stop_bits: u8,
        flags: u32,
    ) -> DcbFields {
        DcbFields {
            baud_rate,
            byte_size,
            parity: DcbParity::from_code(parity),
            stop_bits: DcbStopBits::from_code(stop_bits),
            flow: DcbFlow::from_flags(flags),
        }
    }
}

/// The `DCB` fields of a set of **line settings**.
///
/// The five keys of the schema (`serial.baud`, `serial.parity`,
/// `serial.data_bits`, `serial.stop_bits`, `serial.flow_control`) are the
/// five fields of a `DCB`, and this is where they meet.
pub fn dcb_fields(settings: &LineSettings) -> DcbFields {
    DcbFields {
        baud_rate: settings.baud,
        byte_size: settings.data_bits,
        parity: match settings.parity {
            Parity::None => DcbParity::None,
            Parity::Even => DcbParity::Even,
            Parity::Odd => DcbParity::Odd,
        },
        stop_bits: if settings.stop_bits >= 2 {
            DcbStopBits::Two
        } else {
            DcbStopBits::One
        },
        flow: match settings.flow {
            FlowControl::None => DcbFlow::none(),
            FlowControl::RtsCts => DcbFlow {
                outx_cts_flow: true,
                outx_dsr_flow: true,
                dsr_sensitivity: true,
                out_x: false,
                in_x: false,
                rts_control: RTS_CONTROL_HANDSHAKE,
                dtr_control: DTR_CONTROL_HANDSHAKE,
            },
            FlowControl::XonXoff => DcbFlow {
                outx_cts_flow: false,
                outx_dsr_flow: false,
                dsr_sensitivity: false,
                out_x: true,
                in_x: true,
                rts_control: RTS_CONTROL_ENABLE,
                dtr_control: DTR_CONTROL_ENABLE,
            },
        },
    }
}

/// The **line settings** of a set of `DCB` fields — the inverse of
/// [`dcb_fields`].
///
/// Every field this crate can produce comes back: the parity code, the stop
/// bits, the data bits and the flow control all survive the round trip.
pub fn line_settings_of(fields: &DcbFields) -> LineSettings {
    LineSettings {
        baud: fields.baud_rate,
        parity: match fields.parity {
            DcbParity::None => Parity::None,
            DcbParity::Odd => Parity::Odd,
            DcbParity::Even => Parity::Even,
        },
        data_bits: fields.byte_size,
        stop_bits: match fields.stop_bits {
            DcbStopBits::One => 1,
            DcbStopBits::OnePointFive => 1,
            DcbStopBits::Two => 2,
        },
        flow: if fields.flow.out_x && fields.flow.in_x {
            FlowControl::XonXoff
        } else if fields.flow.outx_cts_flow {
            FlowControl::RtsCts
        } else {
            FlowControl::None
        },
    }
}
