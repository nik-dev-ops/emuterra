//! The SFTP v3 codec: **bytes ↔ packets**, and nothing else.
//!
//! This module is pure. It opens no socket, spawns no thread, sleeps for no
//! time and reads no clock — a packet goes in and a packet comes out. That is
//! what makes the protocol testable without a server and what makes the fuzzer
//! meaningful: `fuzz_sftp` throws arbitrary bytes at [`Packet::decode`] and at
//! [`read_packet`], and the only thing that may happen is an error.
//!
//! ## The wire format
//!
//! Every packet is a `uint32` length, then that many bytes of payload. The
//! first byte of the payload is the packet type; the rest depends on it. A
//! request carries a `uint32` request id (except `INIT`, which has none) and a
//! response carries the id of the request it answers — which is how a reply
//! that arrives out of order still reaches its own request.
//!
//! ## The bound, and where it is checked
//!
//! A hostile — or merely broken — server can declare a length of four
//! gigabytes in four bytes. [`read_packet`] checks the declared length against
//! the bound **before a byte of the payload is allocated**, and refuses it
//! with [`CodecError::TooLarge`].
//!
//! The bound is `transfer.max_packet_kb`, read by [`crate::SftpLimits`].

use std::fmt;
use std::io::Read;

use crate::attrs::Attrs;
use crate::handle::Handle;
use crate::path::RemotePath;

/// The protocol version this codec speaks.
pub const PROTOCOL_VERSION: u32 = 3;

/// The packet types of SFTP v3, as the protocol numbers them.
pub mod packet_type {
    /// The client's opening packet.
    pub const INIT: u8 = 1;
    /// The server's answer to it.
    pub const VERSION: u8 = 2;
    /// Open a file.
    pub const OPEN: u8 = 3;
    /// Close a handle.
    pub const CLOSE: u8 = 4;
    /// Read from a handle.
    pub const READ: u8 = 5;
    /// Write to a handle.
    pub const WRITE: u8 = 6;
    /// `stat` without following a symbolic link.
    pub const LSTAT: u8 = 7;
    /// `stat` of an open handle.
    pub const FSTAT: u8 = 8;
    /// Set the attributes of a path.
    pub const SETSTAT: u8 = 9;
    /// Set the attributes of an open handle.
    pub const FSETSTAT: u8 = 10;
    /// Open a directory.
    pub const OPENDIR: u8 = 11;
    /// Read entries of an open directory.
    pub const READDIR: u8 = 12;
    /// Remove a file.
    pub const REMOVE: u8 = 13;
    /// Make a directory.
    pub const MKDIR: u8 = 14;
    /// Remove a directory.
    pub const RMDIR: u8 = 15;
    /// The canonical path of a path.
    pub const REALPATH: u8 = 16;
    /// `stat` following a symbolic link.
    pub const STAT: u8 = 17;
    /// Rename a file.
    pub const RENAME: u8 = 18;
    /// The target of a symbolic link.
    pub const READLINK: u8 = 19;
    /// Make a symbolic link.
    pub const SYMLINK: u8 = 20;
    /// A status answer.
    pub const STATUS: u8 = 101;
    /// A handle.
    pub const HANDLE: u8 = 102;
    /// Data.
    pub const DATA: u8 = 103;
    /// A list of names.
    pub const NAME: u8 = 104;
    /// Attributes.
    pub const ATTRS: u8 = 105;
    /// An extension request.
    pub const EXTENDED: u8 = 200;
    /// An extension's answer.
    pub const EXTENDED_REPLY: u8 = 201;
}

/// What went wrong while reading or writing a packet.
#[derive(Debug)]
pub enum CodecError {
    /// The packet declares a length above the bound.
    ///
    /// This is the refusal of a hostile length, and it happens **before** the
    /// payload is allocated.
    TooLarge {
        /// The length the packet declared.
        declared: u32,
        /// The bound it was refused against.
        limit: usize,
    },
    /// The packet ended before the field did.
    Truncated {
        /// The number of bytes the field needed.
        needed: usize,
        /// The number of bytes that were left.
        have: usize,
    },
    /// The type byte is not one this codec knows.
    UnknownPacketType(u8),
    /// The packet is well-formed enough to be read and still makes no sense.
    Malformed(&'static str),
    /// The stream itself failed.
    Io(std::io::Error),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { declared, limit } => write!(
                f,
                "the packet declares {declared} bytes, above the bound of {limit}"
            ),
            Self::Truncated { needed, have } => {
                write!(f, "the packet ended: {needed} bytes needed, {have} left")
            }
            Self::UnknownPacketType(ty) => write!(f, "unknown packet type {ty}"),
            Self::Malformed(reason) => write!(f, "malformed packet: {reason}"),
            Self::Io(error) => write!(f, "the stream failed: {error}"),
        }
    }
}

