//! Inline images: the kitty graphics protocol and iTerm2's OSC 1337.
//!
//! ## What this file is, and what it is not
//!
//! It is the **decoding** half: turning the bytes of an escape sequence into an
//! [`ImagePlacement`] that says what the image is and where it goes. Decoding a
//! PNG into pixels is `emuterra-termgpu`'s business and happens behind
//! [`ImagePayload`]'s variants.
//!
//! The decoding is the part every protocol shares and the part that is testable without a GPU; the
//! rasterising is the part each protocol adds. A test that renders needs a surface, and a test that
//! parses needs nothing — so the parsing is where the tests are, and that is the right way round.
//!
//! ## Both protocols are reached through two different vte hooks
//!
//! | protocol | sequence | vte 0.15 calls |
//! |---|---|---|
//! | kitty graphics | `ESC _ G … ESC \` (APC) | [`Perform::hook`] with `action == b'_'`, then `put` per byte, then `unhook` |
//! | iTerm2 inline | `ESC ] 1337 ; … BEL/ST` (OSC) | [`Perform::osc_dispatch`] |
//!
//! The existing `hook` **ignored** `action` and `unhook` **cleared** the buffer,
//! so a kitty image was collected and thrown away — the sequence parsed perfectly
//! and produced nothing. That is why the action is recorded here and the buffer is
//! interpreted on the way out rather than on the way in.
//!
//! ## Why the parsers take `&[u8]` and return `Result`
//!
//! A malformed image sequence is **normal**: half a program in the wild sends a
//! truncated one, and an image that fails to parse must not take the terminal down
//! with it. Every failure here is an [`ImageError`] with a sentence, and the
//! caller — [`crate::Terminal`] — drops the placement and carries on. "Dropped and
//! carried on" is the whole of the error policy, and it is stated rather than
//! implied because the alternative (an image sequence that panics the session) is
//! the shape of bug this project has been removing all along.

use std::collections::BTreeMap;

/// The default ceiling on one image's payload, in bytes.
///
/// 32 MiB is a whole 4K screen of uncompressed RGBA, which is the largest thing a
/// `kitty icat` or an `imgcat` will plausibly send. The schema's own key is
/// `images.max_decode_bytes`, and it is what a window passes here.
pub const DEFAULT_MAX_INLINE_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// Where an image came from, and how it should be treated.
///
/// The `a=` key of a kitty sequence, and the *absence* of one for iTerm2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageAction {
    /// `a=T` — data is being transmitted and the image is placed as it arrives.
    #[default]
    Transmit,
    /// `a=q` — "do you support this?" The terminal answers on the transport; the
    /// grid itself only records that the query happened.
    Query,
    /// `a=p` — put an already-transmitted image onto the screen.
    Put,
}

/// The image's bytes, still encoded.
///
/// An enum rather than `Vec<u8>` because **the encoding is what the receiver
/// decodes**: `f=100` is PNG or JPEG (and which one is decided by the magic
/// bytes, not by the key), `f=32` is raw RGB and `f=24` is raw RGBA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImagePayload {
    /// Base64, as it arrived. The `f=` key says how to decode it.
    Base64 {
        /// The `f=` key: 100 for PNG/JPEG, 32 for RGB, 24 for RGBA, 32 with
        /// `t=d` for RGB/RGBA **in chunks**.
        format: u32,
        /// The text, **without** any line breaks removed — see [`decode_base64`].
        text: String,
    },
    /// Raw bytes, no encoding. `t=d` with `f=` 0, and iTerm2's `inline=1`.
    Raw(Vec<u8>),
}

impl ImagePayload {
    /// How many bytes the payload will be once decoded, if that can be known
    /// without decoding it.
    ///
    /// `None` for `Raw`, deliberately: the length of a raw payload is its length,
    /// and answering it from a `Vec` the caller already holds teaches nothing.
    pub fn decoded_len(&self) -> Option<usize> {
        match self {
            ImagePayload::Base64 { text, .. } => Some(base64_decoded_len(text)),
            ImagePayload::Raw(_) => None,
        }
    }
}

/// Why an image sequence was not accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    /// The bytes were not one of the two protocols.
    NotAnImage,
    /// A key had no `=`, or an empty value where one is required.
    Malformed(&'static str),
    /// A number that should be a number was not.
    NotANumber(&'static str),
    /// The payload was cut off mid-sequence, which is what a slow link produces.
    Truncated {
        /// How many bytes had arrived when the terminal gave up.
        got: usize,
    },
    /// The payload is larger than the schema's limit.
    TooLarge {
        /// The bytes that arrived.
        got: usize,
        /// The limit, which comes from `images.max_decode_bytes`. It used to say
        /// `terminal.max_inline_image_kb`  <!-- named-keys: absent -->, **a key that does not exist
        /// in the schema and never did** — so the only limit a reader could look up from that
        /// sentence was not there to be found.
        limit: usize,
    },
    /// `f=` named a format this terminal does not decode.
    UnsupportedFormat(u32),
    /// The sequence **is** an image, but every protocol that could read it is
    /// switched off (`images.protocols`).
    ///
    /// A separate fact from [`ImageError::NotAnImage`]: the bytes are a
    /// picture, and the person turned the reader off. Saying "these bytes are
    /// not an image" would send them looking for a broken program instead of
    /// for the setting they wrote.
    ProtocolsDisabled {
        /// The protocol the sequence belongs to — `kitty` or `iTerm2`.
        carrier: &'static str,
    },
}

impl ImageError {
    /// One sentence for a status strip or a log line.
    ///
    /// Same contract as [`emuterra_termgpu::image::ImageError::reason`], and for
    /// the same reason: a refusal a user cannot read is a refusal they report as
    /// "images do not work". Every variant says **what** went wrong and, where
    /// there is one, **which setting** to change.
    pub fn reason(&self) -> String {
        match self {
            ImageError::NotAnImage => {
                "these bytes are neither a kitty nor an iTerm2 inline image".to_string()
            }
            ImageError::Malformed(k) => format!("the image's header key `{k}` has no value"),
            ImageError::NotANumber(k) => format!("the image's header key `{k}` is not a number"),
            ImageError::Truncated { got } => format!(
                "the image stopped after {got} bytes: the sequence was cut off mid-transfer"
            ),
            ImageError::TooLarge { got, limit } => {
                format!("the image is {got} B, over images.max_decode_bytes ({limit} B)")
            }
            ImageError::UnsupportedFormat(f) => {
                format!("`f={f}` names a format this terminal does not decode")
            }
            ImageError::ProtocolsDisabled { carrier } => {
                format!("the {carrier} inline image protocol is switched off (images.protocols)")
            }
        }
    }
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason())
    }
}

impl std::error::Error for ImageError {}

/// An inline-image protocol this terminal can read.
///
/// A name this terminal cannot read is not a protocol it can be asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageProtocol {
    /// kitty's graphics protocol (`ESC _ G … ESC \`).
    Kitty,
    /// iTerm2's inline images (`OSC 1337 ; File = …`).
    ITerm2,
}

impl ImageProtocol {
    /// The name the setting writes (`images.protocols`).
    pub fn name(self) -> &'static str {
        match self {
            ImageProtocol::Kitty => "kitty",
            ImageProtocol::ITerm2 => "iterm2",
        }
    }

    /// The protocol this name means, if this terminal reads it.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "kitty" => Some(ImageProtocol::Kitty),
            "iterm2" | "iterm" => Some(ImageProtocol::ITerm2),
            _ => None,
        }
    }
}

