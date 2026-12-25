//! The **Windows half** of the serial port — a `COM` device over
//! `windows-sys`.
//!
//! # The three rules of this module
//!
//! 1. **The device prefix is always there.** A `COM` port is opened by
//!    `\\.\COMn` — and the prefix is what makes `COM10` work: without it
//!    the system looks for a *file* called `COM10` in the working
//!    directory. The path is built by
//!    [`windows_device_path`](crate::ports::windows_device_path), so there
//!    is one answer to "how is a `COM` port opened" and not two.
//! 2. **The `DCB` is built by the pure half.** The fields and their
//!    inverse live in [`crate::dcb`], which has no Windows API in it; this
//!    module only *fills in* the struct the API wants.
//! 3. **Every `unsafe` block carries a `// SAFETY:` line** that says why it
//!    is sound.
//!
//! # The two halves
//!
//! The **port** ([`WindowsPort`]) is a byte stream with a line in force on
//! it.

#![allow(unsafe_code)]

use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::sync::Arc;
use std::time::Duration;

use windows_sys::Win32::Devices::Communication::{
    COMMTIMEOUTS, DCB, EVENPARITY, NOPARITY, ODDPARITY, ONESTOPBIT, TWOSTOPBITS,
};
use windows_sys::Win32::Foundation::{
    ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, OPEN_EXISTING};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};

use crate::dcb::{dcb_fields, DcbFields};
use crate::port::{PortError, SerialPort};
use crate::ports::{enumerate_windows, Listing, Port};
use crate::settings::LineSettings;
use crate::writer::{WriteQueue, DEFAULT_CAPACITY};

/// **The `XON` character** — `^S` (`DC1`), the byte that says "go on".
///
/// The `winbase.h` default, and the byte every other program on this
/// machine sends. A `DCB` that leaves it at zero asks a device for a
/// handshake byte of `NUL`.
const DCB_XON_CHAR: i8 = 0x11;
/// **The `XOFF` character** — `^Q` (`DC3`), the byte that says "stop".
const DCB_XOFF_CHAR: i8 = 0x13;
/// **The end-of-file character** — `^Z` (`SUB`).
const DCB_EOF_CHAR: i8 = 0x1a;
/// **The event character** — the byte that raises an event.
const DCB_EVT_CHAR: i8 = 0x00;
/// **The parity-error character** — the byte a bad byte is replaced with.
const DCB_ERROR_CHAR: i8 = 0x00;
/// **The input buffer limit** the software handshake counts in.
const DCB_XON_LIMIT: u16 = 2048;
/// **The free-buffer limit** the software handshake counts in.
const DCB_XOFF_LIMIT: u16 = 2048;

/// **How long a single write may take**, in milliseconds.
///
/// The `COMMTIMEOUTS` contract says that a write timeout of **zero** is *no
/// timeout at all*: the write waits for as long as the device says it will.
/// The window's frame loop is the thread that asks, so an unbounded write is
/// a frozen window — and the write happens on the queue's **worker** thread,
/// where waiting is the point. Even there the wait must end: the device is
/// not ours to command, and a device that never takes a byte must not hold a
/// thread for ever.
///
/// A second of waiting is long enough for any line at any speed a person
/// configures, and short enough that a stuck device is reported rather than
/// waited on.
const WRITE_TIMEOUT_MS: u32 = 1000;

/// **How long a flush waits** for the queue to empty, in milliseconds.
///
/// The flush is what the command line's `serial send` asks for before it
/// closes the port: the bytes must be **on the device**, not in a queue that
/// is about to be dropped.
const FLUSH_TIMEOUT_MS: u64 = 5_000;

