//! The SFTP v3 codec, as tests.
//!
//! Every claim in this file is about **bytes**: a packet that goes in comes
//! out the same, a packet that is too big is refused, and a packet that ends
//! early is an error and not a panic.
//!
//! * the **bound** — a length above `transfer.max_packet_kb` must be refused
//!   **before** the payload is allocated, because a hostile server must cost
//!   a bounded amount; and

use std::io::Read;

use emuterra_sshfs::attrs::{Attrs, FLAG_PERMISSIONS};
use emuterra_sshfs::codec::{CodecError, OpenFlags, Packet, Request, Response};
use emuterra_sshfs::{read_packet, Handle, NameEntry, RemotePath, StatusCode, PROTOCOL_VERSION};

/// The bound the tests use — big enough for every packet here.
const BOUND: usize = 1024 * 1024;

/// The path of this crate's own manifest, for the dependency check.
const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

// ---------------------------------------------------------------------------
// The round trips
// ---------------------------------------------------------------------------

/// Every request the codec knows comes back exactly as it went in.
#[test]
fn every_request_round_trips() {
    let attrs = Attrs {
        size: Some(4096),
        uid: Some(1000),
        gid: Some(1000),
        permissions: Some(0o644),
        atime: Some(1_700_000_000),
        mtime: Some(1_700_000_001),
        extended: vec![("vendor@example.com".to_string(), vec![1u8, 2, 3])],
    };

    let requests = vec![
        Request::Init {
            version: PROTOCOL_VERSION,
        },
        Request::Open {
            id: 1,
            path: RemotePath::from_text("/srv/web-1.log"),
            flags: OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT | OpenFlags::TRUNC),
            attrs: Attrs::empty(),
        },
        Request::Close {
            id: 2,
            handle: Handle::from_text("h1"),
        },
        Request::Read {
            id: 3,
            handle: Handle::from_text("h2"),
            offset: 0,
            length: 32_768,
        },
        Request::Write {
            id: 4,
            handle: Handle::from_text("h3"),
            offset: 1024,
            data: vec![7u8; 100],
        },
        Request::Lstat {
            id: 5,
            path: RemotePath::from_text("/srv"),
        },
        Request::Fstat {
            id: 6,
            handle: Handle::from_text("h4"),
        },
        Request::Setstat {
            id: 7,
            path: RemotePath::from_text("/srv/web-1.log"),
            attrs: attrs.clone(),
        },
        Request::Fsetstat {
            id: 8,
            handle: Handle::from_text("h5"),
            attrs: attrs.clone(),
        },
        Request::Opendir {
            id: 9,
            path: RemotePath::from_text("/srv"),
        },
        Request::Readdir {
            id: 10,
            handle: Handle::from_text("h6"),
        },
        Request::Remove {
            id: 11,
            path: RemotePath::from_text("/srv/web-1.log"),
        },
        Request::Mkdir {
            id: 12,
            path: RemotePath::from_text("/srv/new"),
            attrs: attrs.clone(),
        },
        Request::Rmdir {
            id: 13,
            path: RemotePath::from_text("/srv/old"),
        },
        Request::Realpath {
            id: 14,
            path: RemotePath::from_text("/srv/../srv"),
        },
        Request::Stat {
            id: 15,
            path: RemotePath::from_text("/srv/web-1.log"),
        },
        Request::Rename {
            id: 16,
            old: RemotePath::from_text("/srv/a"),
            new: RemotePath::from_text("/srv/b"),
        },
        Request::Readlink {
            id: 17,
            path: RemotePath::from_text("/srv/link"),
        },
        Request::Symlink {
            id: 18,
            target: RemotePath::from_text("/srv/web-1.log"),
            link: RemotePath::from_text("/srv/link"),
        },
        Request::Extended {
            id: 19,
            name: "posix-rename@openssh.com".to_string(),
            args: vec![0, 0, 0, 4],
        },
    ];

    for request in requests {
        let packet = Packet::Request(request.clone());
        let bytes = packet.encode();
        let decoded = Packet::decode(&bytes, BOUND).expect("the packet comes back");
        assert_eq!(decoded, packet, "the request did not come back unchanged");
    }
}

