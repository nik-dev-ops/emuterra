//! The SCP wire protocol, **sans-IO**: encoders and an
//! incremental decoder, no I/O, no async.
//!
//! One file per exchange, never `-r`. The two directions read different
//! things, so the decoder has two roles:
//!
//! * [`Decoder::replies`] reads what a `scp -t` (the sink) sends back: one byte
//!   per header and per data block — `\0` ok ([`Event::Ack`]), `\x01<text>\n`
//!   warning, `\x02<text>\n` fatal.
//! * [`Decoder::source`] reads what a `scp -f` (the source) sends: `T` times,
//!   `C` file header, exactly `size` data bytes, a `\0`; or a warning/fatal
//!   text instead of a header (a missing file arrives that way).
//!
//! A header whose name holds `/`, is `.` or `..`, or is empty is a **protocol
//! error** — the classic SCP traversal attack — and so is any `D`/`E` record.
//! After an error the decoder stays failed.

use std::fmt;

/// The longest header line accepted (mode, size and a name of up to 4096 bytes).
pub const MAX_LINE: usize = 4096 + 64;

/// What the decoder yields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A `\0` byte: the peer accepted.
    Ack,
    /// `\x01<text>\n`: a non-fatal complaint.
    Warning(String),
    /// `\x02<text>\n`: the peer gave up.
    Fatal(String),
    /// `T<mtime> 0 <atime> 0\n`.
    Times { mtime: u64, atime: u64 },
    /// `C<mode> <size> <name>\n`.
    FileHeader { mode: u32, size: u64, name: String },
    /// A piece of the file's bytes.
    Data(Vec<u8>),
    /// The `\0` after the last data byte.
    DataEnd,
}

/// Why the stream cannot be trusted any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoError {
    /// A record letter we never ask for (`D`, `E`) or do not know.
    UnexpectedRecord(u8),
    /// A header line that does not parse.
    BadHeader(String),
    /// A header line longer than [`MAX_LINE`].
    LineTooLong,
    /// A name that could write outside the destination (`/`, `.`, `..`, empty).
    UnsafeName(String),
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedRecord(b) => write!(f, "unexpected SCP record 0x{b:02x}"),
            Self::BadHeader(why) => write!(f, "malformed SCP header: {why}"),
            Self::LineTooLong => write!(f, "SCP header line too long"),
            Self::UnsafeName(name) => write!(f, "the server sent an unsafe file name: {name:?}"),
        }
    }
}

impl std::error::Error for ProtoError {}

/// Whether a name may be used as the one file of an exchange.
pub fn check_name(name: &str) -> Result<(), ProtoError> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0', '\n', '\r']) {
        return Err(ProtoError::UnsafeName(name.to_string()));
    }
    Ok(())
}

/// The ok byte.
pub const ACK: u8 = 0;

/// `T<mtime> 0 <atime> 0\n`.
pub fn encode_times(mtime: u64, atime: u64) -> Vec<u8> {
    format!("T{mtime} 0 {atime} 0\n").into_bytes()
}

/// `C<mode 4 octal digits> <size> <name>\n`. The name is checked like a
/// received one.
pub fn encode_file_header(mode: u32, size: u64, name: &str) -> Result<Vec<u8>, ProtoError> {
    check_name(name)?;
    Ok(format!("C{:04o} {size} {name}\n", mode & 0o7777).into_bytes())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Replies,
    Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// At a record start.
    Record,
    /// Inside a line, started by this letter.
    Line(u8),
    /// `remaining` data bytes to go.
    Data(u64),
    /// Waiting for the byte after the data.
    Trailer,
    Failed(ProtoError),
}

/// The incremental decoder.
#[derive(Debug)]
pub struct Decoder {
    role: Role,
    buf: Vec<u8>,
    pos: usize,
    state: State,
}

impl Decoder {
    /// Reads the replies of a `scp -t`.
    pub fn replies() -> Self {
        Self::new(Role::Replies)
    }

    /// Reads the records of a `scp -f`.
    pub fn source() -> Self {
        Self::new(Role::Source)
    }

    fn new(role: Role) -> Self {
        Self {
            role,
            buf: Vec::new(),
            pos: 0,
            state: State::Record,
        }
    }