impl std::error::Error for CodecError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for CodecError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

// ---------------------------------------------------------------------------
// Text where a packet's length was expected
// ---------------------------------------------------------------------------

/// The most characters a sample of what a server printed may carry.
///
/// Sixty: enough to name the banner or the greeting that came, and short
/// enough that the sentence around it stays a sentence.
pub const TEXT_SAMPLE_CHARS: usize = 60;

/// Whether the bytes are **text** and not the length of a packet.
///
/// ## Why the first four bytes are enough
///
/// A packet's length is a `uint32`, so a length that is a real one is below
/// the bound — and every such length has a **zero** in its first byte. Four
/// printable ASCII bytes therefore cannot be a length: the smallest number
/// four printable bytes can spell is `0x20202020` — 538 976 288 — which is
/// above every bound this program uses.
///
/// So the check is not a heuristic: a header of printable ASCII is a server
/// that is **printing**, not a server that is speaking SFTP.
pub fn looks_like_text(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes
            .iter()
            .all(|byte| matches!(byte, 0x20..=0x7e | b'\r' | b'\n' | b'\t'))
}

/// The sample of what a server printed, **sanitised**.
///
/// ## What the sample may hold
///
/// Only **printable** ASCII: a control byte in a sentence the window draws
/// is a byte the reader cannot see, and the whole point of the sample is that
/// a person can read it. A line break becomes a space, so the sample is one
/// line; the rest is dropped.
///
/// The sample is cut at [`TEXT_SAMPLE_CHARS`] and ends with an **ellipsis**
/// when more came than the sample shows — the person is told that the
/// server said more, and the sentence does not grow without a bound.
pub fn text_sample(bytes: &[u8], truncated: bool) -> String {
    let mut text = String::new();
    let mut space = false;
    for byte in bytes {
        let character = match byte {
            b'\r' | b'\n' | b'\t' => ' ',
            0x20..=0x7e => char::from(*byte),
            _ => continue,
        };
        if character == ' ' {
            if space || text.is_empty() {
                continue;
            }
            space = true;
            text.push(' ');
            continue;
        }
        space = false;
        text.push(character);
        if text.chars().count() >= TEXT_SAMPLE_CHARS {
            return format!("{text}…");
        }
    }
    if truncated {
        text.push('…');
    }
    text
}

// ---------------------------------------------------------------------------
// The bytes of a packet
// ---------------------------------------------------------------------------

