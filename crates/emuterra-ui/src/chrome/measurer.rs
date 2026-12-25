// `TOOL_ICON` (26) and `SEGMENT_MARK_W` (14) were here. Both are gone and both are the
// same defect: a size written in the code and in no schema.
//   * `TOOL_ICON` is `ui.toolbar_icon_px` × `ui.ui_scale`, and the hit map, the painter
//     and the icon store all read that one number now.
//   * `SEGMENT_MARK_W` was the room a status segment's leading mark took. The mark is
//     gone with the rest of the rectangle module, and **the room went with it**: leaving
//     14 px of padding in front of every chip would be a hole in the strip that nothing
//     draws in.

/// Measures text, once, for one frame, in the face the chrome is drawn with.
///
/// ## Why this exists rather than a width function
///
/// Laying a window out left to right needs the advance of each character, and
/// `fontdue::LineMetrics` in 0.9.4 carries `ascent`, `descent`, `line_gap` and
/// `new_line_size` — **no advance**. The advance is per-glyph, on
/// `fontdue::Metrics::advance_width`, which is what this asks the face for.
///
/// ## Why per glyph
///
/// This used to read one uppercase `M` and multiply by the character count,
/// because the face it was handed was monospaced and every glyph therefore had
/// that advance by definition.
///
/// Asking per glyph is **not** the slower option it looks like. The old `new`
/// called `rasterize`, which builds a coverage bitmap for a glyph and is the
/// expensive half of this; `metrics` only scales a record out of the font's own
/// tables. The rasterisation is gone, and a frame measures more characters than
/// it used to while doing less work per character.
///
/// ## Why kerning
///
/// Two glyphs are not drawn the sum of their advances apart. `AV` leans
/// together, so summing advances over-measures the pair and, at one fraction of
/// a pixel per character, over-measures **every** string in the window by a
/// little. A right-aligned column then sits half a pixel from where the
/// arithmetic says it should, and no screenshot names the cause.
///
/// ## Why no cache
///
/// A cache that is worth having would have to outlive the frame, and a value
/// outliving the frame is a **global**: written by whichever thread measured
/// first, read by a painter on another, keyed by a size that means pixels on one
/// screen and something else on another, and untestable without a window. The
/// comment this one replaced said the same about the old single `M` and the
/// reason has not changed. The one place the work would otherwise repeat is
/// [`Measurer::ellipsize`], which walks prefixes — it accumulates as it goes, so
/// a cut label costs one pass and not one pass per prefix.
///
/// A [`Measurer`] is built at the top of [`paint`] and again in [`hit_map`], and
/// every label, every tab and every truncation goes through it. Measurement and
/// drawing therefore share **one** face: [`paint`] draws every label as
/// `FaceId::UI`, and the face it is handed is the one `Faces::ui` resolves —
/// measuring with a different face would mis-size every label in the window by
/// the ratio between the two, which is a bug a screenshot would show and no
/// unit test would.
#[derive(Clone)]
pub struct Measurer<'f> {
    pub(super) font: &'f fontdue::Font,
    /// The height a line of text occupies, used to centre labels vertically.
    pub px: f32,
}
impl<'f> Measurer<'f> {
    /// Whether the face has a glyph of its own for `c` — so a painter can draw a
    /// mark as text when the face carries it and as a shape when it does not.
    pub fn has_glyph(&self, c: char) -> bool {
        self.font.has_glyph(c)
    }

    /// Measures the font at `px`.
    pub fn new(font: &'f fontdue::Font, px: f32) -> Self {
        Self { font, px }
    }

    /// The **same face** at another size — the type scale's title, say.
    ///
    /// A [`Measurer`] is a font and a size, and the type scale asks for one face at three
    /// sizes. Building a second measurer from the font would need the font at the call
    /// site; this keeps the face that was measured and changes only what the stage scales
    /// it by, so two sizes of the same label cannot silently be two different faces.
    pub fn with_px(&self, px: f32) -> Self {
        Self {
            font: self.font,
            px,
        }
    }

