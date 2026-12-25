//! The **path field**: what it shows, and where a click puts the caret.
//!
//! ## Why a path field has its own module
//!
//! Because a path field is a **narrow** field: its value is longer than the
//! box it is drawn in, so "where is the text" has an answer that is not "the
//! whole value". The Files page's two path bars and the SFTP browser's path
//! row are the three such fields in the window, and this module is the **one**
//! answer they share — the painter and the click handler read the same window,
//! so a caret cannot be drawn in one place and edited in another.
//!
//! ## The window
//!
//! The window is the part of the value that is on screen:
//!
//! * it is the **tail** of the value — the end of a path is the part that says
//!   where you are — cut to the room the field has;
//! * it carries an ellipsis **in front** when it does not start at the
//!   beginning of the value, so a reader can see that the path is cut;
//! * the **caret** is inside it, and a caret that is before the tail pulls the
//!   window back to it.
//!
//! ## What a click means in an ellipsized value
//!
//! **The click is resolved in the window, and the caret is the value's own
//! character index.** The x is measured from the window's text, and the caret
//! lands on the nearest character boundary of the **value** — so the character
//! under the pointer is the character the caret edits, and the caret the
//! painter draws stands at that same character.
//!
//! A click **left** of the window's text puts the caret at the window's
//! **first** character — not at the end of the value, and not where it was —
//! and a click **right** of it puts the caret at the window's **last**
//! character.
//!
//! ## Why the window is **not** a middle cut
//!
//! A path that is cut in the middle (`/var…/nginx`) cannot be edited: the
//! characters in the elided middle are not on the screen, so a caret put
//! between the two halves would edit a character nobody can see. A path field
//! is therefore drawn as a **window** — a run of the value — and the cut is
//! marked with an ellipsis in front of it. The Files page's two path bars and
//! the SFTP browser's path row all do this, which is why they agree with each
//! other and with the pointer.

use crate::chrome::{Band, ChromeConfig, Measurer};
use crate::field::boundary_at_x;

/// The **ellipsis** that says a path is cut.
const ELLIPSIS: &str = "…";

/// What a path field shows: the window of its value that is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// The **character** index of the value's first shown character.
    pub start: usize,
    /// The value's characters that are shown.
    ///
    /// The value's own characters and **not** the drawn string: the drawn
    /// string carries the ellipses, and an ellipsis is not a character of the
    /// value.
    pub text: String,
    /// The text the painter draws: the ellipsis, when the window does not
    /// start at the beginning of the value, and the window's characters cut
    /// to the room.
    pub drawn: String,
    /// Whether the drawn text begins with the ellipsis.
    pub cut: bool,
}

impl Window {
    /// The window of `value` a field of `room` pixels shows with the caret at
    /// `caret`.
    ///
    /// `margin` is the air the value keeps at the field's right edge: the
    /// window has to fit with that much to spare, or the text would touch the
    /// edge it was cut for.
    ///
    /// ## The window is the **tail**, and the caret is inside it
    ///
    /// The window is the **end** of the value — the part that fits — and the
    /// caret is inside it. A caret that is *before* the tail pulls the window
    /// back to it, so the caret is never off the screen.
    ///
    /// ## Why the window does **not** follow the caret
    ///
    /// Because a window that moved every time the caret did would move the
    /// text **under the pointer**: a person clicks a character, the field
    /// scrolls, and the character under the pointer is a different one. The
    /// window here is stable while the caret is inside it, so the character
    /// under the pointer is the character the caret edits.
    pub fn of(value: &str, caret: usize, room: f32, margin: f32, m: &Measurer<'_>) -> Self {
        let chars: Vec<char> = value.chars().collect();
        // **The whole value first.** If it fits the room, it is shown whole and
        // neither the ellipsis nor the caret's air is reserved — reserving them
        // anyway costs a character of text a person could have read.
        if m.width(value) <= room {
            return Window {
                start: 0,
                text: value.to_string(),
                drawn: value.to_string(),
                cut: false,
            };
        }
        // The room the **value's characters** have. The ellipsis is reserved
        // either way from here: a field six pixels narrower than it could be is a
        // better field than one whose ellipsis hangs off its own edge.
        let text_room = (room - m.width(ELLIPSIS)).max(0.0);
        // The **tail** that fits: the window is the end of the value, which is
        // the part of a path that says where you are.
        let mut tail = chars.len();
        let mut used = 0.0f32;
        while tail > 0 {
            let cw = m.width(&chars[tail - 1].to_string());
            if used + cw > text_room - margin {
                break;
            }
            used += cw;
            tail -= 1;
        }
        // A caret **before** the tail pulls the window back to it: the caret is
        // always on the screen, and the text after it is what is shown.
        let start = tail.min(caret.min(chars.len()));
        let whole: String = chars[start..].iter().collect();
        let (shown, body) = m.ellipsize_window(&whole, text_room);
        let text: String = whole.chars().take(shown).collect();
        let cut = start > 0;
        let drawn = if cut {
            format!("{ELLIPSIS}{body}")
        } else {
            body
        };
        Window {
            start,
            text,
            drawn,
            cut,
        }
    }