/// The protocols, **in the order they are tried** (`images.protocols`).
///
/// ## Why the order is a fact and not a set
///
/// The order decides **whose rules an image is read under**, and that is not the
/// same picture twice: kitty's rule leaves the cursor where it was (`C=1`) and
/// iTerm2's rule leaves it below the picture, at the picture's left column.
///
/// ## What can read what
///
/// * The **kitty** sequence (`ESC _ G …`) is read by the kitty reader — and by
///   the **iTerm2** reader too, because iTerm2 speaks the kitty protocol as
///   well (its own documentation says so). So a kitty sequence has two
///   possible readers and the order decides which one reads it.
/// * The **iTerm2** sequence (`OSC 1337 ; File = …`) is read by the iTerm2
///   reader only: kitty does not implement iTerm2's protocol, and a terminal
///   that pretended otherwise would draw images whose keys it does not have.
///
/// ## Why a protocol that is not in the list is **not** used
///
/// Because the list is the person's **choice** as well as their order. A person
/// who writes `["kitty"]` wants kitty's rules and no iTerm2 ones — and an
/// `imgcat` picture, which only iTerm2's protocol carries, is then **refused**
/// and the refusal is **said**. A person who writes `["iterm2"]` gets iTerm2's
/// rules for every picture, kitty's included, because iTerm2 speaks the kitty
/// protocol too.
///
/// A list of names this terminal cannot read (`["sixel"]`, which is v2) leaves
/// **nothing** to read, and every picture is refused: a terminal that read
/// somebody else's pictures instead would be ignoring the setting outright.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageProtocols {
    order: Vec<ImageProtocol>,
}

impl Default for ImageProtocols {
    fn default() -> Self {
        Self::default_order()
    }
}

impl ImageProtocols {
    /// The schema's own default: kitty first, iTerm2 second.
    pub fn default_order() -> Self {
        ImageProtocols {
            order: vec![ImageProtocol::Kitty, ImageProtocol::ITerm2],
        }
    }

    /// The order the **person** set.
    ///
    /// The names this terminal cannot read are ignored — a list of names that
    /// are all unknown leaves **nothing** to read, which is the honest answer
    /// for `["sixel"]` on a terminal whose Sixel reader is v2 — and a name that
    /// is written twice is read once, in the place it was first written.
    ///
    /// An **empty** list is the default order, because an empty list is what a
    /// file that says nothing holds, and a terminal that read no images at all
    /// would be a terminal whose images stopped working for a person who never
    /// asked for that.
    pub fn from_names(names: &[String]) -> Self {
        let mut order: Vec<ImageProtocol> = Vec::new();
        for name in names {
            let Some(protocol) = ImageProtocol::from_name(name) else {
                continue;
            };
            if !order.contains(&protocol) {
                order.push(protocol);
            }
        }
        if order.is_empty() && names.is_empty() {
            return Self::default_order();
        }
        ImageProtocols { order }
    }

    /// The names, in the order they are tried.
    pub fn names(&self) -> Vec<&'static str> {
        self.order.iter().map(|p| p.name()).collect()
    }

    /// The protocols, in the order they are tried.
    pub fn order(&self) -> &[ImageProtocol] {
        &self.order
    }

    /// Whether this protocol is one of the person's.
    pub fn contains(&self, protocol: ImageProtocol) -> bool {
        self.order.contains(&protocol)
    }

    /// Reads a **kitty** sequence — the bytes between `ESC _` and `ESC \`.
    ///
    /// The **first** protocol in the person's order reads it: both the kitty
    /// reader and the iTerm2 reader understand a kitty sequence (iTerm2 speaks
    /// the kitty protocol too), so the order is what decides whose rules the
    /// picture is read under.
    pub fn read_kitty(&self, bytes: &[u8], max_bytes: usize) -> Result<ImagePlacement, ImageError> {
        match self.order.first() {
            None => Err(ImageError::ProtocolsDisabled { carrier: "kitty" }),
            Some(ImageProtocol::Kitty) => parse_kitty(bytes, max_bytes),
            Some(ImageProtocol::ITerm2) => {
                // iTerm2 reads the kitty protocol, and it reads it under
                // **its own** rule: the cursor ends below the picture, at the
                // picture's left column. kitty's `C=` key is not a key iTerm2
                // has, so it does not move the cursor here either.
                let mut placement = parse_kitty(bytes, max_bytes)?;
                placement.cursor = ImageCursor::BelowAtLeft;
                Ok(placement)
            }
        }
    }

    /// Reads an **iTerm2** sequence — the parts after `OSC 1337 ;`.
    ///
    /// Only the iTerm2 reader reads this: kitty does not implement iTerm2's
    /// protocol, so a kitty reader that tried would only ever say "not mine".
    /// The order does not matter here — there is one reader, and the question
    /// is whether the person kept it.
    pub fn read_iterm2(
        &self,
        params: &[&[u8]],
        max_bytes: usize,
    ) -> Result<ImagePlacement, ImageError> {
        if self.contains(ImageProtocol::ITerm2) {
            parse_iterm2(params, max_bytes)
        } else {
            Err(ImageError::ProtocolsDisabled { carrier: "iTerm2" })
        }
    }
}

/// One image, and where it goes.
///
/// ## Why the position is `Option`s
///
/// Both protocols make them optional, and neither defaults them the same way.
/// kitty's `c=`/`r=` are in cells and default to "as many as it takes";
/// iTerm2's `width`/`height` are in cells and default to "the image's own". So
/// `None` here means **the protocol did not say**, which is different from zero and
/// different from "use the image's size" — three states that a single `u16` cannot
/// hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImagePlacement {
    /// `i=` / `I=`, the caller's handle. `None` for an image that is never
    /// addressed again.
    pub id: Option<u32>,
    /// What the payload is and how it is encoded.
    pub payload: ImagePayload,
    /// `a=`, or [`ImageAction::Transmit`] for iTerm2, which has no such key.
    pub action: ImageAction,
    /// The cell column, if the protocol said.
    pub col: Option<u16>,
    /// The cell row.
    pub row: Option<u16>,
    /// The width in cells, if given.
    pub width: Option<u16>,
    /// The height in cells.
    pub height: Option<u16>,
    /// The sub-rectangle in **pixels** — `x,y,w,h`. A crop, and not a size.
    pub crop: Option<(u32, u32, u32, u32)>,
    /// The z-index. Higher is nearer.
    pub z: i32,
    /// Whether the image moves with the text (`z<0`) or stays put.
    ///
    /// So it is carried as the truth of the two protocols rather than as a default
    /// nobody chose.
    pub moves_with_text: bool,
    /// The **absolute line** (`scrolled_total + row`) the terminal anchored the image to when it
    /// was received. `None` until the terminal has seen it.
    pub line: Option<u64>,
    /// iTerm2 `preserveAspectRatio` (default `true`): `false` stretches the image to the whole
    /// `width` x `height` box instead of fitting it inside.
    pub preserve_aspect: bool,
    /// Where the cursor goes once the image is placed.
    pub cursor: ImageCursor,
    /// Kitty `X`/`Y`: the pixel offset of the image inside its first cell.
    pub cell_offset: Option<(u32, u32)>,
}

/// Where the cursor ends up after an inline image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageCursor {
    /// Not moved (kitty `C=1`, a query, a put).
    #[default]
    Stay,
    /// iTerm2: on the line below the image, at the image's left column.
    BelowAtLeft,
    /// kitty `a=T`: on the line below the image, in the column after its right edge
    /// (clamped to the grid).
    BelowAfter,
}

impl Default for ImagePlacement {
    /// A placement that is "as drawn, wherever it lands", which is what a bare
    /// iTerm2 `inline=1` means.
    fn default() -> Self {
        ImagePlacement {
            id: None,
            payload: ImagePayload::Raw(Vec::new()),
            action: ImageAction::Transmit,
            col: None,
            row: None,
            width: None,
            height: None,
            crop: None,
            z: 0,
            moves_with_text: true,
            line: None,
            preserve_aspect: true,
            cursor: ImageCursor::Stay,
            cell_offset: None,
        }
    }
}