    /// The size glyphs are actually scaled at.
    ///
    /// `fontdue` takes pixels per em and clamps nothing, so a `px` of zero —
    /// which a caller can produce from a setting — would measure every advance
    /// as zero and put every label at `x = 0`. One pixel is the smallest size
    /// that is not that.
    pub(super) fn size(&self) -> f32 {
        self.px.max(1.0)
    }

    /// The height of **one line** of this face's text, in pixels.
    ///
    /// ## Why this and not `self.px`
    ///
    /// `px` is the **em**: the square the face is scaled into, and the height of a
    /// capital letter at most. The box a line of text actually occupies is the face's own
    /// `new_line_size`, which for Inter at 12 px is **14.52 px** — `ascent 11.62` above the
    /// baseline and `descent −2.89` below it. Anything that centres `px` in a band is
    /// centring the wrong box, and it is wrong by `(line − px) / 2` on **both** sides: 1.26 px
    /// at 12 px.
    ///
    /// That is not a rounding argument. The Windows capture of this layout showed the
    /// quick-connect hint with its **top under the field's own border**, and the two causes
    /// were `text_y` centring the em instead of the line and a band too short for the line at
    /// all. `tests/layout_shell.rs::the_quick_connect_hints_line_box_is_inside_the_ field` is
    /// what holds it there.
    ///
    /// ## The fallback
    ///
    /// `new_line_size` when the face carries line metrics, and `ascent − descent` when it does
    /// not — the same two numbers `new_line_size` is built from, so the fallback is the face's
    /// own arithmetic rather than a constant of ours.
    pub fn line_height(&self) -> f32 {
        let px = self.size();
        match self.font.horizontal_line_metrics(px) {
            Some(m) if m.new_line_size > 0.0 => m.new_line_size,
            Some(m) => m.ascent - m.descent,
            // A face with no line metrics at all. `1.2` is the ratio Inter and Cascadia both
            // land within a thousandth of, and the number here only has to keep a line from
            // being zero tall; a face that reports nothing cannot be laid out exactly.
            None => px * 1.2,
        }
    }

    /// Where the baseline sits below the **top** of a line box, in pixels.
    ///
    /// ## Why the painter needs it and not just the line height
    ///
    /// `pipeline::build_chrome` puts every chrome glyph at `label.y + ascent`, so a `Label`'s
    /// `y` is the **top of the line box**, not the baseline and not the ink. Centring a label
    /// therefore means centring `line_height()`, and a test that wants to know whether the ink
    /// is inside a rectangle has to ask for the ascent too.
    pub fn ascent(&self) -> f32 {
        self.font
            .horizontal_line_metrics(self.size())
            .map_or(self.size() * 0.8, |m| m.ascent)
    }

    /// The advance of one character.
    ///
    /// A character the face **lacks** is measured as `'?'`, never as zero. A
    /// zero-width unknown character lets its neighbours close over the gap, and
    /// two labels then overlap in the one place a person is looking — a host
    /// name with a box in it.
    pub(super) fn advance(&self, c: char) -> f32 {
        let px = self.size();
        let w = if self.font.has_glyph(c) {
            self.font.metrics(c, px).advance_width
        } else {
            self.font.metrics('?', px).advance_width
        };
        // A face that reports no advance at all — a broken `hmtx`, a face whose
        // em is zero — would measure every string as empty, so every label in
        // the window would be drawn at its own x and the window would read as
        // overlapping text. The width of an em is the last resort.
        if w > 0.0 {
            w
        } else {
            px * 0.6
        }
    }

    /// The kerning between two neighbours, `0.0` where the face has no pair.
    pub(super) fn kern(&self, left: char, right: char) -> f32 {
        self.font
            .horizontal_kern(left, right, self.size())
            .unwrap_or(0.0)
    }

    /// The width of `text`: the per-glyph advances plus the kerning between
    /// each pair of neighbours.
    ///
    /// `width("")` is `0.0`, which is what makes an empty label free rather
    /// than a degenerate one.
    pub fn width(&self, text: &str) -> f32 {
        let mut total = 0.0f32;
        let mut prev: Option<char> = None;
        for c in text.chars() {
            if let Some(p) = prev {
                total += self.kern(p, c);
            }
            total += self.advance(c);
            prev = Some(c);
        }
        total
    }