    /// Where the window's **value characters** start on the screen.
    ///
    /// The drawn text begins with the ellipsis when the window is cut, so the
    /// value's own characters start one ellipsis further right. The caret and
    /// the click are both measured from here.
    pub fn text_x(&self, origin: f32, width_of: &dyn Fn(&str) -> f32) -> f32 {
        if self.cut {
            origin + width_of(ELLIPSIS)
        } else {
            origin
        }
    }

    /// The **character** index of the boundary nearest `x`, in the value's own
    /// character space.
    ///
    /// `origin` is where the **drawn** text starts; the value's characters
    /// start one ellipsis further right when the window is cut.
    pub fn caret_at_x(&self, x: f32, origin: f32, width_of: &dyn Fn(&str) -> f32) -> usize {
        let origin = self.text_x(origin, width_of);
        self.start + boundary_at_x(&self.text, x, origin, width_of)
    }

    /// Where the caret goes when the person **clicks** at `x` in a field that
    /// draws this window.
    ///
    /// This is [`crate::field::Field::caret_after_click`]'s rule — a click left of
    /// the text is a click on the field's **name**, and the caret goes to the
    /// **end** of the value, the way a browser follows a label click; a click on
    /// the text is the boundary under the pointer — with the boundary taken in the
    /// window that is on the screen and shifted to the value's own numbering. The
    /// two functions stand side by side because a field and a window are different
    /// things, and they agree because both end in the same
    /// [`crate::field::boundary_at_x`]; `click_to_caret.rs` pins that a window
    /// holding the whole value answers exactly what the field answers.
    pub fn caret_after_click(
        &self,
        x: f32,
        origin: f32,
        end: usize,
        width_of: &dyn Fn(&str) -> f32,
    ) -> usize {
        if x < origin {
            end
        } else {
            self.caret_at_x(x, origin, width_of)
        }
    }
}

/// A value shown with its **middle** elided: the head and the tail.
///
/// ## Why a path is cut in the **middle** and not in front
///
/// Because a path that is cut in front loses the part that says **where** it
/// starts (`/srv` and `/home` are different places), and the **remote
/// location** — `demo:/srv/log` — must keep both its **host** and the folder
/// it is in. The middle is the only part of a path that says neither: the cut
/// leaves the head and the tail, and the alias in front of them is never
/// touched.
///
/// The value's own characters are kept — the head's and the tail's — and the
/// ellipsis between them is **not** a character of the value, exactly as in
/// [`Window`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Middle {
    /// The text the painter draws.
    pub drawn: String,
    /// The value's characters that are the **head**.
    pub head: String,
    /// The value's characters that are the **tail**.
    pub tail: String,
    /// The value's length in characters.
    pub len: usize,
}

impl Middle {
    /// The middle of `value` a field of `room` pixels shows.
    pub fn of(value: &str, room: f32, m: &Measurer<'_>) -> Middle {
        if m.width(value) <= room {
            return Middle {
                drawn: value.to_string(),
                head: value.to_string(),
                tail: String::new(),
                len: value.chars().count(),
            };
        }
        let ellipsis = m.width(ELLIPSIS);
        if ellipsis > room {
            return Middle {
                drawn: String::new(),
                head: String::new(),
                tail: String::new(),
                len: value.chars().count(),
            };
        }
        let budget = room - ellipsis;
        let chars: Vec<char> = value.chars().collect();
        // The **head** takes half of the room and the **tail** the rest: both
        // ends of a path say where it is.
        let mut head = String::new();
        let mut head_w = 0.0f32;
        for c in &chars {
            let w = m.width(&c.to_string());
            if head_w + w > budget * 0.5 {
                break;
            }
            head_w += w;
            head.push(*c);
        }
        let mut tail = String::new();
        let mut tail_w = 0.0f32;
        for c in chars.iter().rev() {
            let w = m.width(&c.to_string());
            if tail_w + w > budget - head_w {
                break;
            }
            tail_w += w;
            tail.insert(0, *c);
        }
        Middle {
            drawn: format!("{head}{ELLIPSIS}{tail}"),
            head,
            tail,
            len: chars.len(),
        }
    }