/// Writes the fields of a packet.
pub(crate) struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub(crate) fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub(crate) fn u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub(crate) fn u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn raw(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// A string: a `uint32` length and the bytes.
    pub(crate) fn string(&mut self, bytes: &[u8]) {
        self.u32(bytes.len() as u32);
        self.raw(bytes);
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

/// Reads the fields of a packet.
pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// The bytes that are left.
    pub(crate) fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// `n` bytes, or an error.
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], CodecError> {
        if self.remaining() < n {
            return Err(CodecError::Truncated {
                needed: n,
                have: self.remaining(),
            });
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, CodecError> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn u32(&mut self) -> Result<u32, CodecError> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, CodecError> {
        let bytes = self.take(8)?;
        Ok(u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    /// A string: a `uint32` length and the bytes.
    pub(crate) fn string(&mut self) -> Result<&'a [u8], CodecError> {
        let length = self.u32()? as usize;
        self.take(length)
    }

    /// Everything that is left.
    pub(crate) fn rest(&mut self) -> &'a [u8] {
        let slice = &self.buf[self.pos..];
        self.pos = self.buf.len();
        slice
    }
}

// ---------------------------------------------------------------------------
// The small types
// ---------------------------------------------------------------------------

/// The flags of an `OPEN` request (the protocol's `pflags`).
///
/// The names are the protocol's own: `SSH_FXF_READ` and the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpenFlags(u32);

impl OpenFlags {
    /// Read the file.
    pub const READ: u32 = 0x0000_0001;
    /// Write the file.
    pub const WRITE: u32 = 0x0000_0002;
    /// Write at the end of the file.
    pub const APPEND: u32 = 0x0000_0004;
    /// Create the file if it is not there.
    pub const CREAT: u32 = 0x0000_0008;
    /// Truncate the file to zero length.
    pub const TRUNC: u32 = 0x0000_0010;
    /// Fail if the file is already there.
    pub const EXCL: u32 = 0x0000_0020;

    /// The flags of a raw number.
    pub const fn new(bits: u32) -> Self {
        Self(bits)
    }

    /// The raw number.
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether every one of `bits` is set.
    pub const fn contains(self, bits: u32) -> bool {
        self.0 & bits == bits
    }

    /// The flags with `bits` added.
    pub const fn with(self, bits: u32) -> Self {
        Self(self.0 | bits)
    }
}

/// The status codes of SFTP v3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusCode {
    /// The request succeeded.
    Ok,
    /// There is nothing more to read.
    Eof,
    /// The file does not exist.
    NoSuchFile,
    /// The server refused the permission.
    PermissionDenied,
    /// The request failed.
    Failure,
    /// The request was not understood.
    BadMessage,
    /// There is no connection to the server.
    NoConnection,
    /// The connection was lost.
    ConnectionLost,
    /// The operation is not supported by this server.
    OpUnsupported,
    /// The target is **already there**.
    ///
    /// The number is **9** (`SSH_FX_FILE_ALREADY_EXISTS`). It is not in the
    /// v3 table — the codes of v3 stop at 8 — and it is what a server
    /// answers a rename over an existing target with: OpenSSH's own
    /// `sftp-server` answers it with the one-word message *"rename"*.
    ///
    /// It is decoded **as itself** and not as `Unknown(9)`, because the
    /// client's answer to *"is the target there?"* is this **code** and not
    /// the server's **sentence**: a sentence such as *"the parent directory
    /// does not exist"* matches the other way, and a sentence such as
    /// *"rename"* does not match at all.
    FileAlreadyExists,
    /// A code this codec does not know.
    ///
    /// The number is kept: a server may add codes, and a client that threw
    /// the number away would answer "something went wrong" to a person who
    /// could otherwise be told what.
    Unknown(u32),
}

impl StatusCode {
    /// The code of a number.
    pub fn from_u32(value: u32) -> Self {
        match value {
            0 => Self::Ok,
            1 => Self::Eof,
            2 => Self::NoSuchFile,
            3 => Self::PermissionDenied,
            4 => Self::Failure,
            5 => Self::BadMessage,
            6 => Self::NoConnection,
            7 => Self::ConnectionLost,
            8 => Self::OpUnsupported,
            9 => Self::FileAlreadyExists,
            other => Self::Unknown(other),
        }
    }

    /// The number of the code.
    pub fn to_u32(self) -> u32 {
        match self {
            Self::Ok => 0,
            Self::Eof => 1,
            Self::NoSuchFile => 2,
            Self::PermissionDenied => 3,
            Self::Failure => 4,
            Self::BadMessage => 5,
            Self::NoConnection => 6,
            Self::ConnectionLost => 7,
            Self::OpUnsupported => 8,
            Self::FileAlreadyExists => 9,
            Self::Unknown(value) => value,
        }
    }

    /// Whether the code means "it worked".
    pub fn is_ok(self) -> bool {
        matches!(self, Self::Ok)
    }

    /// The protocol's **own** name for the code (`SSH_FX_NO_SUCH_FILE`).
    ///
    /// A sentence a person reads out of a refused request has to name the code
    /// the server sent, not a paraphrase of it: *"the server refused the
    /// listing: no such file"* and *"the server refused the listing:
    /// `SSH_FX_NO_SUCH_FILE` (2): No such file or directory"* are the same
    /// fact, and only the second one can be checked against the protocol or
    /// searched for. The name is the draft's, and the **number** stays beside
    /// it (see [`StatusCode::to_u32`]) because `9` is not in the v3 table.
    pub fn protocol_name(self) -> &'static str {
        match self {
            Self::Ok => "SSH_FX_OK",
            Self::Eof => "SSH_FX_EOF",
            Self::NoSuchFile => "SSH_FX_NO_SUCH_FILE",
            Self::PermissionDenied => "SSH_FX_PERMISSION_DENIED",
            Self::Failure => "SSH_FX_FAILURE",
            Self::BadMessage => "SSH_FX_BAD_MESSAGE",
            Self::NoConnection => "SSH_FX_NO_CONNECTION",
            Self::ConnectionLost => "SSH_FX_CONNECTION_LOST",
            Self::OpUnsupported => "SSH_FX_OP_UNSUPPORTED",
            Self::FileAlreadyExists => "SSH_FX_FILE_ALREADY_EXISTS",
            Self::Unknown(_) => "SSH_FX_UNKNOWN",
        }
    }
}