/// A **serial port** on a Windows machine.
///
/// The port owns the handle and closes it when it is dropped.
///
/// # The writes go through a queue
///
/// The port's **write** is handed to a [`WriteQueue`] — a bounded buffer with
/// a worker thread of its own — and the write that waits for the device
/// happens **there**. The window's frame loop asks for the bytes and gets
/// them; it is never held by a device that stopped taking output.
///
/// The **read** stays on the calling thread: it is a poll that returns at once
/// with the bytes that are there, so it cannot wait for anything.
pub struct WindowsPort {
    /// The device's handle — the port itself.
    ///
    /// It is shared with the writer's worker, so the handle outlives the
    /// port until the worker has left the device it was writing to.
    handle: Arc<OwnedHandle>,
    /// The name the port was opened by: `COM3`.
    name: String,
    /// The settings the port was last configured with.
    settings: LineSettings,
    /// The **write queue** — the bounded path to the device.
    writer: WriteQueue,
}

impl WindowsPort {
    /// **Opens a port** and applies the line settings to it.
    ///
    /// The name is a person's name for the port (`COM3`); the device is
    /// opened by `\\.\COM3`, always with the prefix.
    ///
    /// # Errors
    ///
    /// * [`PortError::Open`] — the device could not be opened; the
    ///   system's own reason is in the error.
    /// * [`PortError::Configure`] — the device was opened but the line could
    ///   not be applied.
    pub fn open(name: &str, settings: &LineSettings) -> Result<WindowsPort, PortError> {
        let path = crate::ports::windows_device_path(name);
        let wide = to_wide(&path);

        // SAFETY: `wide` is a NUL-terminated wide string that outlives the
        // call, the access and share modes are the ones a serial port wants
        // (read and write, and **not** shared — two programs on one serial
        // line is never what a person means), and the disposition is
        // `OPEN_EXISTING` — a `COM` port is opened, never created.
        //
        // **The handle is not opened for overlapped I/O**, and that is the
        // whole of the read rule. An overlapped read on a `COM` port is
        // **pending until the device sends something**, and the wait for it
        // is the handle's own signal — so a port with nothing on the line
        // blocks the thread that asked, forever. The window's frame loop is
        // that thread: the read froze the window, and the only way out was
        // to kill it.
        //
        // The plain handle plus `ReadIntervalTimeout = MAXDWORD` (see
        // [`WindowsPort::apply`]) gives the read the other shape: it returns
        // **at once** with the bytes that are there, or with none.
        let raw = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            return Err(PortError::Open {
                name: name.to_string(),
                reason: last_error(),
            });
        }
        // SAFETY: `raw` is a fresh handle from `CreateFileW`, and
        // `OwnedHandle` takes the ownership of it and closes it on drop.
        let handle = Arc::new(unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) });

        // The **write queue** gets a handle of its own — the same one, shared
        // — so the worker can write while the window reads.
        let writer = WriteQueue::new(
            HandleWriter {
                handle: Arc::clone(&handle),
            },
            DEFAULT_CAPACITY,
        );

        let mut port = WindowsPort {
            handle,
            name: name.to_string(),
            settings: *settings,
            writer,
        };
        port.apply(settings)?;
        Ok(port)
    }

    /// **The line the device is actually in.**
    ///
    /// Read back from the device with `GetCommState` — the device is the
    /// authority, and the driver may have changed the line.
    pub fn device_settings(&self) -> LineSettings {
        let mut dcb = DCB::default();
        // SAFETY: `dcb` is a `DCB` of the right size and the handle is
        // open; `GetCommState` fills the structure in.
        let ok = unsafe {
            windows_sys::Win32::Devices::Communication::GetCommState(self.raw(), &mut dcb)
        };
        if ok == 0 {
            return self.settings;
        }
        let fields = DcbFields::from_raw(
            dcb.BaudRate,
            dcb.ByteSize,
            dcb.Parity,
            dcb.StopBits,
            dcb._bitfield,
        );
        crate::dcb::line_settings_of(&fields)
    }

    /// The device's handle, as the API wants it.
    fn raw(&self) -> HANDLE {
        self.handle.as_raw_handle() as HANDLE
    }

    /// Applies the line settings to the device.
    fn apply(&mut self, settings: &LineSettings) -> Result<(), PortError> {
        let fields = dcb_fields(settings);

        let mut dcb = DCB::default();
        dcb.DCBlength = std::mem::size_of::<DCB>() as u32;
        dcb.BaudRate = fields.baud_rate;
        dcb.ByteSize = fields.byte_size;
        dcb.Parity = match fields.parity {
            crate::dcb::DcbParity::None => NOPARITY,
            crate::dcb::DcbParity::Odd => ODDPARITY,
            crate::dcb::DcbParity::Even => EVENPARITY,
        };
        dcb.StopBits = match fields.stop_bits {
            crate::dcb::DcbStopBits::One => ONESTOPBIT,
            crate::dcb::DcbStopBits::OnePointFive => 1,
            crate::dcb::DcbStopBits::Two => TWOSTOPBITS,
        };
        dcb._bitfield = fields.flags();

        // **The control characters are the device's own defaults, and a
        // device that refuses them refuses the port.**
        //
        // `XonChar`, `XoffChar`, `EofChar` and `EvtChar` are the bytes the
        // line uses for the software handshake and for the end of a file.
        // A `DCB` that leaves them at zero asks a device for a handshake
        // character of `NUL` — and **the HHD driver refuses that** with
        // `ERROR_INVALID_PARAMETER` ("the parameter is incorrect"), so the
        // port never opens at all. The same `DCB` with the characters the
        // `winbase.h` defaults name (`^S`, `^Q`, `^Z`) is accepted, and the
        // bytes are the ones every other program on this machine sends.
        //
        // The limits are the buffer sizes the handshake counts in, and they
        // are the same ones the driver would have chosen for itself.
        dcb.XonChar = DCB_XON_CHAR;
        dcb.XoffChar = DCB_XOFF_CHAR;
        dcb.EofChar = DCB_EOF_CHAR;
        dcb.EvtChar = DCB_EVT_CHAR;
        dcb.ErrorChar = DCB_ERROR_CHAR;
        dcb.XonLim = DCB_XON_LIMIT;
        dcb.XoffLim = DCB_XOFF_LIMIT;

        // SAFETY: `dcb` is a fully built `DCB` and the handle is open;
        // `SetCommState` only reads the structure.
        let ok =
            unsafe { windows_sys::Win32::Devices::Communication::SetCommState(self.raw(), &dcb) };
        if ok == 0 {
            return Err(PortError::Configure {
                what: format!("the line settings of {}", self.name),
                reason: last_error(),
            });
        }

        // The timeouts: a read returns **at once** with the bytes that are
        // there, and a write waits at most [`WRITE_TIMEOUT_MS`].
        //
        // `ReadIntervalTimeout = MAXDWORD` is the documented way to say
        // "**poll**": with the two total timeouts at zero, the read returns
        // immediately — with the bytes that arrived, or with none. A zero
        // interval instead means "**wait for a byte**", and the read of a
        // quiet device then never returns: the frame loop that asked for it
        // waits forever.
        //
        // The **write** timeout is not zero, and that is the point: a write
        // timeout of zero is *no timeout at all*, so a device that stopped
        // taking output held the writer for as long as it liked. The write
        // happens on the queue's worker thread, so the window is free either
        // way — and the timeout is what turns a device that never takes a
        // byte into an **error a person is told about** instead of a thread
        // that waits for ever.
        let timeouts = COMMTIMEOUTS {
            ReadIntervalTimeout: u32::MAX,
            ReadTotalTimeoutMultiplier: 0,
            ReadTotalTimeoutConstant: 0,
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: WRITE_TIMEOUT_MS,
        };
        // SAFETY: `timeouts` is a `COMMTIMEOUTS` of the right size and the
        // handle is open; `SetCommTimeouts` only reads the structure.
        let ok = unsafe {
            windows_sys::Win32::Devices::Communication::SetCommTimeouts(self.raw(), &timeouts)
        };
        if ok == 0 {
            return Err(PortError::Configure {
                what: format!("the timeouts of {}", self.name),
                reason: last_error(),
            });
        }
        self.settings = *settings;
        Ok(())
    }
}