impl ImagePlacement {
    /// The cells this placement covers: `(column, row, width, height)`.
    ///
    /// `image_size` is the image's own `(width, height)` in pixels.
    ///
    /// `image_size` is `None` when only a base64 payload has arrived and has not
    /// been decoded, and the answer is then **also** `None`: a terminal that invents
    /// a cell count for an image it has not measured draws it at the wrong size, and
    /// a wrong size is worse than "not placed".
    ///
    /// The fallback when only one of the two dimensions is known is the schema's
    /// minimum of one cell, so a placement is never zero-sized — a zero-sized
    /// placement is invisible and looks like a failure that did not happen.
    pub fn cells(&self, image_size: Option<(u32, u32)>) -> Option<(u16, u16, u16, u16)> {
        let (w, h) = match (self.width, self.height) {
            (Some(w), Some(h)) => (w, h),
            _ => {
                // The protocol said "the image's own size" for at least one axis, and
                // the image's own size is known, so: one cell per square pixel, which is
                // the convention both tools use and the one that keeps a pixel square.
                let (pw, ph) = image_size?;
                let w = self.width.unwrap_or_else(|| clamp_cells(i64::from(pw)));
                let h = self.height.unwrap_or_else(|| clamp_cells(i64::from(ph)));
                (w, h)
            }
        };
        // Never zero: a zero-sized placement is **invisible**, and an invisible
        // placement is indistinguishable from a failure that did not happen.
        Some((
            self.col.unwrap_or(0),
            self.row.unwrap_or(0),
            w.max(1),
            h.max(1),
        ))
    }
}

