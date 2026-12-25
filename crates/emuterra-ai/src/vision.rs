//! **Vision — an image file goes to the model**.
//!
//! ## Why a **file** and not the screen
//!
//! So the v1 path is a **file on disk**: an image an SFTP download brought, or a
//! screenshot the person took.
//!
//! ## The three rules
//!
//! 1. **The size is checked before the bytes are read.** The bound is `ai.image_max_bytes`
//!    — a key this module reads for the first time and the schema is the only place its
//!    default lives. A file over the bound is refused **with its size and the bound**,
//!    because "the image is too large" sends a person looking for the number.
//! 2. **A file that is not an image is refused.** The program reads the
//!    **type** of an image from its own signature and does not guess: the four
//!    types the Messages API's image block names are the four this module
//!    knows (`image/jpeg`, `image/png`, `image/gif`, `image/webp`).
//! 3. **The image never reaches the text path.** The prompt is the prompt;
//!    the image is a **block beside** it. A program that pasted megabytes of
//!    base64 into the prompt would send the image twice and make the text
//!    unreadable — and the text is what the person sees.
//!
//! ## The block is the provider's own
//!
//! The shape is the Messages API's `ImageBlockParam`, read from the provider's own
//! documentation (<https://platform.claude.com/docs/en/api/messages>):
//!
//! ```json
//! {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "…"}}
//! ```
//!
//! and a message's `content` may be an **array of blocks** — a text block and
//! an image block — which is what [`VisionRequest::messages`] builds.
//!
//! ## No package enters `Cargo.lock`
//!
//! The base64 is **written out here** (thirty lines), the way
//! `crates/emuterra-termcore/src/osc52.rs` writes its own: a base64 crate
//! would be a new name in every consumer's closure for a hundred lines of
//! arithmetic.

use std::fmt;
use std::path::Path;

use emuterra_session::settings::Settings;
use serde_json::{json, Value};

/// The **limits** of a vision request — the one number, read out of the
/// schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisionLimits {
    /// `ai.image_max_bytes` — the size an image may have, in bytes.
    pub max_bytes: u64,
}

impl VisionLimits {
    /// **Reads the bound out of the settings.**
    ///
    /// A key that is absent falls back to the **schema's own** default, so
    /// this module holds no copy of it.
    pub fn from_settings(settings: &Settings) -> VisionLimits {
        VisionLimits {
            max_bytes: settings.int_or_default("ai.image_max_bytes").max(0) as u64,
        }
    }
}

/// The **types of image** the program knows.
///
/// They are the four the Messages API's image block names, and no more: a
/// program that guessed a media type would send a request the provider
/// answers with an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    /// `image/png`
    Png,
    /// `image/jpeg`
    Jpeg,
    /// `image/gif`
    Gif,
    /// `image/webp`
    WebP,
}

impl MediaType {
    /// The media type, as the provider's own documentation spells it.
    pub fn as_str(&self) -> &'static str {
        match self {
            MediaType::Png => "image/png",
            MediaType::Jpeg => "image/jpeg",
            MediaType::Gif => "image/gif",
            MediaType::WebP => "image/webp",
        }
    }

    /// **The type of a file, from its own signature.**
    ///
    /// The signatures are the four the formats define:
    ///
    /// - PNG — `\x89PNG\r\n\x1a\n`;
    /// - JPEG — `\xff\xd8\xff`;
    /// - GIF — `GIF87a` or `GIF89a`;
    /// - WebP — `RIFF….WEBP`.
    ///
    /// `None` is a normal answer: the file is not an image of a type this
    /// program knows.
    pub fn detect(bytes: &[u8]) -> Option<MediaType> {
        if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
            return Some(MediaType::Png);
        }
        if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            return Some(MediaType::Jpeg);
        }
        if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            return Some(MediaType::Gif);
        }
        if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            return Some(MediaType::WebP);
        }
        None
    }
}

/// An **image**, ready to be sent.
#[derive(Clone, PartialEq, Eq)]
pub struct ImageBlock {
    media_type: MediaType,
    data: Vec<u8>,
}

impl ImageBlock {
    /// An image of a known type.
    pub fn new(media_type: MediaType, data: Vec<u8>) -> ImageBlock {
        ImageBlock { media_type, data }
    }

    /// The type of the image.
    pub fn media_type(&self) -> MediaType {
        self.media_type
    }