/// Every response the codec knows comes back exactly as it went in.
#[test]
fn every_response_round_trips() {
    let responses = vec![
        Response::Version {
            version: PROTOCOL_VERSION,
            extensions: vec![
                ("posix-rename@openssh.com".to_string(), b"1".to_vec()),
                ("statvfs@openssh.com".to_string(), b"2".to_vec()),
            ],
        },
        Response::Status {
            id: 1,
            code: StatusCode::Ok,
            message: "OK".to_string(),
            language: Some("en-US".to_string()),
        },
        Response::Handle {
            id: 2,
            handle: Handle::from_text("h1"),
        },
        Response::Data {
            id: 3,
            data: vec![9u8; 512],
        },
        Response::Name {
            id: 4,
            names: vec![NameEntry {
                name: RemotePath::from_text("web-1.log"),
                longname: "-rw-r--r-- 1 user group 4096 Oct 21 10:00 web-1.log".to_string(),
                attrs: Attrs {
                    size: Some(4096),
                    uid: Some(1000),
                    gid: Some(1000),
                    permissions: Some(0o644),
                    atime: Some(1_700_000_000),
                    mtime: Some(1_700_000_000),
                    extended: Vec::new(),
                },
            }],
        },
        Response::Attrs {
            id: 5,
            attrs: Attrs {
                size: Some(12),
                uid: Some(0),
                gid: Some(0),
                permissions: Some(0o600),
                atime: Some(1),
                mtime: Some(2),
                extended: vec![("x".to_string(), vec![7u8])],
            },
        },
        Response::ExtendedReply {
            id: 6,
            data: vec![1u8, 2, 3, 4],
        },
    ];

    for response in responses {
        let packet = Packet::Response(response.clone());
        let bytes = packet.encode();
        let decoded = Packet::decode(&bytes, BOUND).expect("the packet comes back");
        assert_eq!(decoded, packet, "the response did not come back unchanged");
    }
}

// ---------------------------------------------------------------------------
// The attributes
// ---------------------------------------------------------------------------

/// Only the fields the flags named are read.
///
/// A server that sends the size and nothing else has said **nothing** about
/// the permissions, and an attribute set that answers `0` for them would be a
/// fact the server never gave.
#[test]
fn attrs_parse_only_the_flagged_fields() {
    let packet = Packet::Response(Response::Attrs {
        id: 1,
        attrs: Attrs::with_size(4096),
    });
    let bytes = packet.encode();
    let decoded = Packet::decode(&bytes, BOUND).expect("the packet comes back");
    let Packet::Response(Response::Attrs { attrs, .. }) = decoded else {
        panic!("the packet is not an ATTRS response");
    };

    assert_eq!(attrs.size, Some(4096));
    assert!(attrs.permissions.is_none(), "the permissions were invented");
    assert!(attrs.atime.is_none(), "the access time was invented");
    assert!(attrs.mtime.is_none(), "the modification time was invented");
    assert!(attrs.extended.is_empty(), "an extended list was invented");

    // And the flags of the decoded set say the same thing: only the size.
    assert_eq!(attrs.flags() & FLAG_PERMISSIONS, 0);
}

/// A missing owner is `None`, and **not** `0`.
#[test]
fn a_missing_uid_is_none_not_zero() {
    let packet = Packet::Response(Response::Attrs {
        id: 1,
        attrs: Attrs::with_size(10),
    });
    let bytes = packet.encode();
    let decoded = Packet::decode(&bytes, BOUND).expect("the packet comes back");
    let Packet::Response(Response::Attrs { attrs, .. }) = decoded else {
        panic!("the packet is not an ATTRS response");
    };

    assert_eq!(attrs.uid, None, "a missing owner must not be zero");
    assert_eq!(attrs.gid, None, "a missing group must not be zero");
    assert_ne!(attrs.uid, Some(0));
    assert_ne!(attrs.gid, Some(0));
}

// ---------------------------------------------------------------------------
// The handles
// ---------------------------------------------------------------------------