    /// The **character** index of the boundary nearest `x`, in the value's own
    /// character space.
    ///
    /// The head's characters are the value's first characters, and the tail's
    /// are its last: the caret that lands in the tail is the value's own
    /// index, not the tail's.
    pub fn caret_at_x(&self, x: f32, origin: f32, width_of: &dyn Fn(&str) -> f32) -> usize {
        let head_w = width_of(&self.head);
        if x < origin + head_w {
            return boundary_at_x(&self.head, x, origin, width_of);
        }
        let tail_x = origin + head_w + width_of(ELLIPSIS);
        if x < tail_x {
            // The **ellipsis** itself: the boundary is the head's end.
            return self.head.chars().count();
        }
        let value_len = self.len;
        let in_tail = boundary_at_x(&self.tail, x, tail_x, width_of);
        value_len - self.tail.chars().count() + in_tail
    }
}

/// What a path field **shows** — and where the caret lands.
///
/// The two states are the two windows: a value that is only **shown** has its
/// **middle** elided (the head and the tail of a path say where it is), and a
/// value that is being **edited** is a **tail** window that always holds the
/// caret. The painter and the click handler read the same one, so a caret
/// cannot be drawn at one place and edited at another.
#[derive(Debug, Clone, PartialEq)]
pub enum Display {
    /// The value is only **shown**.
    Shown(Middle),
    /// The value is being **edited**.
    Edited(Window),
}

impl Display {
    /// The display of `value` in a field of `room` pixels.
    pub fn of(
        value: &str,
        caret: usize,
        room: f32,
        margin: f32,
        m: &Measurer<'_>,
        editing: bool,
    ) -> Display {
        if editing {
            Display::Edited(Window::of(value, caret, room, margin, m))
        } else {
            Display::Shown(Middle::of(value, room, m))
        }
    }

    /// The text the painter draws.
    pub fn drawn(&self) -> &str {
        match self {
            Display::Shown(middle) => &middle.drawn,
            Display::Edited(window) => &window.drawn,
        }
    }

    /// Where the value's own characters start on the screen.
    pub fn text_x(&self, origin: f32, width_of: &dyn Fn(&str) -> f32) -> f32 {
        match self {
            Display::Shown(_) => origin,
            Display::Edited(window) => window.text_x(origin, width_of),
        }
    }

    /// The **character** index of the boundary nearest `x`, in the value's own
    /// character space.
    pub fn caret_at_x(&self, x: f32, origin: f32, width_of: &dyn Fn(&str) -> f32) -> usize {
        match self {
            Display::Shown(middle) => middle.caret_at_x(x, origin, width_of),
            Display::Edited(window) => window.caret_at_x(x, origin, width_of),
        }
    }
}

/// The band the **Files page**'s path bar draws its value in.
///
/// The bar is a well with a margin inside it, and the value is drawn in that
/// margin — the same band the painter draws it in and the click handler
/// measures it against, because a band computed twice is two bands.
pub fn files_text_band(field: Band, cfg: &ChromeConfig) -> Band {
    // Between the folder icon and the drop-down arrow, like the sidebar's box.
    crate::chrome::path_box_text(field, cfg)
}

/// The band the **SFTP browser**'s path row draws its value in.
///
/// The row is a bordered field with half a unit of air inside the border, and
/// the value is drawn in that air.
pub fn sftp_text_band(field: Band, border: f32, cfg: &ChromeConfig) -> Band {
    let inner = crate::chrome::field_inner(field, border);
    Band::at(
        inner.x + cfg.units(0.5),
        inner.y,
        (inner.w - cfg.units(1.0)).max(0.0),
        inner.h,
    )
}

/// The room the **SFTP browser**'s path value has.
///
/// Less than the field's own room when the pane is reached over **SCP**: the
/// `SCP` badge sits at the field's right end and the value keeps its distance
/// from it.
pub fn sftp_path_room(inner: Band, scp: bool, m: &Measurer<'_>, cfg: &ChromeConfig) -> f32 {
    sftp_path_room_badged(inner, scp, false, m, cfg)
}

/// [`sftp_path_room`] with the `sudo` badge counted: SCP and sudo exclude each
/// other, and the widest of the two is the room the badge takes.
pub fn sftp_path_room_badged(
    inner: Band,
    scp: bool,
    sudo: bool,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
) -> f32 {
    if !scp && !sudo {
        return inner.w;
    }
    let badge = if sudo {
        emuterra_session::tr!("sftp-pane.sudo-badge")
    } else {
        emuterra_session::tr!("sftp-pane.scp-badge")
    };
    let badge_w = m.width(&badge);
    let x = inner.x + (inner.w - badge_w).max(0.0);
    (x - inner.x - cfg.units(0.5)).max(0.0)
}