    /// The image's own bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The size of the image, in bytes.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Whether the image holds nothing.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// The image's bytes, in **base64** — the standard alphabet of RFC 4648.
    pub fn base64(&self) -> String {
        encode_base64(&self.data)
    }

    /// **The provider's image block.**
    ///
    /// ```json
    /// {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "…"}}
    /// ```
    pub fn to_json(&self) -> Value {
        json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": self.media_type.as_str(),
                "data": self.base64(),
            }
        })
    }
}

/// The `Debug` of an image is **its type and its size** and not its bytes.
///
/// An image is megabytes; a `Debug` that printed them would put a wall of
/// base64 into every test failure and every log line.
impl fmt::Debug for ImageBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ImageBlock {{ media_type: {}, bytes: {} }}",
            self.media_type.as_str(),
            self.data.len()
        )
    }
}

/// Everything that can go wrong in reading an image.
///
/// The variants are **facts** and not sentences: a front end cannot tell two
/// refusals apart by reading English, and a script must not have to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisionError {
    /// The file is over the bound. It carries the **size** and the **bound**,
    /// because a refusal a person cannot act on is not a refusal.
    TooLarge { size: u64, limit: u64 },
    /// The file is not an image of a type the program knows.
    NotAnImage { path: String },
    /// The file could not be read.
    Unreadable { path: String, reason: String },
}

impl fmt::Display for VisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { size, limit } => write!(
                f,
                "the image is {size} bytes and the limit is {limit} bytes (ai.image_max_bytes)"
            ),
            Self::NotAnImage { path } => {
                write!(f, "the file {path} is not an image of a known type")
            }
            Self::Unreadable { path, reason } => {
                write!(f, "the file {path} could not be read: {reason}")
            }
        }
    }
}

impl std::error::Error for VisionError {}

/// **Reads an image file** — the size is checked **before** the bytes are
/// read.
///
/// The order is the rule: a file of a gigabyte is refused by its **size**, and
/// the program never holds it in memory. The type is read from the file's own
/// signature, and a file that is not an image is refused.
pub fn read_image(path: &Path, limits: &VisionLimits) -> Result<ImageBlock, VisionError> {
    let named = path.display().to_string();

    // The size first: `metadata` does not read the file's contents.
    let size = std::fs::metadata(path)
        .map_err(|e| VisionError::Unreadable {
            path: named.clone(),
            reason: e.to_string(),
        })?
        .len();
    if size > limits.max_bytes {
        return Err(VisionError::TooLarge {
            size,
            limit: limits.max_bytes,
        });
    }

    let data = std::fs::read(path).map_err(|e| VisionError::Unreadable {
        path: named.clone(),
        reason: e.to_string(),
    })?;

    let media_type = MediaType::detect(&data).ok_or_else(|| VisionError::NotAnImage {
        path: named.clone(),
    })?;

    Ok(ImageBlock::new(media_type, data))
}

/// A **request with an image** — the prompt and the image, side by side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisionRequest {
    prompt: String,
    image: ImageBlock,
}

impl VisionRequest {
    /// A request: a prompt and an image.
    pub fn new(prompt: impl Into<String>, image: ImageBlock) -> VisionRequest {
        VisionRequest {
            prompt: prompt.into(),
            image,
        }
    }

    /// The prompt — the **text** of the request, and nothing else.
    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    /// The image.
    pub fn image(&self) -> &ImageBlock {
        &self.image
    }

    /// **The content blocks** — the text block and the image block.
    ///
    /// The order is the order the provider's own documentation shows: the
    /// text first, the image beside it.
    pub fn content_blocks(&self) -> Vec<Value> {
        vec![text_block(&self.prompt), self.image.to_json()]
    }

    /// **The message** the provider sends: a user turn whose content is the
    /// two blocks.
    pub fn messages(&self) -> Value {
        json!([{ "role": "user", "content": self.content_blocks() }])
    }
}

/// The **text block** of a request.
///
/// It is a function and not a literal at every call site, because the text
/// block is the one place where the image must **not** appear.
pub fn text_block(prompt: &str) -> Value {
    json!({ "type": "text", "text": prompt })
}

/// The **base64** of some bytes — the standard alphabet of RFC 4648, with the
/// padding.
///
/// It is written out here and not taken from a crate: thirty lines of
/// arithmetic are cheaper than a new name in every consumer's closure.
pub fn encode_base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
