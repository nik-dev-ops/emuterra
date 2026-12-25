//! The **line settings** of a serial port — the baud, the parity, the data
//! bits, the stop bits and the flow control — read out of the schema.
//!
//! **Every number comes from `settings.toml` and from nowhere else**: a key
//! that is absent falls back to the **schema's own** default, and a value that
//! is out of the schema's own range is clamped to it — so this module holds
//! **no copy of a default** that could drift away from the schema's.
//!
//! The **summary** is the text a person recognises: `"115200 8N1"` — the baud,
//! the data bits, the parity and the stop bits, in that order.

use emuterra_session::defaults::spec_for;
use emuterra_session::settings::Settings;

/// The **parity** of a line.
///
/// The three words are the schema's own (`serial.parity`): `none`, `even` and
/// `odd`. A word the schema does not hold cannot reach this type through
/// `Settings::load` — the schema refuses it and drops the key — so the
/// fallback here is the schema's default and not a second opinion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parity {
    /// No parity bit (`PARENB` off).
    None,
    /// An even parity bit.
    Even,
    /// An odd parity bit.
    Odd,
}

impl Parity {
    /// The letter the summary prints: `N`, `E` or `O`.
    ///
    /// The letter is the convention every serial program uses, and the summary
    /// is `"115200 8N1"` — the form a person reads in a device's manual.
    pub fn letter(self) -> char {
        match self {
            Parity::None => 'N',
            Parity::Even => 'E',
            Parity::Odd => 'O',
        }
    }

    /// The parity of a word of the schema's own vocabulary.
    ///
    /// An unknown word is **no parity**: the schema has already refused it and
    /// said so, and a port opened with a parity the person did not ask for is
    /// worse than one opened without it.
    pub fn from_word(word: &str) -> Parity {
        match word {
            "even" => Parity::Even,
            "odd" => Parity::Odd,
            _ => Parity::None,
        }
    }
}

/// The **flow control** of a line.
///
/// The three words are the schema's own (`serial.flow_control`): `none`,
/// `rts/cts` and `xon/xoff`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowControl {
    /// No flow control.
    None,
    /// The hardware handshake (`CRTSCTS` on Unix, `DTR_CONTROL`/`RTS_CONTROL`
    /// on Windows).
    RtsCts,
    /// The software handshake (`IXON`/`IXOFF` on Unix).
    XonXoff,
}

impl FlowControl {
    /// The flow control of a word of the schema's own vocabulary.
    ///
    /// An unknown word is **no flow control**: the schema has already refused
    /// it, and a port that silently drops what the device sends because the
    /// handshake was on nobody's behalf is a fault nobody can diagnose.
    pub fn from_word(word: &str) -> FlowControl {
        match word {
            "rts/cts" => FlowControl::RtsCts,
            "xon/xoff" => FlowControl::XonXoff,
            _ => FlowControl::None,
        }
    }
}

/// The **line settings** of a serial port.
///
/// The five fields are the five keys of the schema, and nothing else: a serial
/// line is a baud, a number of data bits, a parity, a number of stop bits and
/// a flow control — the terms of the protocol itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSettings {
    /// `serial.baud` — the speed, in bits per second.
    pub baud: u32,
    /// `serial.parity` — the parity bit.
    pub parity: Parity,
    /// `serial.data_bits` — the number of data bits (5…8).
    pub data_bits: u8,
    /// `serial.stop_bits` — the number of stop bits (1 or 2).
    pub stop_bits: u8,
    /// `serial.flow_control` — the handshake.
    pub flow: FlowControl,
}

impl LineSettings {
    /// **Reads the five keys out of the settings.**
    ///
    /// A key that is absent falls back to the schema's own default, and a
    /// value out of the schema's own range is clamped to it — so the crate
    /// cannot hold a setting the schema has already refused.
    pub fn from_settings(settings: &Settings) -> LineSettings {
        LineSettings {
            baud: baud_of(settings),
            parity: Parity::from_word(settings.str_or_default("serial.parity")),
            data_bits: bits_of(settings, "serial.data_bits"),
            stop_bits: bits_of(settings, "serial.stop_bits"),
            flow: FlowControl::from_word(settings.str_or_default("serial.flow_control")),
        }
    }

    /// **The line a person recognises**: `"115200 8N1"`.
    ///
    /// The baud, the data bits, the parity and the stop bits, in that order —
    /// the order every device's manual writes them in. It is the text the
    /// status bar shows and the text the shell's `emt serial` prints.
    pub fn summary(&self) -> String {
        format!(
            "{} {}{}{}",
            self.baud,
            self.data_bits,
            self.parity.letter(),
            self.stop_bits
        )
    }
}

/// The baud, as a `u32`.
///
/// The schema's own range is the range here, and a value the schema refused
/// cannot arrive — but a `Settings` built by hand (a test, a profile) can hold
/// one, and a negative baud is not a baud.
fn baud_of(settings: &Settings) -> u32 {
    let value = settings.int_or_default("serial.baud");
    let clamped = clamp_to_schema("serial.baud", value);
    u32::try_from(clamped).unwrap_or(0)
}

/// A number of bits, as a `u8`, clamped to the schema's own range.
///
/// The clamp is the schema's range and not a literal here: `serial.data_bits`
/// admits **five to eight** bits and `serial.stop_bits` **one or two**, and
/// both facts live in `defaults.rs` — a second copy of them would be a second
/// answer to "how many bits may this line have".
fn bits_of(settings: &Settings, key: &str) -> u8 {
    let value = settings.int_or_default(key);
    let clamped = clamp_to_schema(key, value);
    u8::try_from(clamped).unwrap_or(0)
}

/// Clamps a number to the **schema's own** range for `key`.
///
/// The schema is the rule: A key the schema does not know has no range, so the value
/// is handed back as it is.
///
/// It is `pub(crate)` because the session model's delay (`serial.reconnect_delay_ms`)
/// is a number of milliseconds with a schema range like any other, and the
/// module that reads it must not hold a second copy of that range.
pub(crate) fn clamp_to_schema(key: &str, value: i64) -> i64 {
    let Some(spec) = spec_for(key) else {
        return value;
    };
    let min = spec.min.map(|m| m as i64).unwrap_or(i64::MIN);
    let max = spec.max.map(|m| m as i64).unwrap_or(i64::MAX);
    value.clamp(min, max)
}