/// One entry of a `NAME` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameEntry {
    /// The name — **bytes**, because a server may send a name that is not
    /// UTF-8.
    pub name: RemotePath,
    /// The "long name" — the `ls -l` line the server made for its own
    /// listing. It is text the server chose, and it is kept as text.
    pub longname: String,
    /// The attributes of the entry.
    pub attrs: Attrs,
}

// ---------------------------------------------------------------------------
// The packets
// ---------------------------------------------------------------------------

/// A request the client sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `INIT` — the opening packet. It has **no** request id.
    Init {
        /// The protocol version the client speaks.
        version: u32,
    },
    /// `OPEN`.
    Open {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
        /// The flags.
        flags: OpenFlags,
        /// The attributes to create the file with.
        attrs: Attrs,
    },
    /// `CLOSE`.
    Close {
        /// The request id.
        id: u32,
        /// The handle — **opaque bytes**, never text.
        handle: Handle,
    },
    /// `READ`.
    Read {
        /// The request id.
        id: u32,
        /// The handle — **opaque bytes**, never text.
        handle: Handle,
        /// The offset — **64 bits**, which is what makes a file above 4 GiB
        /// ordinary.
        offset: u64,
        /// How many bytes to read.
        length: u32,
    },
    /// `WRITE`.
    Write {
        /// The request id.
        id: u32,
        /// The handle — **opaque bytes**, never text.
        handle: Handle,
        /// The offset — 64 bits.
        offset: u64,
        /// The bytes.
        data: Vec<u8>,
    },
    /// `LSTAT`.
    Lstat {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
    },
    /// `FSTAT`.
    Fstat {
        /// The request id.
        id: u32,
        /// The handle — **opaque bytes**, never text.
        handle: Handle,
    },
    /// `SETSTAT`.
    Setstat {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
        /// The attributes to set.
        attrs: Attrs,
    },
    /// `FSETSTAT`.
    Fsetstat {
        /// The request id.
        id: u32,
        /// The handle — **opaque bytes**, never text.
        handle: Handle,
        /// The attributes to set.
        attrs: Attrs,
    },
    /// `OPENDIR`.
    Opendir {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
    },
    /// `READDIR`.
    Readdir {
        /// The request id.
        id: u32,
        /// The handle — **opaque bytes**, never text.
        handle: Handle,
    },
    /// `REMOVE`.
    Remove {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
    },
    /// `MKDIR`.
    Mkdir {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
        /// The attributes of the new directory.
        attrs: Attrs,
    },
    /// `RMDIR`.
    Rmdir {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
    },
    /// `REALPATH`.
    Realpath {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
    },
    /// `STAT`.
    Stat {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
    },
    /// `RENAME`.
    Rename {
        /// The request id.
        id: u32,
        /// The old path.
        old: RemotePath,
        /// The new path.
        new: RemotePath,
    },
    /// `READLINK`.
    Readlink {
        /// The request id.
        id: u32,
        /// The path.
        path: RemotePath,
    },
    /// `SYMLINK`.
    ///
    /// The **target comes first and the link second** — that is OpenSSH's
    /// order and not the draft's.
    ///
    /// > When OpenSSH's sftp-server was implemented, the order of the
    /// > arguments to the SSH_FXP_SYMLINK method was inadvertently
    /// > reversed. Unfortunately, the reversal was not noticed until the
    /// > server was widely deployed. Since fixing this to follow the
    /// > specification would cause incompatibility, the current order was
    /// > retained. […] clients should send SSH_FXP_SYMLINK as follows:
    /// > `uint32 id`, `string targetpath`, `string linkpath`.
    ///
    /// A codec that sent the draft's order would make **every** symlink on
    /// **every** OpenSSH server point the other way, which is a defect
    /// that only a real server would show — and this project talks to
    /// real servers.
    Symlink {
        /// The request id.
        id: u32,
        /// What the link points at.
        target: RemotePath,
        /// The path of the link itself.
        link: RemotePath,
    },
    /// `EXTENDED` — an extension request such as
    /// `posix-rename@openssh.com` or `statvfs@openssh.com`.
    Extended {
        /// The request id.
        id: u32,
        /// The name of the extension.
        name: String,
        /// The extension's own arguments, as bytes.
        ///
        /// They are bytes and not a structure because the codec does not know
        /// every extension there is, and a codec that had to know them all
        /// could not carry an extension it has never heard of.
        args: Vec<u8>,
    },
}