/// A handle is **opaque bytes**, and it comes back as the bytes it went out
/// as.
///
/// The draft says a handle is *"an opaque variable-length string"* and that
/// *"the client should not modify or attempt to interpret the file handle
/// strings"*. A handle that holds a `NUL`, a byte that is not UTF-8, or two
/// handles that differ in one invalid byte is still a handle — and a codec
/// that decodes it as text has already modified it.
#[test]
fn an_opaque_handle_keeps_its_bytes() {
    let handles = [
        Handle::from_bytes(vec![0xFF]),
        Handle::from_bytes(vec![0x00, 0x80, 0x81]),
        Handle::from_bytes(b"a".to_vec()),
    ];
    for handle in handles {
        let packet = Packet::Response(Response::Handle { id: 1, handle });
        let bytes = packet.encode();
        let decoded = Packet::decode(&bytes, BOUND).expect("the packet comes back");
        assert_eq!(decoded, packet, "the handle's bytes did not come back");
    }
}

/// Two handles that would be **one text** are two handles.
///
/// This is the pair that a lossy decode collapses: `80` and `81` are both
/// invalid on their own, and both become the same replacement character.
#[test]
fn two_handles_that_would_be_one_text_stay_two_handles() {
    let first = Handle::from_bytes(vec![0x80]);
    let second = Handle::from_bytes(vec![0x81]);
    assert_ne!(first, second, "the two handles are two handles");
    let first_packet = Packet::Response(Response::Handle {
        id: 1,
        handle: first,
    });
    let second_packet = Packet::Response(Response::Handle {
        id: 1,
        handle: second,
    });
    assert_ne!(
        first_packet.encode(),
        second_packet.encode(),
        "the two handles go out as two different byte strings"
    );
}

/// A handle longer than the protocol allows is refused.
///
/// The draft: *"The file handle strings MUST NOT be longer than 256
/// bytes."* A server that breaks that rule has sent a packet this codec
/// refuses — not one it passes on.
#[test]
fn a_handle_over_the_protocol_bound_is_refused() {
    let handle = Handle::from_bytes(vec![0u8; 257]);
    let packet = Packet::Response(Response::Handle { id: 1, handle });
    let bytes = packet.encode();
    let decoded = Packet::decode(&bytes, BOUND);
    assert!(
        decoded.is_err(),
        "a handle over the bound is refused: {decoded:?}"
    );
}

// ---------------------------------------------------------------------------
// The offsets and the names
// ---------------------------------------------------------------------------

/// An offset above four gigabytes comes back exactly.
///
/// *64-bit offsets: `FXP_READ/WRITE` carry `uint64` since version 3* — a file
/// above 4 GiB is ordinary and not a special case.
#[test]
fn a_sixty_four_bit_offset_round_trips() {
    let offset = 5u64 * 1024 * 1024 * 1024 + 12_345;
    assert!(
        offset > u32::MAX as u64,
        "the offset must not fit in 32 bits"
    );

    for request in [
        Request::Read {
            id: 1,
            handle: Handle::from_text("h1"),
            offset,
            length: 4096,
        },
        Request::Write {
            id: 2,
            handle: Handle::from_text("h2"),
            offset,
            data: vec![1u8, 2, 3],
        },
    ] {
        let packet = Packet::Request(request.clone());
        let bytes = packet.encode();
        let decoded = Packet::decode(&bytes, BOUND).expect("the packet comes back");
        assert_eq!(decoded, packet, "the offset did not come back");
    }
}

/// A name that is not UTF-8 is displayed escaped and keeps its bytes.
///
/// The display escapes what cannot be shown; the bytes that go back to the
/// server are the bytes that came from it.
#[test]
fn a_non_utf8_name_displays_escaped_and_keeps_its_bytes() {
    let mut bytes = b"caf".to_vec();
    bytes.push(0xFF);
    bytes.extend_from_slice(b"-1");
    let name = RemotePath::new(bytes.clone());

    assert_eq!(name.to_string(), "caf\\xFF-1");
    assert_eq!(name.as_bytes(), bytes.as_slice());

    // And the name survives a round trip through a packet.
    let packet = Packet::Response(Response::Name {
        id: 1,
        names: vec![NameEntry {
            name: name.clone(),
            longname: String::new(),
            attrs: Attrs::empty(),
        }],
    });
    let encoded = packet.encode();
    let decoded = Packet::decode(&encoded, BOUND).expect("the packet comes back");
    let Packet::Response(Response::Name { names, .. }) = decoded else {
        panic!("the packet is not a NAME response");
    };
    assert_eq!(names[0].name.as_bytes(), bytes.as_slice());
    assert_eq!(names[0].name.to_string(), "caf\\xFF-1");
}