    /// Adds received bytes.
    pub fn feed(&mut self, bytes: &[u8]) {
        if self.pos > 0 && self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// The next event, `Ok(None)` when more bytes are needed.
    pub fn next_event(&mut self) -> Result<Option<Event>, ProtoError> {
        loop {
            let state = self.state.clone();
            match state {
                State::Failed(error) => return Err(error),
                State::Record => {
                    let Some(&b) = self.buf.get(self.pos) else {
                        return Ok(None);
                    };
                    self.pos += 1;
                    match (self.role, b) {
                        (Role::Replies, 0) => return Ok(Some(Event::Ack)),
                        (_, 1) | (_, 2) => self.state = State::Line(b),
                        (Role::Source, b'T' | b'C') => self.state = State::Line(b),
                        (_, other) => return Err(self.fail(ProtoError::UnexpectedRecord(other))),
                    }
                }
                State::Line(letter) => {
                    let rest = &self.buf[self.pos..];
                    let Some(end) = rest.iter().position(|&b| b == b'\n') else {
                        if rest.len() > MAX_LINE {
                            return Err(self.fail(ProtoError::LineTooLong));
                        }
                        return Ok(None);
                    };
                    if end > MAX_LINE {
                        return Err(self.fail(ProtoError::LineTooLong));
                    }
                    let line = String::from_utf8_lossy(&rest[..end]).into_owned();
                    self.pos += end + 1;
                    self.state = State::Record;
                    match letter {
                        1 => return Ok(Some(Event::Warning(line))),
                        2 => return Ok(Some(Event::Fatal(line))),
                        b'T' => match parse_times(&line) {
                            Ok(event) => return Ok(Some(event)),
                            Err(error) => return Err(self.fail(error)),
                        },
                        _ => match parse_file_header(&line) {
                            Ok((mode, size, name)) => {
                                self.state = State::Data(size);
                                return Ok(Some(Event::FileHeader { mode, size, name }));
                            }
                            Err(error) => return Err(self.fail(error)),
                        },
                    }
                }
                State::Data(remaining) => {
                    if remaining == 0 {
                        self.state = State::Trailer;
                        continue;
                    }
                    let available = self.buf.len() - self.pos;
                    if available == 0 {
                        return Ok(None);
                    }
                    let take = available.min(usize::try_from(remaining).unwrap_or(usize::MAX));
                    let chunk = self.buf[self.pos..self.pos + take].to_vec();
                    self.pos += take;
                    self.state = State::Data(remaining - take as u64);
                    return Ok(Some(Event::Data(chunk)));
                }
                State::Trailer => {
                    let Some(&b) = self.buf.get(self.pos) else {
                        return Ok(None);
                    };
                    self.pos += 1;
                    match b {
                        0 => {
                            self.state = State::Record;
                            return Ok(Some(Event::DataEnd));
                        }
                        1 | 2 => self.state = State::Line(b),
                        other => return Err(self.fail(ProtoError::UnexpectedRecord(other))),
                    }
                }
            }
        }
    }

    fn fail(&mut self, error: ProtoError) -> ProtoError {
        self.state = State::Failed(error.clone());
        error
    }
}

fn parse_times(line: &str) -> Result<Event, ProtoError> {
    let bad = || ProtoError::BadHeader(format!("T{line}"));
    let parts: Vec<&str> = line.split(' ').collect();
    if parts.len() != 4 {
        return Err(bad());
    }
    let num = |s: &str| s.parse::<u64>().map_err(|_| bad());
    num(parts[1])?;
    num(parts[3])?;
    Ok(Event::Times {
        mtime: num(parts[0])?,
        atime: num(parts[2])?,
    })
}

fn parse_file_header(line: &str) -> Result<(u32, u64, String), ProtoError> {
    let bad = |why: &str| ProtoError::BadHeader(format!("{why}: C{line}"));
    let mut parts = line.splitn(3, ' ');
    let mode = parts.next().unwrap_or("");
    let size = parts.next().ok_or_else(|| bad("no size"))?;
    let name = parts.next().ok_or_else(|| bad("no name"))?;
    if mode.len() < 3 || mode.len() > 5 {
        return Err(bad("mode"));
    }
    let mode = u32::from_str_radix(mode, 8).map_err(|_| bad("mode"))?;
    let size = size.parse::<u64>().map_err(|_| bad("size"))?;
    check_name(name)?;
    Ok((mode & 0o7777, size, name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(d: &mut Decoder) -> Result<Vec<Event>, ProtoError> {
        let mut out = Vec::new();
        while let Some(e) = d.next_event()? {
            out.push(e);
        }
        Ok(out)
    }

    /// Feeds the bytes one at a time and joins adjacent data chunks.
    fn one_by_one(d: &mut Decoder, bytes: &[u8]) -> Result<Vec<Event>, ProtoError> {
        let mut out: Vec<Event> = Vec::new();
        for b in bytes {
            d.feed(&[*b]);
            for e in drain(d)? {
                match (out.last_mut(), e) {
                    (Some(Event::Data(prev)), Event::Data(more)) => prev.extend(more),
                    (_, e) => out.push(e),
                }
            }
        }
        Ok(out)
    }

    #[test]
    fn encoders() {
        assert_eq!(
            encode_times(1700000000, 1700000001),
            b"T1700000000 0 1700000001 0\n"
        );
        assert_eq!(
            encode_file_header(0o644, 5, "a b.txt").unwrap(),
            b"C0644 5 a b.txt\n"
        );
        assert_eq!(encode_file_header(0o7, 0, "x").unwrap(), b"C0007 0 x\n");
        assert!(encode_file_header(0o644, 1, "../x").is_err());
        assert!(encode_file_header(0o644, 1, "a\nb").is_err());
    }

    #[test]
    fn replies() {
        let mut d = Decoder::replies();
        d.feed(b"\0\x01careful\n\x02scp: /x: Permission denied\n");
        assert_eq!(
            drain(&mut d).unwrap(),
            vec![
                Event::Ack,
                Event::Warning("careful".into()),
                Event::Fatal("scp: /x: Permission denied".into())
            ]
        );
    }

    #[test]
    fn replies_split_inside_a_message() {
        let mut d = Decoder::replies();
        let got = one_by_one(&mut d, b"\x02no space left\n\0").unwrap();
        assert_eq!(got, vec![Event::Fatal("no space left".into()), Event::Ack]);
    }

    #[test]
    fn a_source_exchange_split_one_byte_at_a_time() {
        let mut wire = Vec::new();
        wire.extend_from_slice(b"T1700000000 0 1700000005 0\n");
        wire.extend_from_slice(b"C0640 5 hello.txt\n");
        wire.extend_from_slice(b"abcde\0");
        let mut d = Decoder::source();
        let got = one_by_one(&mut d, &wire).unwrap();
        assert_eq!(
            got,
            vec![
                Event::Times {
                    mtime: 1700000000,
                    atime: 1700000005
                },
                Event::FileHeader {
                    mode: 0o640,
                    size: 5,
                    name: "hello.txt".into()
                },
                Event::Data(b"abcde".to_vec()),
                Event::DataEnd,
            ]
        );
    }

    #[test]
    fn a_zero_byte_file_has_no_data_event() {
        let mut d = Decoder::source();
        d.feed(b"C0644 0 empty\n\0");
        assert_eq!(
            drain(&mut d).unwrap(),
            vec![
                Event::FileHeader {
                    mode: 0o644,
                    size: 0,
                    name: "empty".into()
                },
                Event::DataEnd
            ]
        );
    }

    #[test]
    fn data_is_bounded_by_the_declared_size() {
        // Bytes after the trailer are the next record, not data.
        let mut d = Decoder::source();
        d.feed(b"C0644 2 a\nxy\0\x01warn\n");
        let got = drain(&mut d).unwrap();
        assert_eq!(got[1], Event::Data(b"xy".to_vec()));
        assert_eq!(got[2], Event::DataEnd);
        assert_eq!(got[3], Event::Warning("warn".into()));
    }

    #[test]
    fn a_missing_file_arrives_as_a_message() {
        let mut d = Decoder::source();
        d.feed(b"\x01scp: /nope: No such file or directory\n");
        assert_eq!(
            drain(&mut d).unwrap(),
            vec![Event::Warning(
                "scp: /nope: No such file or directory".into()
            )]
        );
    }

    #[test]
    fn hostile_names_are_refused() {
        for name in ["../evil", "a/b", "/etc/passwd", ".", "..", "x/..", ""] {
            let mut d = Decoder::source();
            d.feed(format!("C0644 5 {name}\n").as_bytes());
            assert!(
                matches!(d.next_event(), Err(ProtoError::UnsafeName(_))),
                "{name:?}"
            );
            // Failed for good.
            d.feed(b"xxxxx\0");
            assert!(d.next_event().is_err());
        }
    }

    #[test]
    fn directory_records_are_refused() {
        for rec in [&b"D0755 0 sub\n"[..], &b"E\n"[..]] {
            let mut d = Decoder::source();
            d.feed(rec);
            assert!(matches!(
                d.next_event(),
                Err(ProtoError::UnexpectedRecord(_))
            ));
        }
    }

    #[test]
    fn malformed_headers_are_refused() {
        for line in [
            "C0644 abc x\n",
            "C0644\n",
            "C0644 5\n",
            "Cxyz 5 x\n",
            "C99999999 5 x\n",
            "T1 2 3\n",
            "Tx 0 1 0\n",
            "C0644 -1 x\n",
            "C0644 99999999999999999999999 x\n",
        ] {
            let mut d = Decoder::source();
            d.feed(line.as_bytes());
            assert!(
                matches!(d.next_event(), Err(ProtoError::BadHeader(_))),
                "{line:?}"
            );
        }
    }

    #[test]
    fn an_endless_line_is_cut() {
        let mut d = Decoder::source();
        d.feed(b"C0644 5 ");
        d.feed(&vec![b'a'; MAX_LINE + 10]);
        assert_eq!(d.next_event(), Err(ProtoError::LineTooLong));
    }

    #[test]
    fn a_bad_byte_after_the_data_is_refused() {
        let mut d = Decoder::source();
        d.feed(b"C0644 1 a\nxZ");
        assert!(matches!(d.next_event(), Ok(Some(Event::FileHeader { .. }))));
        assert!(matches!(d.next_event(), Ok(Some(Event::Data(_)))));
        assert!(matches!(
            d.next_event(),
            Err(ProtoError::UnexpectedRecord(b'Z'))
        ));
    }

    #[test]
    fn a_nonzero_reply_byte_in_the_wrong_role_is_refused() {
        let mut d = Decoder::replies();
        d.feed(b"C0644 1 a\n");
        assert!(d.next_event().is_err());
    }
}