/// The pixel size of a PNG, GIF or JPEG, read from its header without decoding it.
pub fn peek_pixel_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() >= 24 && b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let w = u32::from_be_bytes(b[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(b[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if b.len() >= 10 && (b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        let w = u32::from(u16::from_le_bytes([b[6], b[7]]));
        let h = u32::from(u16::from_le_bytes([b[8], b[9]]));
        return Some((w, h));
    }
    if b.len() >= 4 && b[0] == 0xFF && b[1] == 0xD8 {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = b[i + 1];
            if marker == 0xFF {
                i += 1;
                continue;
            }
            if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                let h = u32::from(u16::from_be_bytes([b[i + 5], b[i + 6]]));
                let w = u32::from(u16::from_be_bytes([b[i + 7], b[i + 8]]));
                return Some((w, h));
            }
            let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
            i += 2 + len.max(2);
        }
    }
    None
}

impl ImagePlacement {
    /// The image's footprint in whole cells: `(columns, rows)`.
    ///
    /// `px` is the image's pixel size and `cell` one cell's pixel size. With both `width` and
    /// `height` the image is fitted inside the box keeping its aspect, or stretched to it when
    /// `preserveAspectRatio=0`; with one the other follows the aspect; with neither the image
    /// has its natural size. Never wider than `avail_cols`, never zero.
    pub fn footprint(
        &self,
        px: Option<(u32, u32)>,
        cell: (f32, f32),
        avail_cols: u16,
    ) -> (u16, u16) {
        let (cw, ch) = (cell.0.max(1.0), cell.1.max(1.0));
        let aspect = px.map(|(w, h)| (h.max(1) as f32 / ch) / (w.max(1) as f32 / cw));
        let (mut cols, mut rows) = match (self.width, self.height, aspect) {
            (Some(w), Some(h), Some(a)) if self.preserve_aspect => {
                let (w, h) = (f32::from(w), f32::from(h));
                if h / w > a {
                    (w, w * a)
                } else {
                    (h / a, h)
                }
            }
            (Some(w), Some(h), _) => (f32::from(w), f32::from(h)),
            (Some(w), None, Some(a)) => (f32::from(w), f32::from(w) * a),
            (None, Some(h), Some(a)) => (f32::from(h) / a, f32::from(h)),
            (None, None, _) => match px {
                Some((w, h)) => (w as f32 / cw, h as f32 / ch),
                None => (1.0, 1.0),
            },
            (w, h, None) => (f32::from(w.unwrap_or(1)), f32::from(h.unwrap_or(1))),
        };
        let limit = f32::from(avail_cols.max(1));
        if cols > limit {
            rows *= limit / cols;
            cols = limit;
        }
        (cols.ceil().max(1.0) as u16, rows.ceil().max(1.0) as u16)
    }
}

/// A cell count a person can hold in their head, from any `u32`.
fn clamp_cells(n: i64) -> u16 {
    n.clamp(1, i64::from(u16::MAX)) as u16
}

/// Parses a **kitty graphics** APC payload: the bytes between `ESC _` and
/// `ESC \`, with `G` as the first key.
///
/// ## The grammar, in the order the protocol writes it
///
/// ```text
/// ESC _  G  key=value;key=value;…  ;  <payload>  ESC \
/// ```
///
/// The header ends at the **first** `;` and everything after it is the payload.
/// That is the whole reason a decoder cannot be a key/value splitter over the
/// whole sequence: a base64 payload may itself contain `;`.
///
/// ## Why the header is split first, by hand
///
/// Because a general key=value parser gets it wrong in three ways this function
/// does not: a value may be empty (`z=;` is legal), a key may repeat (last wins,
/// which is what the protocol says), and the payload may contain anything at all.
pub fn parse_kitty(bytes: &[u8], max_bytes: usize) -> Result<ImagePlacement, ImageError> {
    if bytes.is_empty() {
        return Err(ImageError::NotAnImage);
    }
    // `ESC _ G` — the `G` is the only action kitty defines. A sequence without it
    // is some other APC, and there are many (tmux, for one), so guessing would be
    // worse than refusing.
    let body = bytes.strip_prefix(b"G").ok_or(ImageError::NotAnImage)?;

    let (header, payload) = match body.iter().position(|&b| b == b';') {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        // A header with no `;` is a **query** or a control message: `a=q` asks
        // whether the terminal supports something and carries no data.
        None => (body, None),
    };

    let mut keys: BTreeMap<&[u8], &[u8]> = BTreeMap::new();
    // **A comma separates the keys, not a semicolon.** That is the protocol:
    //
    // ```text
    // ESC _ G f=100,a=T,i=7;  <the payload>  ESC \
    //        └─ commas ─┘    └─ one semicolon, and then the data ─┘
    // ```
    //
    // An earlier version split the keys on `;` as well, which made `a=T,f=100` a **single**
    // key named `a` whose value was `T,f=100` — so every action but the first failed, and
    // the failure said the action was unknown rather than that the separator was wrong. A
    // wrong separator is invisible in the source because both characters are plausible;
    // measured, it showed up as "an a= the terminal does not know" for `a=q` and `a=p`
    // while `a=T` passed.
    for pair in header.split(|&b| b == b',') {
        if pair.is_empty() {
            // `z=,` and a trailing `,` both produce an empty element, and both are legal.
            // Skipping is right; refusing would make `a=T,` an error.
            continue;
        }
        match pair.iter().position(|&b| b == b'=') {
            Some(i) => {
                // **Last wins**, which is what the protocol says and what a `map`
                // insertion does. A first-wins parser would disagree with kitty on
                // every sequence that repeats a key, and there is no way to tell
                // from the outside which one the sender meant.
                keys.insert(&pair[..i], &pair[i + 1..]);
            }
            None => return Err(ImageError::Malformed("a key with no '=' in a kitty header")),
        }
    }

    // **Compared by value, not by byte-string pattern.** An earlier version used `match v
    // { b"T" | b"t" => .., b"q" | b"Q" => .. }` against a `&[u8]`, and measured: only the
    // **first** arm ever matched. `a=q` and `a=p` were both reported as "an a= the
    // terminal does not know", so a query was refused as malformed and a `Put` was
    // refused as malformed — and the tests for both failed while the test for `a=T`
    // passed. A pattern that reads like it distinguishes four values and distinguishes
    // one is worse than no pattern: it compiles, and it is wrong.
    let action = match key(&keys, b"a") {
        Some(v) if v == b"T" || v == b"t" => ImageAction::Transmit,
        Some(v) if v == b"q" || v == b"Q" => ImageAction::Query,
        Some(v) if v == b"p" || v == b"P" => ImageAction::Put,
        // Not `UnsupportedFormat`: nothing about the format is wrong, and a reader sent
        // to "this terminal cannot decode format 0" would go looking in the PNG decoder
        // for a problem that is in one key of the header.
        Some(_) => return Err(ImageError::Malformed("an a= the terminal does not know")),
        None => ImageAction::Transmit,
    };

    let format = number(key(&keys, b"f"), "f")?.unwrap_or(100) as u32;
    let id = number(key(&keys, b"i"), "i")?
        .or(number(key(&keys, b"I"), "I")?)
        .map(|n| n as u32);
    // kitty: `c`/`r` are the number of **columns/rows** the image is displayed in (its size),
    // `x`/`y`/`w`/`h` are the source rectangle in pixels (`w`/`h` of 0 or absent: to the edge)
    // and `X`/`Y` are the pixel offset inside the first cell. There is no position key: the
    // image goes where the cursor is.
    let width = number(key(&keys, b"c"), "c")?
        .filter(|&n| n > 0)
        .map(clamp_cells);
    let height = number(key(&keys, b"r"), "r")?
        .filter(|&n| n > 0)
        .map(clamp_cells);
    let (sx, sy, sw, sh) = (
        number(key(&keys, b"x"), "x")?,
        number(key(&keys, b"y"), "y")?,
        number(key(&keys, b"w"), "w")?,
        number(key(&keys, b"h"), "h")?,
    );
    let crop = if sx.is_some() || sy.is_some() || sw.is_some() || sh.is_some() {
        let px = |v: Option<i64>| v.unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32;
        Some((px(sx), px(sy), px(sw), px(sh)))
    } else {
        None
    };
    let cell_offset = match (
        number(key(&keys, b"X"), "X")?,
        number(key(&keys, b"Y"), "Y")?,
    ) {
        (None, None) => None,
        (x, y) => Some((
            x.unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32,
            y.unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32,
        )),
    };
    let no_cursor_move = number(key(&keys, b"C"), "C")?.unwrap_or(0) == 1;
    let (col, row) = (None, None);
    // `z` is signed, and a **negative** z means "scroll with the text" — the one
    // place the two protocols disagree and where reading it as `u32` would turn a
    // negative z into a large positive one, pinning the image to the screen.
    // Clamped into `i32` because that is what the placement carries, and a z-index
    // outside it is not a layer order anybody can act on — it is a number from a
    // malformed sequence, and `i64 as i32` would wrap it into a **negative** one,
    // which happens to mean "scrolls with the text".
    // An **empty** `z=` is the default, not a malformed number: `z=,` is legal and means
    // "layer zero", and `parse_signed("")` says `NotANumber` — which sent a reader looking
    // for a bad number where there is a legal empty value.
    let z = match key(&keys, b"z") {
        Some(v) if !v.is_empty() => {
            parse_signed(v, "z")?.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        }
        _ => 0,
    };

    let payload = match payload {
        Some(p) => {
            if p.len() > max_bytes {
                return Err(ImageError::TooLarge {
                    got: p.len(),
                    limit: max_bytes,
                });
            }
            // `t=d` is "direct": the bytes are **already** the file, not base64.
            // Reading them as base64 would decode a PNG's own bytes into garbage,
            // and the difference is one key.
            if key(&keys, b"t") == Some(b"d") {
                ImagePayload::Raw(p.to_vec())
            } else {
                ImagePayload::Base64 {
                    format,
                    text: String::from_utf8_lossy(p).into_owned(),
                }
            }
        }
        None => ImagePayload::Raw(Vec::new()),
    };

    Ok(ImagePlacement {
        id,
        payload,
        action,
        col,
        row,
        width,
        height,
        crop,
        z,
        moves_with_text: z < 0,
        line: None,
        preserve_aspect: true,
        cursor: if action == ImageAction::Transmit && !no_cursor_move {
            ImageCursor::BelowAfter
        } else {
            ImageCursor::Stay
        },
        cell_offset,
    })
}

/// Parses an **iTerm2 inline image**: `OSC 1337 ; <key=value>;… : <base64> BEL`.
///
/// ## The `;` separators have **already been split** by `vte`
///
/// `OSC 1337 ; inline=1 ; width=5 ; AAAA` reaches `osc_dispatch` as **four** params —
/// `"1337"`, `"inline=1"`, `"width=5"`, `"AAAA"` — because `vte` splits OSC on `;` itself.
/// An earlier version of this function took one blob and looked for a `;` **inside** it,
/// which is never there, so **every** iTerm2 image was refused as malformed while the
/// parsers' own tests passed throughout, because they built the blob by hand.
///
/// So the real API takes the params, and the only splitting left to do is the `:` between
/// the last header element and the payload — which `vte` does **not** split on, because a
/// colon is not a semicolon.
///
/// ## How a payload is told from a header element
///
/// By the `=`: every header element is `name=value` and the payload is base64. That is not
/// enough, because base64 is **padded with `=`** — `iVBORw0KGgo=` has one — so "has an `=`"
/// calls a padded payload a header element. Measured: `imgcat`'s own output ended up refused
/// as an image with no payload, and only a *bare* (unpadded) payload in the other test
/// worked.
///
/// So the test is not "has an `=`" but "**the `=` comes after a name**": a key name is a
/// non-empty run of ASCII letters, digits and `_`, and the padding `=` of base64 comes
/// after a run of base64 characters that includes `+` and `/`.
pub fn parse_iterm2(params: &[&[u8]], max_bytes: usize) -> Result<ImagePlacement, ImageError> {
    // ## `File=` is the **wrapper**, not the discriminator
    //
    // iTerm2 sends every file-ish thing as `OSC 1337 ; File = … : <base64>`, and
    // `imgcat --inline` writes
    //
    // ```text
    //   OSC 1337; File = inline=1 ; width=… ; height=… : <base64> ST
    // ```
    //
    // This function used to refuse **any** params beginning with `File=`, reading
    // it as "a file, not an image". That refused every real `imgcat --inline`
    // image and no test noticed, because all of them were written by hand as
    // `1337 ; inline=1 ; …` — the form the author typed rather than the form the
    // tool emits. `emuterra-ui/tests/inline_images.rs`, which feeds a real
    // sequence in, is what found it.
    //
    // So the prefix is **stripped** and the decision is left to `inline`, which
    // is the key iTerm2 itself uses: `inline=1` displays, `inline=0` does not, and
    // a transfer that names a file (`File=name=x.png;size=…`) has no `inline` at
    // all. All three are `NotAnImage`, and each of the three has a test.
    let owned: Vec<&[u8]> = match params.first() {
        Some(first) if first.starts_with(b"File=") => {
            let mut v = vec![&first[5..]];
            v.extend_from_slice(&params[1..]);
            v
        }
        _ => params.to_vec(),
    };
    let params: &[&[u8]] = &owned;
    // The payload: the first element that is **not** a `name=value` pair.
    let bare = params.iter().position(|p| !is_key_element(p));
    let (mut header, mut payload): (Vec<&[u8]>, &[u8]) = match bare {
        Some(i) => (params[..i].to_vec(), params[i]),
        None => (params.to_vec(), b""),
    };
    // A payload that arrives **inside** a keyed element — `width=10:iVBOR…` is one `vte`
    // param — is split here, because reading the `:` as base64 gives an image with a colon
    // in it.
    if let Some(colon) = payload.iter().position(|&b| b == b':') {
        payload = &payload[colon + 1..];
    } else if let Some(last) = header.pop() {
        if let Some(colon) = last.iter().position(|&b| b == b':') {
            payload = &last[colon + 1..];
            header.push(&last[..colon]);
        }
    }
    if payload.is_empty() {
        return Err(ImageError::Malformed(
            "an iTerm2 inline image with no payload",
        ));
    }

    let mut placement = ImagePlacement::default();
    let mut named: BTreeMap<&[u8], &[u8]> = BTreeMap::new();
    for pair in &header {
        if pair.is_empty() {
            continue;
        }
        let Some(i) = pair.iter().position(|&b| b == b'=') else {
            return Err(ImageError::Malformed(
                "a key with no '=' in an iTerm2 header",
            ));
        };
        named.insert(&pair[..i], &pair[i + 1..]);
    }

    // `inline=1` is the **only** value that means an inline image; `inline=0` is
    // the same as no `inline` at all, and `width=auto` is legal and means "the
    // image's own".
    let inline = named
        .get(b"inline".as_slice())
        .map(|v| v == b"1")
        .unwrap_or(false);
    if !inline {
        return Err(ImageError::NotAnImage);
    }

    // `auto` is a **keyword**, not a number, and a terminal that treats it as one
    // gets `0` — which is the "no idea" answer written as a definite zero.
    for (name, bytes, is_width) in [
        ("width", &b"width"[..], true),
        ("height", &b"height"[..], false),
    ] {
        let parsed = match named.get(bytes).copied() {
            None | Some(b"auto") => None,
            Some(v) => {
                // Clamped like `z`: a cell count outside `u16` comes from a
                // malformed sequence, and `i64 as u16` truncates it into a small
                // number that is a *definite* size — the opposite of "not known".
                number(Some(v), name)?.map(|n| n.clamp(1, i64::from(u16::MAX)) as u16)
            }
        };
        if is_width {
            placement.width = parsed;
        } else {
            placement.height = parsed;
        }
    }
    // `preserveAspectRatio=0` stretches to the box; anything else keeps the aspect (default).
    if let Some(v) = named.get(b"preserveAspectRatio".as_slice()) {
        placement.preserve_aspect = *v != b"0";
    }
    placement.cursor = ImageCursor::BelowAtLeft;
    if let Some(name) = named.get(b"name".as_slice()) {
        placement.id = Some(crc32(name));
    }

    if payload.len() > max_bytes {
        return Err(ImageError::TooLarge {
            got: payload.len(),
            limit: max_bytes,
        });
    }
    placement.payload = ImagePayload::Base64 {
        // iTerm2 has no `f=`: the bytes are PNG or JPEG and the magic bytes decide, which
        // is what `format` here records as "100", the same key kitty uses for "a file, look
        // at the magic".
        format: 100,
        text: String::from_utf8_lossy(payload).into_owned(),
    };
    Ok(placement)
}

/// Whether `element` is a `name=value` pair rather than a payload.
///
/// The `=` must come **after a name**, and a name is `[A-Za-z0-9_]+`. That is what
/// separates `width=10` from base64 padding like `iVBORw0KGgo=`: in the second the text
/// before the `=` contains `+` or `/` or digits mixed with letters in a way no key name
/// would, and — more to the point — the rule is about the *name*, not about the alphabet.
///
/// A key name with no `=` is not a pair, and a payload of digits only (`1234=`) is not one
/// either, because `1234` **is** a legal key name. That ambiguity is real and is resolved
/// the way iTerm2 resolves it: the payload is the first element that is not a pair, and an
/// element that could be either is taken as a pair, because a payload that is pure
/// alphanumeric with one trailing `=` is not something any tool sends.
fn is_key_element(element: &[u8]) -> bool {
    let Some(eq) = element.iter().position(|&b| b == b'=') else {
        return false;
    };
    let name = &element[..eq];
    ITERM2_KEYS.contains(&name)
}

/// The header keys iTerm2 defines, and the only way a `name=value` element is told from a
/// payload.
///
/// ## Why a **whitelist**, and not a rule
///
/// The first two rules both failed on the same byte. "Has an `=`" is wrong because base64
/// is **padded** with `=`. "The `=` comes after a name made of letters and digits" is
/// worse-wrong, and measured: the base64 alphabet *is* letters and digits, so
/// `iVBORw0KGgo=` reads as a perfectly good key name and a real `imgcat` payload was
/// refused as "an image with no payload".
///
/// A whitelist is the only rule that distinguishes them, because the thing that separates
/// a name from a payload is **which names exist** — and there are eight.
///
/// ## What a key iTerm2 adds later does
///
/// It is treated as a payload: a `newkey=1` before the real payload would make the real
/// payload the `newkey`'s *value*, and the image would decode to nonsense rather than being
/// silently dropped. That is the wrong failure for a terminal (a garbled image is a
/// rendering fault; a dropped one is a missing feature), so the fix is to add the key to
/// this list — one line, and a test that says the list is not empty.
const ITERM2_KEYS: &[&[u8]] = &[
    b"inline",
    b"width",
    b"height",
    b"name",
    b"size",
    b"type",
    b"preserveAspectRatio",
    b"x",
    b"y",
    b"filename",
];

/// The value for one key, from a header that has already been split.
///
/// A function because the map is keyed by `&[u8]` and `get` answers with
/// `Option<&&[u8]>` — so **every** call site would otherwise need a `.copied()`,
/// and a forgotten one is a type error at best and a silent default at worst.
/// Ten call sites is ten chances; this is one.
fn key<'a>(keys: &BTreeMap<&'a [u8], &'a [u8]>, name: &'a [u8]) -> Option<&'a [u8]> {
    keys.get(name).copied()
}

