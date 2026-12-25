//! The **DCB half**, as tests — every one of them runs on **every**
//! platform, because the half they test is pure.
//!
//! * `the_dcb_fields_are_the_line_settings` — the five keys of the schema
//!   are the five fields of a `DCB`, and the mapping is the one a person
//!   would write down;
//! * `the_dcb_round_trips` — the fields and their inverse lose nothing;
//! * `com10_and_above_get_the_device_prefix` — a `COM` port is opened by
//!   `\\.\COMn`, and the prefix is what makes `COM10` work.

use emuterra_serial::dcb::{
    dcb_fields, line_settings_of, DcbFlow, DcbParity, DcbStopBits, DCB_PARITY_EVEN, DCB_PARITY_ODD,
    DCB_STOP_BITS_ONE, DCB_STOP_BITS_TWO, RTS_CONTROL_DISABLE, RTS_CONTROL_ENABLE,
    RTS_CONTROL_HANDSHAKE,
};
use emuterra_serial::ports::windows_device_path;
use emuterra_serial::{FlowControl, LineSettings, Parity};

/// The line the tests use: 115200 baud, 8 data bits, no parity, one stop
/// bit, no handshake.
fn line() -> LineSettings {
    LineSettings {
        baud: 115200,
        parity: Parity::None,
        data_bits: 8,
        stop_bits: 1,
        flow: FlowControl::None,
    }
}

/// The five keys of the schema are the five fields of a `DCB`.
#[test]
fn the_dcb_fields_are_the_line_settings() {
    let fields = dcb_fields(&line());
    assert_eq!(fields.baud_rate, 115200, "the speed");
    assert_eq!(fields.byte_size, 8, "the data bits");
    assert_eq!(fields.parity, DcbParity::None, "the parity");
    assert_eq!(fields.stop_bits, DcbStopBits::One, "the stop bits");

    // The parity: **odd is odd** and **even is even** — the two codes are
    // one apart, and a mapping that swapped them would be a port that
    // checks the wrong parity bit.
    let odd = dcb_fields(&LineSettings {
        parity: Parity::Odd,
        ..line()
    });
    assert_eq!(odd.parity, DcbParity::Odd);
    assert_eq!(odd.parity.code(), DCB_PARITY_ODD);
    assert_ne!(odd.parity.code(), DCB_PARITY_EVEN);

    let even = dcb_fields(&LineSettings {
        parity: Parity::Even,
        ..line()
    });
    assert_eq!(even.parity, DcbParity::Even);
    assert_eq!(even.parity.code(), DCB_PARITY_EVEN);

    // The stop bits: two is two, and one is one — not the 1.5 code.
    let two = dcb_fields(&LineSettings {
        stop_bits: 2,
        ..line()
    });
    assert_eq!(two.stop_bits, DcbStopBits::Two);
    assert_eq!(two.stop_bits.code(), DCB_STOP_BITS_TWO);
    assert_eq!(dcb_fields(&line()).stop_bits.code(), DCB_STOP_BITS_ONE);

    // The handshake: no handshake means no handshake bit.
    assert!(!fields.flow.outx_cts_flow, "no CTS handshaking");
    assert!(!fields.flow.out_x, "no XON/XOFF");
    assert_eq!(fields.flow.rts_control, RTS_CONTROL_DISABLE);

    // The hardware handshake turns the two bits on.
    let rts = dcb_fields(&LineSettings {
        flow: FlowControl::RtsCts,
        ..line()
    });
    assert!(rts.flow.outx_cts_flow, "CTS handshaking");
    assert!(rts.flow.dsr_sensitivity, "the DSR line is sensitive");
    assert_eq!(rts.flow.rts_control, RTS_CONTROL_HANDSHAKE);

    // The software handshake turns the two X bits on.
    let xon = dcb_fields(&LineSettings {
        flow: FlowControl::XonXoff,
        ..line()
    });
    assert!(xon.flow.out_x, "output XON/XOFF");
    assert!(xon.flow.in_x, "input XON/XOFF");
    assert_eq!(xon.flow.rts_control, RTS_CONTROL_ENABLE);
}

/// The fields and their inverse lose nothing.
#[test]
fn the_dcb_round_trips() {
    for settings in [
        line(),
        LineSettings {
            parity: Parity::Odd,
            ..line()
        },
        LineSettings {
            parity: Parity::Even,
            ..line()
        },
        LineSettings {
            data_bits: 7,
            stop_bits: 2,
            ..line()
        },
        LineSettings {
            flow: FlowControl::RtsCts,
            ..line()
        },
        LineSettings {
            flow: FlowControl::XonXoff,
            ..line()
        },
    ] {
        let fields = dcb_fields(&settings);
        assert_eq!(
            line_settings_of(&fields),
            settings,
            "the line settings survive the round trip"
        );
        assert_eq!(
            dcb_fields(&line_settings_of(&fields)),
            fields,
            "the fields survive the round trip"
        );
    }

    // The flow bits survive the packing too: the `DWORD` the API wants
    // carries the same names the fields do.
    let flow = DcbFlow {
        outx_cts_flow: true,
        outx_dsr_flow: true,
        dsr_sensitivity: true,
        out_x: false,
        in_x: false,
        rts_control: RTS_CONTROL_HANDSHAKE,
        dtr_control: RTS_CONTROL_HANDSHAKE,
    };
    assert_eq!(DcbFlow::from_flags(flow.flags()), flow);
}

/// A `COM` port is opened by `\\.\COMn` — the prefix is what makes
/// `COM10` work.
#[test]
fn com10_and_above_get_the_device_prefix() {
    assert_eq!(windows_device_path("COM1"), r"\\.\COM1");
    assert_eq!(windows_device_path("COM9"), r"\\.\COM9");
    assert_eq!(windows_device_path("COM10"), r"\\.\COM10");
    assert_eq!(windows_device_path("COM42"), r"\\.\COM42");

    // The prefix is **always** there — a `COM` port is a device, not a
    // file in the working directory.
    for name in ["COM1", "COM10", "COM255"] {
        let path = windows_device_path(name);
        assert!(
            path.starts_with(r"\\.\"),
            "the device path of {name} carries the prefix: {path}"
        );
        assert!(
            path.ends_with(name),
            "the device path of {name} ends with it"
        );
    }
}