impl SerialPort for WindowsPort {
    /// The line the device is in — read back from the device.
    fn settings(&self) -> LineSettings {
        self.device_settings()
    }

    /// The name the port was opened by: `COM3`.
    fn name(&self) -> &str {
        &self.name
    }

    /// Re-applies the line settings to the open port.
    fn set_settings(&mut self, settings: &LineSettings) -> Result<(), PortError> {
        self.apply(settings)
    }

    /// **Reads what is there now.**
    ///
    /// The port's own timeouts are **zero** (`ReadIntervalTimeout`,
    /// `ReadTotalTimeoutMultiplier` and `ReadTotalTimeoutConstant`), so the
    /// overlapped read completes at once — with the bytes that are there, or
    /// with none. "Nothing right now" is `Ok(0)`: a serial line has no end.
    fn try_read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.read(buf)
    }
}

impl Read for WindowsPort {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // **The read is a poll, not a wait.** The port's own timeouts say
        // "return at once with what is there" (`ReadIntervalTimeout =
        // MAXDWORD`), so this call comes back in microseconds with the bytes
        // that arrived or with none — and the frame loop that asked is never
        // held.
        let mut transferred = 0u32;
        // SAFETY: `buf` is a valid buffer of the length the call is given,
        // the handle is open for reading, and `transferred` is a live
        // out-parameter.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::ReadFile(
                self.raw(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut transferred,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(transferred as usize)
    }
}