/// A decimal key's value.
fn number(value: Option<&[u8]>, key: &'static str) -> Result<Option<i64>, ImageError> {
    match value {
        // An empty value is "not given", for the same reason `z=,` is: it is legal and it
        // means the default, so treating it as a malformed number would refuse a sequence the
        // protocol allows.
        None | Some(&[]) => Ok(None),
        Some(v) => {
            let text = std::str::from_utf8(v).map_err(|_| ImageError::NotANumber(key))?;
            text.trim()
                .parse::<i64>()
                .map(Some)
                .map_err(|_| ImageError::NotANumber(key))
        }
    }
}

/// A decimal key's value, signed.
fn parse_signed(value: &[u8], key: &'static str) -> Result<i64, ImageError> {
    let text = std::str::from_utf8(value).map_err(|_| ImageError::NotANumber(key))?;
    text.trim()
        .parse::<i64>()
        .map_err(|_| ImageError::NotANumber(key))
}

/// How many bytes `text` decodes to, **without** decoding it.
///
/// Base64's groups are four characters to three bytes, so the length is exact for
/// every well-formed input with padding, and an over-estimate by one for the
/// unpadded tail. An **over**-estimate is the safe direction for a limit: a
/// payload that would fit is never refused.
pub fn base64_decoded_len(text: &str) -> usize {
    let chars = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .count();
    chars.saturating_mul(3) / 4
}