    /// Truncates `text` to `max` pixels, with a `…` when it did not fit.
    ///
    /// The text is returned **unchanged** when it fits: a truncator that also
    /// trims "to be safe" eats the last character of every host name in the
    /// sidebar, and the only way to see it is to compare two screenshots.
    ///
    /// The `…` (U+2026) replaced a `~`. The tilde meant "this was cut" back when
    /// the measure could not tell a narrow character from a wide one and had to
    /// cut at a character count; a proportional measure can tell, so the cut
    /// carries a real ellipsis — which is also what every other terminal draws,
    /// and a person moving between two of them reads the same mark the same way.
    ///
    /// When not even `…` fits, the answer is the **empty string**: one glyph of
    /// ellipsis hanging off the edge it was cut for is worse than nothing, and
    /// nothing is honest about having no room.
    pub fn ellipsize(&self, text: &str, max: f32) -> String {
        self.ellipsize_window(text, max).1
    }

    /// [`Measurer::ellipsize`], and **how many characters** of `text` are in
    /// the answer.
    ///
    /// ## Why the count and the drawing are **one** answer
    ///
    /// Because a field that shows a cut value needs both: the **drawing** is
    /// what the painter puts on the screen and the **count** is what says which
    /// character of the value each drawn glyph is. A painter that cut the text
    /// at one place and a click handler that counted it at another would put
    /// the caret one character away from the character under the pointer — the
    /// defect the field's window exists to close.
    ///
    /// The count is in **`char`s** and not in graphemes, because the value's
    /// caret is in `char`s: the count is the number of the value's characters
    /// that are on screen.
    pub fn ellipsize_window(&self, text: &str, max: f32) -> (usize, String) {
        if self.width(text) <= max {
            return (text.chars().count(), text.to_string());
        }
        let ellipsis = self.width("…");
        if ellipsis > max {
            return (0, String::new());
        }
        // The budget the kept prefix has to fit in. The kerning **into** the
        // ellipsis is counted too: the string that comes back is
        // `prefix + '…'` and it is that string's width that has to fit, not a
        // prefix measured without the glyph that follows it.
        let budget = max - ellipsis;
        let mut out = String::new();
        let mut width = 0.0f32;
        let mut prev: Option<char> = None;
        for c in text.chars() {
            let next = width + prev.map_or(0.0, |p| self.kern(p, c)) + self.advance(c);
            if next + self.kern(c, '…') > budget {
                break;
            }
            width = next;
            out.push(c);
            prev = Some(c);
        }
        out.push('…');
        // The ellipsis is **not** one of the value's characters.
        (out.chars().count() - 1, out)
    }

    /// Truncates a path to `max` pixels while keeping its beginning and end.
    pub fn ellipsize_middle(&self, text: &str, max: f32) -> String {
        if self.width(text) <= max {
            return text.to_string();
        }
        if self.width("…") > max {
            return String::new();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut left = String::new();
        let mut right = String::new();
        let (mut start, mut end) = (0usize, chars.len());
        let mut prefer_left = true;
        loop {
            let mut added = false;
            if prefer_left && start < end {
                let mut candidate = left.clone();
                candidate.push(chars[start]);
                candidate.push('…');
                candidate.push_str(&right);
                if self.width(&candidate) <= max {
                    left.push(chars[start]);
                    start += 1;
                    added = true;
                }
            }
            if !added && end > start {
                let mut candidate = left.clone();
                candidate.push('…');
                candidate.push(chars[end - 1]);
                candidate.push_str(&right);
                if self.width(&candidate) <= max {
                    right.insert(0, chars[end - 1]);
                    end -= 1;
                    added = true;
                }
            }
            if !added && !prefer_left && start < end {
                let mut candidate = left.clone();
                candidate.push(chars[start]);
                candidate.push('…');
                candidate.push_str(&right);
                if self.width(&candidate) <= max {
                    left.push(chars[start]);
                    start += 1;
                    added = true;
                }
            }
            if !added || start == end {
                break;
            }
            prefer_left = !prefer_left;
        }
        format!("{left}…{right}")
    }
}