// ---------------------------------------------------------------------------
// The bound and the truncation
// ---------------------------------------------------------------------------

/// A reader that hands out its **header** and refuses to give the payload.
///
/// It is the instrument of the bound test: a decoder that allocated before
/// it checked the length would come here for the payload, and the refusal
/// would show up as the wrong error.
struct CappedReader {
    header: [u8; 4],
    served: usize,
    refused: bool,
}

impl CappedReader {
    fn new(declared: u32) -> Self {
        Self {
            header: declared.to_be_bytes(),
            served: 0,
            refused: false,
        }
    }
}

impl Read for CappedReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.served >= self.header.len() {
            self.refused = true;
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "the payload was read although the length was refused",
            ));
        }
        let count = buf.len().min(self.header.len() - self.served);
        buf[..count].copy_from_slice(&self.header[self.served..self.served + count]);
        self.served += count;
        Ok(count)
    }
}

/// A length above the bound is refused **before** the payload is allocated.
///
/// The check is made on the four bytes of the header and nothing else is
/// read: the reader in the test refuses to give the payload, and it is asked
/// for exactly four bytes. A decoder that allocated the payload first would
/// read it — and the refusal would come back as an I/O error instead of as
/// the refusal it is.
#[test]
fn a_packet_longer_than_the_bound_is_refused_before_allocation() {
    let mut reader = CappedReader::new(1_000_000);
    let error = read_packet(&mut reader, 64 * 1024).expect_err("the length must be refused");

    match error {
        CodecError::TooLarge { declared, limit } => {
            assert_eq!(declared, 1_000_000, "the refusal must name the length");
            assert_eq!(limit, 64 * 1024, "the refusal must name the bound");
        }
        other => panic!("the length was not refused: {other}"),
    }

    assert_eq!(
        reader.served, 4,
        "the payload was read although the length was refused"
    );
    assert!(!reader.refused, "the reader was asked for the payload");
}

/// A packet that ends early is an error, and never a panic.
///
/// Every truncation of a real packet is tried, and the bytes that are not a
/// packet at all are tried too: the codec's answer may only be an error.
#[test]
fn a_truncated_packet_is_an_error_not_a_panic() {
    let packet = Packet::Response(Response::Data {
        id: 7,
        data: vec![3u8; 64],
    });
    let bytes = packet.encode();

    for cut in 0..bytes.len() {
        let error =
            Packet::decode(&bytes[..cut], BOUND).expect_err("a truncated packet must be an error");
        assert!(
            matches!(
                error,
                CodecError::Truncated { .. } | CodecError::Malformed(_)
            ),
            "a truncated packet gave {error}"
        );
    }

    // And bytes that are not a packet at all.
    for junk in [
        vec![],
        vec![0],
        vec![0, 0, 0],
        vec![0xff, 0xff, 0xff, 0xff, 0x63],
        vec![0, 0, 0, 9, 1, 2, 3, 4, 5],
    ] {
        let error = Packet::decode(&junk, BOUND).expect_err("junk must be an error");
        assert!(
            !matches!(error, CodecError::Io(_)),
            "junk gave an I/O error: {error}"
        );
    }
}

// ---------------------------------------------------------------------------
// The extensions
// ---------------------------------------------------------------------------

/// The extensions of the `VERSION` packet are kept **by name**.
///
/// The name is what a client looks for — `posix-rename@openssh.com` is the
/// name the protocol decides on, and the data beside it is the extension's
/// own business.
#[test]
fn version_extensions_are_kept_by_name() {
    let packet = Packet::Response(Response::Version {
        version: PROTOCOL_VERSION,
        extensions: vec![
            ("posix-rename@openssh.com".to_string(), b"1".to_vec()),
            ("statvfs@openssh.com".to_string(), b"2".to_vec()),
            ("fsync@openssh.com".to_string(), b"1".to_vec()),
        ],
    });
    let bytes = packet.encode();
    let decoded = Packet::decode(&bytes, BOUND).expect("the packet comes back");
    let Packet::Response(Response::Version {
        version,
        extensions,
    }) = decoded
    else {
        panic!("the packet is not a VERSION response");
    };

    assert_eq!(version, PROTOCOL_VERSION);
    let names: Vec<&str> = extensions.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "posix-rename@openssh.com",
            "statvfs@openssh.com",
            "fsync@openssh.com"
        ],
        "the extensions did not keep their names"
    );
    assert_eq!(extensions[0].1, b"1".to_vec(), "the data beside the name");
}