impl Request {
    fn encode(&self, w: &mut Writer) {
        match self {
            Self::Init { version } => {
                w.u8(packet_type::INIT);
                w.u32(*version);
            }
            Self::Open {
                id,
                path,
                flags,
                attrs,
            } => {
                w.u8(packet_type::OPEN);
                w.u32(*id);
                w.string(path.as_bytes());
                w.u32(flags.bits());
                attrs.encode(w);
            }
            Self::Close { id, handle } => {
                w.u8(packet_type::CLOSE);
                w.u32(*id);
                w.string(handle.as_bytes());
            }
            Self::Read {
                id,
                handle,
                offset,
                length,
            } => {
                w.u8(packet_type::READ);
                w.u32(*id);
                w.string(handle.as_bytes());
                w.u64(*offset);
                w.u32(*length);
            }
            Self::Write {
                id,
                handle,
                offset,
                data,
            } => {
                w.u8(packet_type::WRITE);
                w.u32(*id);
                w.string(handle.as_bytes());
                w.u64(*offset);
                w.string(data);
            }
            Self::Lstat { id, path } => {
                w.u8(packet_type::LSTAT);
                w.u32(*id);
                w.string(path.as_bytes());
            }
            Self::Fstat { id, handle } => {
                w.u8(packet_type::FSTAT);
                w.u32(*id);
                w.string(handle.as_bytes());
            }
            Self::Setstat { id, path, attrs } => {
                w.u8(packet_type::SETSTAT);
                w.u32(*id);
                w.string(path.as_bytes());
                attrs.encode(w);
            }
            Self::Fsetstat { id, handle, attrs } => {
                w.u8(packet_type::FSETSTAT);
                w.u32(*id);
                w.string(handle.as_bytes());
                attrs.encode(w);
            }
            Self::Opendir { id, path } => {
                w.u8(packet_type::OPENDIR);
                w.u32(*id);
                w.string(path.as_bytes());
            }
            Self::Readdir { id, handle } => {
                w.u8(packet_type::READDIR);
                w.u32(*id);
                w.string(handle.as_bytes());
            }
            Self::Remove { id, path } => {
                w.u8(packet_type::REMOVE);
                w.u32(*id);
                w.string(path.as_bytes());
            }
            Self::Mkdir { id, path, attrs } => {
                w.u8(packet_type::MKDIR);
                w.u32(*id);
                w.string(path.as_bytes());
                attrs.encode(w);
            }
            Self::Rmdir { id, path } => {
                w.u8(packet_type::RMDIR);
                w.u32(*id);
                w.string(path.as_bytes());
            }
            Self::Realpath { id, path } => {
                w.u8(packet_type::REALPATH);
                w.u32(*id);
                w.string(path.as_bytes());
            }
            Self::Stat { id, path } => {
                w.u8(packet_type::STAT);
                w.u32(*id);
                w.string(path.as_bytes());
            }
            Self::Rename { id, old, new } => {
                w.u8(packet_type::RENAME);
                w.u32(*id);
                w.string(old.as_bytes());
                w.string(new.as_bytes());
            }
            Self::Readlink { id, path } => {
                w.u8(packet_type::READLINK);
                w.u32(*id);
                w.string(path.as_bytes());
            }
            Self::Symlink { id, target, link } => {
                w.u8(packet_type::SYMLINK);
                w.u32(*id);
                w.string(target.as_bytes());
                w.string(link.as_bytes());
            }
            Self::Extended { id, name, args } => {
                w.u8(packet_type::EXTENDED);
                w.u32(*id);
                w.string(name.as_bytes());
                w.raw(args);
            }
        }
    }
}