impl Write for WindowsPort {
    /// **Hands the bytes to the queue** and answers what it took.
    ///
    /// The call does **not** wait for the device: the bytes are queued and
    /// the worker writes them. A queue that is full answers
    /// `WouldBlock` — the device is not taking output at this moment, which
    /// is not a broken port — and the bytes stay the caller's.
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.writer.enqueue(buf).map_err(|err| err.io_error())
    }

    /// **Waits for the queue to empty** — the bytes are on the device.
    ///
    /// The command line's `serial send` asks for this before it closes the
    /// port: a byte that is only in a queue is a byte the device never got.
    fn flush(&mut self) -> std::io::Result<()> {
        self.writer
            .wait_idle(Duration::from_millis(FLUSH_TIMEOUT_MS))
            .map_err(|err| err.io_error())
    }
}

impl Drop for WindowsPort {
    /// **Gives the queue a moment to empty** before it is cancelled.
    ///
    /// The bytes a person typed last are usually already on the device; this
    /// is the short wait that makes the last of them go out too. It is
    /// bounded, and the queue's own drop cancels the rest.
    fn drop(&mut self) {
        let _ = self.writer.wait_idle(Duration::from_millis(50));
    }
}

/// The **write half** of a Windows port — the handle, and the write that
/// waits for the device.
///
/// It is the queue's worker that holds one, so the write that waits for a
/// device that stopped taking output happens **here** and not in the window.
struct HandleWriter {
    /// The device's handle — the same one the port reads from.
    handle: Arc<OwnedHandle>,
}

impl Write for HandleWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut transferred = 0u32;
        // SAFETY: `buf` is a valid buffer of the length the call is given,
        // the handle is open for writing, and `transferred` is a live
        // out-parameter.
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::WriteFile(
                self.handle.as_raw_handle() as HANDLE,
                buf.as_ptr(),
                buf.len() as u32,
                &mut transferred,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(transferred as usize)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl std::fmt::Debug for WindowsPort {
    /// The name and the line — the two facts a person needs about a port.
    ///
    /// The handle is **not** printed: a number in a log says nothing about
    /// which device this was.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsPort")
            .field("name", &self.name)
            .field("settings", &self.settings)
            .finish()
    }
}