// ---------------------------------------------------------------------------
// The settings and the manifest
// ---------------------------------------------------------------------------

/// The packet bound comes from the schema and from nowhere else.
///
/// `transfer.max_packet_kb` is the key; the codec's limit is its value in
/// bytes, and a change of the setting moves the limit.
#[test]
fn the_bound_comes_from_the_schema() {
    let settings = emuterra_session::Settings::default();
    let limits = emuterra_sshfs::SftpLimits::from_settings(&settings);
    assert_eq!(
        limits.max_packet_bytes,
        256 * 1024,
        "the schema's own default is 256 KiB"
    );

    let mut changed = emuterra_session::Settings::default();
    changed
        .set("transfer.max_packet_kb", "64")
        .expect("the key is in the schema");
    let limits = emuterra_sshfs::SftpLimits::from_settings(&changed);
    assert_eq!(
        limits.max_packet_bytes,
        64 * 1024,
        "the reader follows the settings and not a constant of its own"
    );
}

/// The crate does not depend on the SSH stack.
///
/// The manifest is read, not the dependency graph, because the manifest is
/// the thing that is written.
///
/// The check reads the **dependency lines** and not the whole file: the
/// manifest's own comment says why `russh` is not there, and a check that
/// could not tell a comment from a dependency would have to delete the
/// reason.
///
/// What the rule protects is the **codec**, and the codec is still pure —
/// `the_codec_does_not_use_tokio` says so, and it says it about the codec's
/// own source and not about the manifest.
#[test]
fn the_crate_does_not_depend_on_the_ssh_stack() {
    // The check has to be able to see a dependency in text that contains one.
    let dirty = "[dependencies]\nrussh = \"0.4\"\n";
    let names = dependency_names(dirty);
    assert!(
        names.iter().any(|name| name == "russh"),
        "the check has to see a dependency in text that contains one: {names:?}"
    );

    let manifest = std::fs::read_to_string(MANIFEST).expect("this crate's own manifest");
    let names = dependency_names(&manifest);
    let forbidden: Vec<&String> = names
        .iter()
        .filter(|name| FORBIDDEN.contains(&name.as_str()))
        .collect();
    assert!(
        forbidden.is_empty(),
        "the codec takes a byte stream: it may not depend on {FORBIDDEN:?}, and \
         `Cargo.toml` names {forbidden:?}"
    );
}

/// The packages the crate may not depend on.
const FORBIDDEN: &[&str] = &["russh", "emuterra-sshcore", "russh-sftp"];

/// The **codec** is pure: it does not use `tokio`.
///
/// It reads the codec's own source, because the claim is about the codec
/// and not about the crate: a codec that awaited something would be a codec
/// that could not be tested without a runtime, and the fuzzer (`fuzz_sftp`)
/// throws bytes at it with no runtime at all.
#[test]
fn the_codec_does_not_use_tokio() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/codec.rs"))
        .expect("the codec's own source");
    assert!(
        !source.contains("tokio"),
        "the codec is pure bytes and packets: it may not use `tokio`"
    );
    assert!(
        !source.contains("async fn"),
        "the codec is pure bytes and packets: it may not be async"
    );
}

/// The names of the packages a manifest declares, comments left out.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut section = String::new();
    let mut found: Vec<String> = Vec::new();
    for row in manifest.lines() {
        let trimmed = row.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        if section == "dependencies" || section.starts_with("dependencies.") {
            let key = trimmed.split('=').next().unwrap_or(trimmed).trim();
            if !key.is_empty() {
                found.push(key.trim_matches('"').to_string());
            }
        }
    }
    found
}