/// A response the server sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    /// `VERSION` — the server's answer to `INIT`.
    Version {
        /// The protocol version the server speaks.
        version: u32,
        /// The extensions the server offers, in the order it offered them.
        ///
        /// The **name** is what a client looks for — `posix-rename@openssh.com`
        /// is the name the protocol decides on, and the data beside it is the
        /// extension's own business.
        extensions: Vec<(String, Vec<u8>)>,
    },
    /// `STATUS`.
    Status {
        /// The id of the request this answers.
        id: u32,
        /// The code.
        code: StatusCode,
        /// The server's sentence about it.
        message: String,
        /// The language tag, when the server sent one.
        language: Option<String>,
    },
    /// `HANDLE`.
    Handle {
        /// The id of the request this answers.
        id: u32,
        /// The handle — **opaque bytes**, never text.
        handle: Handle,
    },
    /// `DATA`.
    Data {
        /// The id of the request this answers.
        id: u32,
        /// The bytes.
        data: Vec<u8>,
    },
    /// `NAME` — the answer to `READDIR`.
    Name {
        /// The id of the request this answers.
        id: u32,
        /// The entries.
        names: Vec<NameEntry>,
    },
    /// `ATTRS` — the answer to `STAT`, `LSTAT` and `FSTAT`.
    Attrs {
        /// The id of the request this answers.
        id: u32,
        /// The attributes.
        attrs: Attrs,
    },
    /// `EXTENDED_REPLY`.
    ExtendedReply {
        /// The id of the request this answers.
        id: u32,
        /// The extension's answer, as bytes.
        data: Vec<u8>,
    },
}

impl Response {
    fn encode(&self, w: &mut Writer) {
        match self {
            Self::Version {
                version,
                extensions,
            } => {
                w.u8(packet_type::VERSION);
                w.u32(*version);
                for (name, data) in extensions {
                    w.string(name.as_bytes());
                    w.string(data);
                }
            }
            Self::Status {
                id,
                code,
                message,
                language,
            } => {
                w.u8(packet_type::STATUS);
                w.u32(*id);
                w.u32(code.to_u32());
                w.string(message.as_bytes());
                // The language tag is part of v3, but a server that leaves it
                // out is not a fault: the reader takes it when it is there.
                w.string(language.as_deref().unwrap_or("").as_bytes());
            }
            Self::Handle { id, handle } => {
                w.u8(packet_type::HANDLE);
                w.u32(*id);
                w.string(handle.as_bytes());
            }
            Self::Data { id, data } => {
                w.u8(packet_type::DATA);
                w.u32(*id);
                w.string(data);
            }
            Self::Name { id, names } => {
                w.u8(packet_type::NAME);
                w.u32(*id);
                w.u32(names.len() as u32);
                for entry in names {
                    w.string(entry.name.as_bytes());
                    w.string(entry.longname.as_bytes());
                    entry.attrs.encode(w);
                }
            }
            Self::Attrs { id, attrs } => {
                w.u8(packet_type::ATTRS);
                w.u32(*id);
                attrs.encode(w);
            }
            Self::ExtendedReply { id, data } => {
                w.u8(packet_type::EXTENDED_REPLY);
                w.u32(*id);
                w.raw(data);
            }
        }
    }
}

/// A packet: a request or a response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    /// A request.
    Request(Request),
    /// A response.
    Response(Response),
}

impl Packet {
    /// The packet as bytes, length first.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        match self {
            Self::Request(request) => request.encode(&mut w),
            Self::Response(response) => response.encode(&mut w),
        }
        encode_packet(&w.into_bytes())
    }

    /// A packet out of bytes that are already in memory.
    ///
    /// The declared length is checked against `max_packet_bytes` **before**
    /// anything is read out of the buffer.
    pub fn decode(bytes: &[u8], max_packet_bytes: usize) -> Result<Self, CodecError> {
        if bytes.len() < 4 {
            return Err(CodecError::Truncated {
                needed: 4,
                have: bytes.len(),
            });
        }
        let declared = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if declared as usize > max_packet_bytes {
            return Err(CodecError::TooLarge {
                declared,
                limit: max_packet_bytes,
            });
        }
        let payload = &bytes[4..];
        if payload.len() < declared as usize {
            return Err(CodecError::Truncated {
                needed: declared as usize,
                have: payload.len(),
            });
        }
        if payload.len() > declared as usize {
            return Err(CodecError::Malformed(
                "the packet holds more bytes than it declares",
            ));
        }
        decode_payload(payload)
    }
}