/// The **listing** of this machine's ports, from the registry.
///
/// `HARDWARE\DEVICEMAP\SERIALCOMM` holds one value per `COM` port — the
/// name is the port (`COM3`) and the data is the device behind it
/// (`\Device\Serial0`). The listing is the **pure** half's input: the
/// enumeration itself ([`enumerate_windows`]) never touches the registry, so
/// the rule "which ports does this machine have" is one rule and not one
/// per platform.
///
/// A registry that cannot be read gives an **empty list**: a machine whose
/// ports cannot be enumerated is a machine with no ports to show, and a
/// half-read registry is not a reason to refuse to start.
pub fn registry_listing() -> Listing {
    Listing::Windows(registry_values())
}

/// The **ports** of this machine, from the registry.
///
/// The listing's values go through the pure [`enumerate_windows`], so the
/// answer is the one the Unix half gives for its own listing.
pub fn registry_ports() -> Vec<Port> {
    enumerate_windows(&registry_values())
}

/// The `(port, device)` pairs of the registry's `SERIALCOMM` key.
///
/// ## Which half is the port's **name**
///
/// The value's **data** is the port (`COM4`) and its **name** is the device
/// behind it (`\Device\BthModem1`) — the other way round from the way the key
/// is often described, and the reason a first reader that took the name as the
/// port listed `\Device\BthModem1` as a serial port. [`enumerate_windows`] is
/// handed `(port, device)`, so this is where the two are put the right way.
///
/// ## The handle lives as long as the enumeration
///
/// `RegEnumValueW` answers `ERROR_INVALID_HANDLE` for a key that was closed,
/// and a closed handle is not an empty key: the loop would end on its first
/// call and the machine would have **no ports at all**, quietly, on every
/// Windows build. The `RegCloseKey` is therefore the **last** thing this
/// function does with the handle.
fn registry_values() -> Vec<(String, String)> {
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: the key path is a NUL-terminated wide string that outlives
    // the call, and `key` is a live out-parameter.
    let ok = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide("HARDWARE\\DEVICEMAP\\SERIALCOMM").as_ptr(),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if ok != ERROR_SUCCESS {
        return Vec::new();
    }

    let mut values = Vec::new();
    let mut index = 0u32;
    loop {
        let mut name = [0u16; 256];
        let mut name_len = name.len() as u32;
        let mut data = [0u16; 512];
        let mut data_len = std::mem::size_of_val(&data) as u32;
        let mut kind = 0u32;
        // SAFETY: `key` is open — it is closed only after this loop — the
        // buffers are live and large enough for the lengths the call reports,
        // and the lengths are the sizes of the buffers.
        let ok = unsafe {
            RegEnumValueW(
                key,
                index,
                name.as_mut_ptr(),
                &mut name_len,
                std::ptr::null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut data_len,
            )
        };
        if ok != ERROR_SUCCESS {
            break;
        }
        index += 1;
        // The device is the value's name; the port is its data.
        if let Some((device, port_name)) = wide_string(&name).zip(wide_string(&data)) {
            if kind == REG_SZ {
                values.push((port_name, device));
            }
        }
    }
    // SAFETY: `key` is the handle this function opened and no longer uses.
    unsafe { RegCloseKey(key) };
    values
}

/// A `&str` as a NUL-terminated wide string.
fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A `&str` as a NUL-terminated wide string, for the API's `PCWSTR`.
fn wide(text: &str) -> Vec<u16> {
    to_wide(text)
}

/// A wide string as a `String`, without its NUL.
fn wide_string(buf: &[u16]) -> Option<String> {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if end == 0 {
        return None;
    }
    String::from_utf16(&buf[..end]).ok()
}

/// The system's own reason for the last failure, verbatim.
fn last_error() -> String {
    std::io::Error::last_os_error().to_string()
}
