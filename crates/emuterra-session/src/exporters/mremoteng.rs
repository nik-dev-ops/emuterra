//! The **mRemoteNG** export — a `confCons.xml`, `ConfVersion="2.6"`.
//!
//! ## The file
//!
//! ```xml
//! <mrng:Connections xmlns:mrng="http://mremoteng.org" Name="Connections"
//!     Export="false" EncryptionEngine="AES" BlockCipherMode="GCM"
//!     KdfIterations="1000" FullFileEncryption="false" Protected="…"
//!     ConfVersion="2.6">
//!   <Node Name="PROD" Type="Container" Expanded="true" …>
//!     <Node Name="web-1" Type="Connection" Hostname="192.0.2.10"
//!           Protocol="SSH2" Port="22" Username="root" Password="…" … />
//!   </Node>
//! </mrng:Connections>
//! ```
//!
//! A folder is a **container** (`Type="Container"`), nested as the tree is,
//! and an empty folder is an empty container. A host is a `Connection` with
//! `Protocol="SSH2"`.
//!
//! ## The encryption — mRemoteNG's, reproduced in `emuterra-core`
//!
//! mRemoteNG (≥ 1.76, `AeadCryptographyProvider`) encrypts a field with
//! **AES-256-GCM**, a key from **PBKDF2-HMAC-SHA1** over the file's password,
//! a 16-byte salt, a 16-byte nonce, a 128-bit tag, and the salt as the
//! associated data; the field is `base64(salt ‖ nonce ‖ ciphertext ‖ tag)`.
//! With no password of the person's own the password is mRemoteNG's built-in
//! `mR3m` — so the encryption is **obfuscation**: anyone who has mRemoteNG's
//! source has the key. The summary says so.
//!
//! The root's `Protected` attribute is the encryption of `ThisIsNotProtected`
//! (the default password) or `ThisIsProtected` (a password of the person's
//! own) — the value mRemoteNG decrypts to check the password before it reads
//! anything else. That is why this writer needs the cipher **even without
//! passwords**.
//!
//! **Unverified**: the file has not been opened in mRemoteNG. The attributes
//! a node carries are the ones `ConfVersion` 2.6 writes for an SSH
//! connection; mRemoteNG reads a missing attribute as its default, but that
//! is from reading its deserializer, not from running it.
//!
//! **No private keys**: mRemoteNG keeps an SSH key in a PuTTY session, not in
//! the connection, so the key path is not carried.

use super::{xml_escape, ExportError, ExportFolder, ExportHost, ExportSet, RenderOptions};

/// The marker mRemoteNG encrypts when the file uses its default password.
pub const NOT_PROTECTED: &str = "ThisIsNotProtected";
/// The marker mRemoteNG encrypts when the file has a password of its own.
pub const PROTECTED: &str = "ThisIsProtected";
/// The schema version written.
pub const CONF_VERSION: &str = "2.6";

/// The whole file.
pub fn render(set: &ExportSet, options: &RenderOptions<'_>) -> Result<String, ExportError> {
    let Some(cipher) = options.mremoteng_cipher else {
        return Err(ExportError::Unsupported(
            "the mRemoteNG format needs its cipher (emuterra-core provides it)".to_string(),
        ));
    };
    let protected = cipher(if options.mremoteng_protected {
        PROTECTED
    } else {
        NOT_PROTECTED
    })
    .map_err(ExportError::Write)?;

    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n");
    out.push_str(&format!(
        "<mrng:Connections xmlns:mrng=\"http://mremoteng.org\" Name=\"Connections\" \
         Export=\"false\" EncryptionEngine=\"AES\" BlockCipherMode=\"GCM\" \
         KdfIterations=\"{}\" FullFileEncryption=\"false\" Protected=\"{}\" \
         ConfVersion=\"{CONF_VERSION}\">\r\n",
        options.mremoteng_kdf_iterations,
        xml_escape(&protected)
    ));
    write_level(&mut out, set, None, 1, options, cipher)?;
    out.push_str("</mrng:Connections>\r\n");
    Ok(out)
}

fn write_level(
    out: &mut String,
    set: &ExportSet,
    parent: Option<&str>,
    depth: usize,
    options: &RenderOptions<'_>,
    cipher: super::FieldCipher<'_>,
) -> Result<(), ExportError> {
    let indent = "  ".repeat(depth);
    for folder in set.children_of(parent).collect::<Vec<_>>() {
        out.push_str(&format!("{indent}{}", container_open(folder)));
        write_level(out, set, Some(&folder.path), depth + 1, options, cipher)?;
        out.push_str(&format!("{indent}</Node>\r\n"));
    }
    for host in set.hosts_in(parent).collect::<Vec<_>>() {
        let password = match (&host.password, options.with_passwords) {
            (Some(p), true) => cipher(p.expose()).map_err(ExportError::Write)?,
            _ => String::new(),
        };
        out.push_str(&format!("{indent}{}", connection(host, &password)));
    }
    Ok(())
}

fn container_open(folder: &ExportFolder) -> String {
    format!(
        "<Node Name=\"{}\" Type=\"Container\" Expanded=\"true\" Descr=\"\" Icon=\"mRemoteNG\" \
         Panel=\"General\" Id=\"{}\" Username=\"\" Domain=\"\" Password=\"\" Hostname=\"\" \
         Protocol=\"SSH2\" PuttySession=\"Default Settings\" Port=\"22\">\r\n",
        xml_escape(super::leaf_of(&folder.path)),
        guid(&format!("folder\u{0}{}", folder.path))
    )
}

fn connection(h: &ExportHost, encrypted_password: &str) -> String {
    format!(
        "<Node Name=\"{}\" Type=\"Connection\" Descr=\"{}\" Icon=\"mRemoteNG\" Panel=\"General\" \
         Id=\"{}\" Username=\"{}\" Domain=\"\" Password=\"{}\" Hostname=\"{}\" Protocol=\"SSH2\" \
         PuttySession=\"Default Settings\" Port=\"{}\" />\r\n",
        xml_escape(h.name()),
        xml_escape(&h.bookmark.note),
        guid(&format!(
            "host\u{0}{}\u{0}{}",
            h.folder().unwrap_or_default(),
            h.name()
        )),
        xml_escape(&h.user),
        xml_escape(encrypted_password),
        xml_escape(&h.hostname),
        h.port
    )
}

/// A node's `Id`: a GUID-shaped value, **derived** from the node's path so
/// the same sessions give the same file. mRemoteNG needs the ids to be
/// unique, not random; the version nibble says "random" (4) because that is
/// the only kind of GUID mRemoteNG itself writes.
pub fn guid(seed: &str) -> String {
    let a = fnv1a64(seed.as_bytes(), 0xcbf2_9ce4_8422_2325);
    let b = fnv1a64(seed.as_bytes(), 0x8422_2325_cbf2_9ce4);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_be_bytes());
    bytes[8..].copy_from_slice(&b.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn fnv1a64(bytes: &[u8], basis: u64) -> u64 {
    let mut h = basis;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