/// A packet with its length in front of it.
pub fn encode_packet(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// Reads one packet from a stream.
///
/// The declared length is checked against `max_packet_bytes` **before the
/// payload is materialized** — a server that declares four gigabytes is
/// refused with [`CodecError::TooLarge`] and not given the memory.
pub fn read_packet<R: Read>(reader: &mut R, max_packet_bytes: usize) -> Result<Packet, CodecError> {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header)?;
    let declared = u32::from_be_bytes(header);
    // The bound is checked **here**, before the payload exists: the length a
    // server declares is the server's to choose, and a length of four
    // gigabytes must be a refusal and not an allocation.
    if declared as usize > max_packet_bytes {
        return Err(CodecError::TooLarge {
            declared,
            limit: max_packet_bytes,
        });
    }
    if declared == 0 {
        return Err(CodecError::Malformed("a packet with no type byte"));
    }
    let payload = read_payload(reader, declared as usize)?;
    decode_payload(&payload)
}

/// Reads the payload of a packet into memory.
///
/// The payload is **materialized in one place**, so that "the length was
/// checked before the payload existed" is one statement and not two: the
/// check in [`read_packet`] and this call.
fn read_payload<R: Read>(reader: &mut R, declared: usize) -> Result<Vec<u8>, CodecError> {
    let mut payload = vec![0u8; declared];
    reader.read_exact(&mut payload)?;
    Ok(payload)
}

