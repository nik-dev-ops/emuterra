//! The attributes of a file, as SFTP v3 carries them.
//!
//! > **Attributes**: `flags` bitmask (SIZE, UIDGID, PERMISSIONS, ACMODTIME,
//! > EXTENDED) → parse only the available ones; a missing `uid/gid` ≠ 0.
//!
//! That last part is the whole point. A server that does not send the `UIDGID`
//! flag has **not** said "the owner is 0". Every field is therefore an
//! [`Option`], and a field the flags did not mention is `None`.
//!
//! The `uid` and the `gid` travel **together** under one flag, so a decoded
//! attribute always has both of them or neither of them. A hand-built
//! [`Attrs`] with only one of them is a programming mistake, and the encoder
//! writes the other one as `0` — the protocol has no way to say "the owner is
//! known and the group is not".

use crate::codec::{CodecError, Reader, Writer};

/// The flag that says the size follows.
pub const FLAG_SIZE: u32 = 0x0000_0001;
/// The flag that says the owner and the group follow.
pub const FLAG_UIDGID: u32 = 0x0000_0002;
/// The flag that says the permissions follow.
pub const FLAG_PERMISSIONS: u32 = 0x0000_0004;
/// The flag that says the access and the modification time follow.
pub const FLAG_ACMODTIME: u32 = 0x0000_0008;
/// The flag that says a list of extended attributes follows.
pub const FLAG_EXTENDED: u32 = 0x8000_0000;

/// The attributes of a file.
///
/// Every field is an [`Option`]: `None` means **the server did not say**,
/// which is not the same as zero and is not the same as "empty".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Attrs {
    /// The size in bytes — `None` when the server did not send it.
    pub size: Option<u64>,
    /// The owner — `None` when the server did not send it.
    pub uid: Option<u32>,
    /// The group — `None` when the server did not send it.
    pub gid: Option<u32>,
    /// The permission bits — `None` when the server did not send them.
    pub permissions: Option<u32>,
    /// The access time, in seconds since the epoch — `None` when absent.
    pub atime: Option<u32>,
    /// The modification time, in seconds since the epoch — `None` when absent.
    pub mtime: Option<u32>,
    /// The extended attributes, in the order the server sent them.
    pub extended: Vec<(String, Vec<u8>)>,
}

impl Attrs {
    /// Attributes with nothing in them.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Attributes that carry only a size.
    pub fn with_size(size: u64) -> Self {
        Self {
            size: Some(size),
            ..Self::default()
        }
    }

    /// The flags this attribute set encodes.
    pub fn flags(&self) -> u32 {
        let mut flags = 0;
        if self.size.is_some() {
            flags |= FLAG_SIZE;
        }
        if self.uid.is_some() || self.gid.is_some() {
            flags |= FLAG_UIDGID;
        }
        if self.permissions.is_some() {
            flags |= FLAG_PERMISSIONS;
        }
        if self.atime.is_some() || self.mtime.is_some() {
            flags |= FLAG_ACMODTIME;
        }
        if !self.extended.is_empty() {
            flags |= FLAG_EXTENDED;
        }
        flags
    }

    /// Whether the attributes say nothing at all.
    pub fn is_empty(&self) -> bool {
        self.size.is_none()
            && self.uid.is_none()
            && self.gid.is_none()
            && self.permissions.is_none()
            && self.atime.is_none()
            && self.mtime.is_none()
            && self.extended.is_empty()
    }

    /// Writes the attributes into a packet.
    pub(crate) fn encode(&self, w: &mut Writer) {
        w.u32(self.flags());
        if let Some(size) = self.size {
            w.u64(size);
        }
        if self.uid.is_some() || self.gid.is_some() {
            w.u32(self.uid.unwrap_or(0));
            w.u32(self.gid.unwrap_or(0));
        }
        if let Some(permissions) = self.permissions {
            w.u32(permissions);
        }
        if self.atime.is_some() || self.mtime.is_some() {
            w.u32(self.atime.unwrap_or(0));
            w.u32(self.mtime.unwrap_or(0));
        }
        if !self.extended.is_empty() {
            w.u32(self.extended.len() as u32);
            for (name, data) in &self.extended {
                w.string(name.as_bytes());
                w.string(data);
            }
        }
    }

    /// Reads the attributes out of a packet.
    pub(crate) fn decode(r: &mut Reader<'_>) -> Result<Self, CodecError> {
        let flags = r.u32()?;
        let mut attrs = Attrs::default();
        if flags & FLAG_SIZE != 0 {
            attrs.size = Some(r.u64()?);
        }
        if flags & FLAG_UIDGID != 0 {
            attrs.uid = Some(r.u32()?);
            attrs.gid = Some(r.u32()?);
        }
        if flags & FLAG_PERMISSIONS != 0 {
            attrs.permissions = Some(r.u32()?);
        }
        if flags & FLAG_ACMODTIME != 0 {
            attrs.atime = Some(r.u32()?);
            attrs.mtime = Some(r.u32()?);
        }
        if flags & FLAG_EXTENDED != 0 {
            let count = r.u32()? as usize;
            // Every entry needs at least two four-byte lengths, so a count
            // that is larger than the bytes left in the packet is a fault and
            // not a long list.
            if count > r.remaining() / 8 {
                return Err(CodecError::Malformed(
                    "an extended attribute count the packet cannot hold",
                ));
            }
            for _ in 0..count {
                let name = r.string()?;
                let data = r.string()?;
                attrs
                    .extended
                    .push((String::from_utf8_lossy(name).into_owned(), data.to_vec()));
            }
        }
        Ok(attrs)
    }
}

#[cfg(test)]
mod tests {
    use super::{Attrs, FLAG_SIZE};

    #[test]
    fn the_flags_follow_the_fields() {
        assert_eq!(Attrs::empty().flags(), 0);
        assert_eq!(Attrs::with_size(7).flags(), FLAG_SIZE);
    }
}