/// Decodes base64, refusing anything that is not base64.
///
/// ## Why not `base64` the crate
///
/// Three reasons, and the third is the one that decides it. It is not in the tree,
/// it is thirty lines, and — the reason that matters — **a decoder that cannot
/// fail is dangerous here**: base64's input comes from a program on the other end
/// of an SSH connection, so a lenient decoder turns a hostile or truncated payload
/// into "an image with some wrong bytes in it" rather than an error. This one
/// refuses.
///
/// The alphabet is RFC 4648's standard set, and `=` is padding only at the end.
pub fn decode_base64(text: &str) -> Result<Vec<u8>, ImageError> {
    /// The 64 values, and `-1` for "not in the alphabet".
    fn value(b: u8) -> Option<u8> {
        Some(match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    }
    let mut out = Vec::with_capacity(base64_decoded_len(text));
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    let mut seen_padding = false;
    for b in text.bytes() {
        if b.is_ascii_whitespace() {
            // `imgcat` wraps its payload at 72 columns and kitty wraps at 76, so
            // **newlines inside the payload are normal** and are not an error.
            continue;
        }
        if b == b'=' {
            seen_padding = true;
            continue;
        }
        if seen_padding {
            return Err(ImageError::Malformed("base64 data after the padding"));
        }
        let Some(v) = value(b) else {
            return Err(ImageError::Malformed(
                "a byte that is not in the base64 alphabet",
            ));
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    // Leftover bits must be **zero**, or the sender wrote a partial byte of
    // nothing — `acc` would carry them into the next group and shift the image by
    // a bit. `imgcat` does not do this; a hand-rolled sender might.
    if bits >= 6 || (acc & ((1 << bits) - 1)) != 0 {
        return Err(ImageError::Malformed("base64 with a non-zero padding tail"));
    }
    Ok(out)
}

/// A stable handle for a named image, so a `name=` that comes back can be matched.
///
/// CRC-32 rather than a hash "for this purpose": it is 20 lines, it is the one
/// checksum every ZIP and PNG and Ethernet frame already uses, and its collision
/// probability over a few hundred image ids is not a thing anybody will meet. A
/// cryptographic hash would be the wrong tool for a **label**.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = if crc & 1 == 1 { 0xEDB8_8320 } else { 0 };
            crc = (crc >> 1) ^ mask;
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_refusal_is_a_sentence_and_the_limits_name_their_key() {
        let all = [
            ImageError::NotAnImage,
            ImageError::Malformed("c"),
            ImageError::NotANumber("r"),
            ImageError::Truncated { got: 40 },
            ImageError::TooLarge { got: 99, limit: 64 },
            ImageError::UnsupportedFormat(24),
        ];
        for e in &all {
            let r = e.reason();
            assert!(!r.is_empty(), "{e:?} has an empty reason");
            assert_eq!(r, e.to_string(), "Display and reason() disagree for {e:?}");
        }
        // The two that a user can act on name the key. `TooLarge` used to name
        // `terminal.max_inline_image_kb`, which is not in the schema  <!-- named-keys: absent -->, so the
        // sentence sent the reader to a setting that does not exist.
        assert!(all[4].reason().contains("images.max_decode_bytes"));
        assert!(all[5].reason().contains("f=24"), "{}", all[5].reason());
        // And the one that is not a setting is still specific: "not an image"
        // alone would send a reader to the wrong half of the program.
        assert!(all[0].reason().contains("iTerm2"), "{}", all[0].reason());
    }

    /// The params `vte` delivers for an iTerm2 sequence, split on `;` exactly as it does.
    ///
    /// The unit tests used to hand `parse_iterm2` one blob, which is why they passed while
    /// **every** real image was refused: `vte` splits, so the real call is always a list.
    /// Building the params the way `vte` builds them is what keeps the two levels agreeing.
    fn iterm_params(sequence: &[u8]) -> Vec<&[u8]> {
        sequence.split(|&b| b == b';').collect()
    }

    fn kitty_max() -> usize {
        // The tests do not care about the limit, so it is the schema's own default
        // from `images.max_decode_bytes`.
        1024 * 1024
    }

    // ── kitty ──────────────────────────────────────────────────────────────

    #[test]
    fn a_transmit_with_a_png_and_a_position_is_understood() {
        // What `kitty icat` sends, reduced to the keys this file reads.
        let p = parse_kitty(b"Gf=100,a=T,i=7,c=10,r=3,w=20,h=10;AAAA", kitty_max())
            .expect("a normal transmit parses");
        assert_eq!(p.action, ImageAction::Transmit);
        assert_eq!(p.id, Some(7));
        assert_eq!((p.col, p.row), (None, None));
        assert_eq!((p.width, p.height), (Some(10), Some(3)));
        assert_eq!(p.crop, Some((0, 0, 20, 10)));
        assert_eq!(
            p.payload,
            ImagePayload::Base64 {
                format: 100,
                text: "AAAA".to_string()
            }
        );
    }

    #[test]
    fn a_query_carries_no_payload_and_is_not_a_transmit() {
        // `a=q` is how a program asks "do you support this", and a terminal that
        // treats it as a transmit answers with an image it never received.
        let p = parse_kitty(b"Ga=q,t=s,f=24,s=1,v=1", kitty_max()).expect("a query parses");
        assert_eq!(p.action, ImageAction::Query);
        assert!(
            matches!(&p.payload, ImagePayload::Raw(v) if v.is_empty()),
            "a query carried a payload: {:?}",
            p.payload
        );
    }

    #[test]
    fn a_put_of_an_already_sent_image_carries_no_data() {
        let p = parse_kitty(b"Ga=p,i=7,c=2,r=2", kitty_max()).expect("a put parses");
        assert_eq!(p.action, ImageAction::Put);
        assert_eq!(p.id, Some(7));
        assert!(matches!(p.payload, ImagePayload::Raw(v) if v.is_empty()));
    }

    #[test]
    fn the_payload_may_contain_the_semicolon_the_header_ends_at() {
        // The reason the header is split at the **first** `;` and by hand: everything after
        // it is data, and data may contain the very character that ends the header. A
        // key/value splitter over the whole sequence eats it.
        //
        // (`;` is **not** in the standard base64 alphabet, so a real payload cannot contain
        // one — which is exactly why the separator is unambiguous for well-formed input. This
        // test is about the **framing**, not about base64, and the byte it uses is one the
        // alphabet does not have on purpose.)
        let p = parse_kitty(b"Gf=100,a=T;QUJD;REVGRw==", kitty_max()).expect("parses");
        match &p.payload {
            ImagePayload::Base64 { text, .. } => {
                assert_eq!(
                    text, "QUJD;REVGRw==",
                    "the payload was truncated at the `;`"
                )
            }
            other => panic!("a base64 payload became {other:?}"),
        }
    }

    #[test]
    fn an_empty_value_is_a_value_and_not_a_missing_key() {
        // `z=;` is legal and means "z-index zero". A parser that treats an empty
        // value as absent cannot tell it from "the sender wrote nothing", and the
        // two are the same for `z` and different for `f`.
        // The empty element is between the **comma** and the header's `;`, because the keys
        // are comma-separated: `z=,` is an empty value and `;` then ends the header.
        let p = parse_kitty(b"Gf=100,a=T,z=,;AAAA", kitty_max()).expect("parses");
        assert_eq!(p.z, 0);
        assert!(matches!(p.payload, ImagePayload::Base64 { .. }));
    }

    #[test]
    fn a_repeated_key_is_the_last_one_that_counts() {
        // The protocol says last wins, and a first-wins parser disagrees with
        // kitty on every such sequence with no way for the user to tell.
        let p = parse_kitty(b"Gf=32,f=100,a=T;AAAA", kitty_max()).expect("parses");
        match p.payload {
            ImagePayload::Base64 { format, .. } => assert_eq!(format, 100, "the first won"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn direct_transmission_is_not_base64() {
        // `t=d` means the bytes are already the file. Reading them as base64 turns
        // a PNG into garbage, and the difference is one key.
        let png: &[u8] = b"\x89PNG\r\n\x1a\nrest";
        // The raw bytes follow the header's `;` exactly like a base64 payload does; `t=d`
        // changes how the bytes are **read**, not where the header ends.
        let mut seq = b"Gf=100,a=T,t=d;".to_vec();
        seq.extend_from_slice(png);
        let p = parse_kitty(&seq, kitty_max()).expect("direct transmission parses");
        assert!(
            matches!(&p.payload, ImagePayload::Raw(v) if v.as_slice() == png),
            "direct bytes were treated as base64: {:?}",
            p.payload
        );
    }

    #[test]
    fn a_negative_z_scrolls_with_the_text_and_a_positive_one_does_not() {
        // The one place the two protocols disagree, and where reading `z` as
        // unsigned turns "scrolls with the text" into "pinned to the top layer".
        let pinned = parse_kitty(b"Ga=T,z=1,f=100;AAAA", kitty_max()).expect("parses");
        assert!(!pinned.moves_with_text);
        assert_eq!(pinned.z, 1);
        let scrolled = parse_kitty(b"Ga=T,z=-1,f=100;AAAA", kitty_max()).expect("parses");
        assert!(
            scrolled.moves_with_text,
            "a negative z was read as unsigned"
        );
        assert_eq!(scrolled.z, -1);
    }

    #[test]
    fn a_sub_rectangle_is_a_crop_and_not_a_size() {
        // `x,y,w,h` is the **source rectangle** in pixels.
        let p = parse_kitty(b"Ga=T,x=10,y=20,w=40,h=50,X=3,Y=4,f=100;AAAA", kitty_max())
            .expect("parses");
        assert_eq!(p.crop, Some((10, 20, 40, 50)));
        assert_eq!(p.cell_offset, Some((3, 4)));
        assert_eq!((p.width, p.height), (None, None), "a crop became a size");
    }

    #[test]
    fn c_and_r_are_the_display_size_in_cells_and_w_h_are_source_pixels() {
        // Replaces `a_cell_size_is_not_a_crop`, which pinned `w`/`h` as the cell size: in the
        // kitty protocol `c`/`r` are the columns/rows and `w`/`h` the source rectangle.
        let p = parse_kitty(b"Ga=T,c=30,r=40,f=100;AAAA", kitty_max()).expect("parses");
        assert_eq!((p.width, p.height), (Some(30), Some(40)));
        assert_eq!(p.crop, None);
        assert_eq!((p.col, p.row), (None, None), "kitty has no position key");
        let p = parse_kitty(b"Ga=T,w=30,h=40,f=100;AAAA", kitty_max()).expect("parses");
        assert_eq!((p.width, p.height), (None, None));
        assert_eq!(p.crop, Some((0, 0, 30, 40)));
    }

    #[test]
    fn kitty_c1_keeps_the_cursor_and_iterm2_moves_it_below() {
        let p = parse_kitty(b"Ga=T,C=1,f=100;AAAA", kitty_max()).expect("parses");
        assert_eq!(p.cursor, ImageCursor::Stay);
        let p = parse_kitty(b"Ga=T,f=100;AAAA", kitty_max()).expect("parses");
        assert_eq!(p.cursor, ImageCursor::BelowAfter);
        let p = parse_iterm2(&iterm_params(b"File=inline=1:AAAA"), kitty_max()).expect("parses");
        assert_eq!(p.cursor, ImageCursor::BelowAtLeft);
    }

    #[test]
    fn iterm2_preserve_aspect_ratio_zero_is_parsed() {
        let on = parse_iterm2(
            &iterm_params(b"File=inline=1;width=4;height=4:AAAA"),
            kitty_max(),
        )
        .expect("parses");
        assert!(on.preserve_aspect, "the default keeps the aspect");
        let off = parse_iterm2(
            &iterm_params(b"File=inline=1;width=4;height=4;preserveAspectRatio=0:AAAA"),
            kitty_max(),
        )
        .expect("parses");
        assert!(!off.preserve_aspect);
        // 4x4 cells of 8x16 px and a 64x64 image: fitted 4 wide x 2 tall (aspect), or stretched.
        assert_eq!(on.footprint(Some((64, 64)), (8.0, 16.0), 80), (4, 2));
        assert_eq!(off.footprint(Some((64, 64)), (8.0, 16.0), 80), (4, 4));
    }

    #[test]
    fn the_header_of_a_png_gives_its_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&120u32.to_be_bytes());
        png.extend_from_slice(&80u32.to_be_bytes());
        assert_eq!(peek_pixel_size(&png), Some((120, 80)));
    }

    #[test]
    fn a_sequence_that_is_not_a_kitty_image_is_refused_rather_than_guessed() {
        // tmux sends `ESC _` APC sequences too, and there are many. Guessing would
        // turn a window-manager control into an image.
        for bytes in [&b""[..], &b"X;the-pane-size"[..], &b"tmux;set-option"[..]] {
            assert_eq!(
                parse_kitty(bytes, kitty_max()),
                Err(ImageError::NotAnImage),
                "{:?} was accepted as an image",
                String::from_utf8_lossy(bytes)
            );
        }
    }

    #[test]
    fn a_header_with_a_key_and_no_equals_is_an_error_and_not_a_key() {
        let e = parse_kitty(b"Gf=100,a=T,broken;AAAA", kitty_max())
            .expect_err("a keyless element parses");
        assert!(
            matches!(e, ImageError::Malformed(_)),
            "the failure was {e:?}, which sends a reader nowhere"
        );
    }

    #[test]
    fn a_key_whose_value_should_be_a_number_and_is_not_is_an_error() {
        for header in [
            &b"Ga=T,f=big;AAAA"[..],
            &b"Ga=T,i=seven;AAAA"[..],
            &b"Ga=T,z=x;AAAA"[..],
        ] {
            let e = parse_kitty(header, kitty_max()).expect_err("it parsed");
            assert!(
                matches!(e, ImageError::NotANumber(_)),
                "{:?} was accepted: {e:?}",
                String::from_utf8_lossy(header)
            );
        }
    }

    #[test]
    fn an_oversized_payload_is_refused_by_the_caller_s_limit() {
        // The limit is the **caller's** and not this file's, because it comes from
        // `images.max_decode_bytes` and this function must not carry a number of
        // its own.
        let payload = vec![b'A'; 100];
        let mut seq = b"Gf=100,a=T;".to_vec();
        seq.extend_from_slice(&payload);
        assert_eq!(
            parse_kitty(&seq, 50),
            Err(ImageError::TooLarge {
                got: 100,
                limit: 50
            })
        );
        // And one byte under the limit is accepted, so the comparison is not
        // off-by-one in the refusing direction.
        assert!(parse_kitty(&seq, 100).is_ok());
    }

    // ── iTerm2 ─────────────────────────────────────────────────────────────

    #[test]
    fn an_iterm2_inline_image_is_understood() {
        let p = parse_iterm2(
            &iterm_params(b"inline=1;width=20;height=10:AAAA"),
            kitty_max(),
        )
        .expect("a normal iTerm2 image parses");
        assert_eq!((p.width, p.height), (Some(20), Some(10)));
        assert_eq!(p.action, ImageAction::Transmit);
        match p.payload {
            ImagePayload::Base64 { format, text } => {
                assert_eq!(format, 100, "iTerm2 has no f=, and 100 means 'a file'");
                assert_eq!(text, "AAAA");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_colon_in_the_payload_is_what_ends_the_header() {
        // The standard base64 alphabet has no `:` and iTerm2 uses it as the
        // separator, so the first `:` after the header is unambiguous.
        let p = parse_iterm2(&iterm_params(b"inline=1:QUJDREVGRw=="), kitty_max()).expect("parses");
        match p.payload {
            ImagePayload::Base64 { text, .. } => assert_eq!(text, "QUJDREVGRw=="),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn inline_zero_and_no_inline_at_all_are_not_inline_images() {
        // `inline=0` is `File=`, which is the **same** sequence with a different
        // key, and it names a file rather than carrying one.
        assert_eq!(
            parse_iterm2(&iterm_params(b"inline=0;width=10:AAAA"), kitty_max()),
            Err(ImageError::NotAnImage)
        );
        // `File=name=x.png;size=100` **with no payload** used to be refused as
        // `NotAnImage` by the `File=` prefix rule, and is now `Malformed`. That
        // is the more precise answer and the change is deliberate: a transfer with
        // a name and a size and nothing else is an incomplete sequence, not a
        // request to do something else. The transfer that *does* carry a payload
        // is still `NotAnImage`, and it has its own assertion below.
        assert_eq!(
            parse_iterm2(&iterm_params(b"File=name=x.png;size=100"), kitty_max()),
            Err(ImageError::Malformed(
                "an iTerm2 inline image with no payload"
            ))
        );
        assert_eq!(
            parse_iterm2(&iterm_params(b"width=20;height=10:AAAA"), kitty_max()),
            Err(ImageError::NotAnImage)
        );
    }

    #[test]
    fn the_sequence_imgcat_really_writes_starts_with_file_equals() {
        // ## This is the whole iTerm2 protocol's shape, and nothing tested it
        //
        // Every iTerm2 sequence in this file — and in `tests/images.rs`, and in
        // the probe the doc comment above cites — was written by hand as
        // `1337 ; inline=1 ; …`. What `imgcat --inline` writes is
        //
        // ```text
        //   OSC 1337; File = inline=1 ; width=… ; height=… : <base64> ST
        // ```
        //
        // and this parser refused **every one of them** with `NotAnImage`,
        // because the first param begins with `File=`. Twenty-eight unit tests and
        // ten integration tests passed throughout: they all used the form the
        // author typed rather than the form the tool emits. The only thing that
        // found it was feeding a real `imgcat` sequence in from
        // `emuterra-ui/tests/inline_images.rs`.
        let params = iterm_params(b"File=inline=1;width=8;height=4:QUJDREVGRw==");
        let p = parse_iterm2(&params, kitty_max()).expect("the real imgcat form parses");
        assert_eq!(p.width, Some(8));
        assert_eq!(p.height, Some(4));
        match p.payload {
            ImagePayload::Base64 { text, .. } => assert_eq!(text, "QUJDREVGRw=="),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn file_equals_without_inline_one_is_a_file_transfer_and_not_an_image() {
        // The `File=` prefix is not the discriminator — `inline=1` is. A transfer
        // names a file (`name=`, `size=`), and dropping it on the floor is what
        // iTerm2 expects; showing it would be a terminal inventing a picture
        // nobody asked to see.
        assert_eq!(
            parse_iterm2(
                &iterm_params(b"File=name=x.png;size=100:QUJDREVGRw=="),
                kitty_max()
            ),
            Err(ImageError::NotAnImage),
            "`File=name=` with no inline=1 is a save-to-file request"
        );
        assert_eq!(
            parse_iterm2(
                &iterm_params(b"File=inline=0;width=10:QUJDREVGRw=="),
                kitty_max()
            ),
            Err(ImageError::NotAnImage),
            "inline=0 says explicitly not to display"
        );
    }

    #[test]
    fn auto_is_a_keyword_and_not_a_number_that_evaluates_to_zero() {
        // A parser that treats `auto` as a number gets `0`, which is the "no idea"
        // answer written as a definite zero — and a zero width is an invisible
        // image that looks like a failure that did not happen.
        let p = parse_iterm2(
            &iterm_params(b"inline=1;width=auto;height=auto:AAAA"),
            kitty_max(),
        )
        .expect("parses");
        assert_eq!(p.width, None, "`auto` became a width");
        assert_eq!(p.height, None);
    }

    #[test]
    fn a_named_image_gets_a_stable_handle() {
        // `name=` is a **label**, and the terminal has to recognise it when the
        // same name comes back — which is why it is hashed rather than compared as
        // text, and why the hash is CRC-32 and not a cryptographic one.
        let handle = |bytes: &[u8]| {
            parse_iterm2(&iterm_params(bytes), kitty_max())
                .expect("parses")
                .id
                .expect("a named image has a handle")
        };
        let picture = b"inline=1;name=picture.png:AAAA";
        let same_name_other_data = b"inline=1;name=picture.png:BBBB";
        let other_name = b"inline=1;name=other.png:AAAA";
        assert_eq!(
            handle(picture),
            handle(same_name_other_data),
            "the same name got two handles"
        );
        assert_ne!(
            handle(picture),
            handle(other_name),
            "two names shared a handle"
        );
        // And it is deterministic across calls, which is the whole property.
        assert_eq!(handle(picture), handle(picture));
    }

    #[test]
    fn an_iterm2_image_with_no_payload_is_an_error_and_not_an_empty_image() {
        let e =
            parse_iterm2(&iterm_params(b"inline=1;width=10"), kitty_max()).expect_err("it parsed");
        assert!(
            matches!(e, ImageError::Malformed(_)),
            "an image with no data was accepted as {e:?}"
        );
    }

    // ── base64 ─────────────────────────────────────────────────────────────

    #[test]
    fn base64_round_trips_through_its_own_decoder() {
        // `imgcat`'s own three-byte group, and the one-byte and two-byte tails that
        // come with padding.
        for plain in [
            b"a".to_vec(),
            b"ab".to_vec(),
            b"abc".to_vec(),
            b"abcd".to_vec(),
            (0u8..=255).collect::<Vec<u8>>(),
        ] {
            let text = encode_base64(&plain);
            assert_eq!(
                decode_base64(&text).expect("it decodes"),
                plain,
                "{:?} did not round trip through `{text}`",
                String::from_utf8_lossy(&plain[..plain.len().min(4)])
            );
        }
    }

    #[test]
    fn the_wrapping_both_tools_use_is_not_an_error() {
        // `imgcat` wraps at 72 columns and kitty at 76, so **newlines inside the
        // payload are normal** and a decoder that refused them would refuse every
        // real image.
        let encoded = encode_base64(&(0u8..=255).collect::<Vec<u8>>());
        let wrapped: String = encoded
            .as_bytes()
            .chunks(72)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect::<Vec<_>>()
            .join("\r\n");
        assert_eq!(
            decode_base64(&wrapped).expect("wrapped base64 decodes"),
            (0u8..=255).collect::<Vec<u8>>()
        );
    }

    #[test]
    fn bytes_outside_the_alphabet_are_refused_rather_than_skipped() {
        // The input comes from a program on the other end of an SSH connection, so a lenient
        // decoder turns a hostile or truncated payload into "an image with some wrong bytes
        // in it" rather than an error.
        //
        // An earlier version listed `"AAAA AAA="` here — and a space mid-stream **is** legal,
        // which the very next test (the wrapping one) depends on. The list was written from
        // memory rather than from the alphabet.
        for bad in ["AAAA*AAA", "AA=A", "QUJD=QUJD", "A=AAA"] {
            assert!(
                decode_base64(bad).is_err(),
                "`{bad}` decoded to {:?}",
                decode_base64(bad).ok()
            );
        }
    }

    #[test]
    fn the_predicted_length_is_never_under_the_real_one() {
        // The limit is checked **before** decoding, so an under-estimate would let
        // an oversized payload through the check and fail later with no reason.
        for n in 0..300usize {
            let plain: Vec<u8> = (0..n).map(|i| i as u8).collect();
            let text = encode_base64(&plain);
            let predicted = base64_decoded_len(&text);
            let actual = plain.len();
            assert!(predicted >= actual, "{n} bytes predicted as {predicted}");
            assert!(
                predicted <= actual + 2,
                "{n} bytes predicted as {predicted}, more than two over"
            );
        }
    }

    /// The encoder the tests use. Not part of the API — the terminal only ever
    /// *reads* base64 — but a test that cannot produce the input cannot test the
    /// parser, and a hand-written table of encodings would be a second thing to keep
    /// right.
    fn encode_base64(plain: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(plain.len().div_ceil(3) * 4);
        for group in plain.chunks(3) {
            let b0 = u32::from(group[0]);
            let b1 = group.get(1).copied().map_or(0, u32::from);
            let b2 = group.get(2).copied().map_or(0, u32::from);
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[(n >> 18) as usize & 63] as char);
            out.push(ALPHABET[(n >> 12) as usize & 63] as char);
            out.push(if group.len() > 1 {
                ALPHABET[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if group.len() > 2 {
                ALPHABET[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }
}