/// Reads the payload of a packet — the type byte and the fields.
///
/// This is the **public** door of the payload reader, and it exists for the
/// one caller the synchronous [`read_packet`] cannot serve: the **client**,
/// which reads over an `AsyncRead` and therefore has to read the four bytes
/// of the length first, check the bound **before** the payload exists, and
/// only then read the payload itself. That check is the same check
/// [`read_packet`] makes, and it happens in the same place in the order —
/// the length, then the bound, then the payload.
pub fn decode_payload(payload: &[u8]) -> Result<Packet, CodecError> {
    let mut r = Reader::new(payload);
    let ty = r.u8()?;
    match ty {
        packet_type::INIT => Ok(Packet::Request(Request::Init { version: r.u32()? })),
        packet_type::VERSION => {
            let version = r.u32()?;
            let mut extensions = Vec::new();
            while r.remaining() > 0 {
                let name = r.string()?;
                let data = r.string()?;
                extensions.push((String::from_utf8_lossy(name).into_owned(), data.to_vec()));
            }
            Ok(Packet::Response(Response::Version {
                version,
                extensions,
            }))
        }
        packet_type::OPEN => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            let flags = OpenFlags::new(r.u32()?);
            let attrs = Attrs::decode(&mut r)?;
            Ok(Packet::Request(Request::Open {
                id,
                path,
                flags,
                attrs,
            }))
        }
        packet_type::CLOSE => {
            let id = r.u32()?;
            let handle = decode_handle(r.string()?)?;
            Ok(Packet::Request(Request::Close { id, handle }))
        }
        packet_type::READ => {
            let id = r.u32()?;
            let handle = decode_handle(r.string()?)?;
            let offset = r.u64()?;
            let length = r.u32()?;
            Ok(Packet::Request(Request::Read {
                id,
                handle,
                offset,
                length,
            }))
        }
        packet_type::WRITE => {
            let id = r.u32()?;
            let handle = decode_handle(r.string()?)?;
            let offset = r.u64()?;
            let data = r.string()?.to_vec();
            Ok(Packet::Request(Request::Write {
                id,
                handle,
                offset,
                data,
            }))
        }
        packet_type::LSTAT => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Lstat { id, path }))
        }
        packet_type::FSTAT => {
            let id = r.u32()?;
            let handle = decode_handle(r.string()?)?;
            Ok(Packet::Request(Request::Fstat { id, handle }))
        }
        packet_type::SETSTAT => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            let attrs = Attrs::decode(&mut r)?;
            Ok(Packet::Request(Request::Setstat { id, path, attrs }))
        }
        packet_type::FSETSTAT => {
            let id = r.u32()?;
            let handle = decode_handle(r.string()?)?;
            let attrs = Attrs::decode(&mut r)?;
            Ok(Packet::Request(Request::Fsetstat { id, handle, attrs }))
        }
        packet_type::OPENDIR => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Opendir { id, path }))
        }
        packet_type::READDIR => {
            let id = r.u32()?;
            let handle = decode_handle(r.string()?)?;
            Ok(Packet::Request(Request::Readdir { id, handle }))
        }
        packet_type::REMOVE => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Remove { id, path }))
        }
        packet_type::MKDIR => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            let attrs = Attrs::decode(&mut r)?;
            Ok(Packet::Request(Request::Mkdir { id, path, attrs }))
        }
        packet_type::RMDIR => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Rmdir { id, path }))
        }
        packet_type::REALPATH => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Realpath { id, path }))
        }
        packet_type::STAT => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Stat { id, path }))
        }
        packet_type::RENAME => {
            let id = r.u32()?;
            let old = RemotePath::new(r.string()?.to_vec());
            let new = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Rename { id, old, new }))
        }
        packet_type::READLINK => {
            let id = r.u32()?;
            let path = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Readlink { id, path }))
        }
        packet_type::SYMLINK => {
            let id = r.u32()?;
            // OpenSSH's order: the target first, the link second (the
            // variant's own documentation says why).
            let target = RemotePath::new(r.string()?.to_vec());
            let link = RemotePath::new(r.string()?.to_vec());
            Ok(Packet::Request(Request::Symlink { id, target, link }))
        }
        packet_type::EXTENDED => {
            let id = r.u32()?;
            let name = text(r.string()?);
            let args = r.rest().to_vec();
            Ok(Packet::Request(Request::Extended { id, name, args }))
        }
        packet_type::STATUS => {
            let id = r.u32()?;
            let code = StatusCode::from_u32(r.u32()?);
            let message = text(r.string()?);
            // The language tag is optional in practice: a server that does
            // not send it has said nothing about the language, and that is
            // `None` and not an empty tag.
            let language = if r.remaining() >= 4 {
                Some(text(r.string()?))
            } else {
                None
            };
            Ok(Packet::Response(Response::Status {
                id,
                code,
                message,
                language,
            }))
        }
        packet_type::HANDLE => {
            let id = r.u32()?;
            let handle = decode_handle(r.string()?)?;
            Ok(Packet::Response(Response::Handle { id, handle }))
        }
        packet_type::DATA => {
            let id = r.u32()?;
            let data = r.string()?.to_vec();
            Ok(Packet::Response(Response::Data { id, data }))
        }
        packet_type::NAME => {
            let id = r.u32()?;
            let count = r.u32()? as usize;
            // Every entry needs a name and a long name, so a count larger
            // than the bytes left in the packet is a fault and not a long
            // list.
            if count > r.remaining() / 8 {
                return Err(CodecError::Malformed("a name count the packet cannot hold"));
            }
            let mut names = Vec::with_capacity(count);
            for _ in 0..count {
                let name = RemotePath::new(r.string()?.to_vec());
                let longname = text(r.string()?);
                let attrs = Attrs::decode(&mut r)?;
                names.push(NameEntry {
                    name,
                    longname,
                    attrs,
                });
            }
            Ok(Packet::Response(Response::Name { id, names }))
        }
        packet_type::ATTRS => {
            let id = r.u32()?;
            let attrs = Attrs::decode(&mut r)?;
            Ok(Packet::Response(Response::Attrs { id, attrs }))
        }
        packet_type::EXTENDED_REPLY => {
            let id = r.u32()?;
            let data = r.rest().to_vec();
            Ok(Packet::Response(Response::ExtendedReply { id, data }))
        }
        other => Err(CodecError::UnknownPacketType(other)),
    }
}

/// Bytes that are text, as text.
///
/// A **message** that is not UTF-8 is not a fault: it is text the server
/// sent, and the codec keeps it rather than refusing the whole packet over
/// one byte.
///
/// A **handle** is not text at all, and it never comes through here: the
/// handle keeps its bytes (see [`decode_handle`]).
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The bytes of a handle, as a handle.
///
/// The bytes are kept **exactly** — a `NUL`, a byte that is not UTF-8 and
/// two handles that differ in one invalid byte stay three different things.
/// The draft's bound is checked too: a handle string **must not** be longer
/// than 256 bytes, and a server that breaks that rule has sent a packet
/// this codec refuses rather than one it passes on.
fn decode_handle(bytes: &[u8]) -> Result<Handle, CodecError> {
    let handle = Handle::from_bytes(bytes.to_vec());
    if !handle.is_within_bound() {
        return Err(CodecError::Malformed(
            "the handle is longer than the protocol allows",
        ));
    }
    Ok(handle)
}
