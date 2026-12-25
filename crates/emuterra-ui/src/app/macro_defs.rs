use super::*;

/// The sentence a panicking connector arrives as.
///
/// ## Why the payload is quoted and the fallback is not
///
/// A panic payload is `&'static str` or `String` when it came from `panic!` with a
/// format string, and a `Box<dyn Any>` otherwise — so the words are there most of
/// the time and are the difference between "index out of bounds" and "the
/// connector failed". A payload of some other type has no words to quote, and the
/// sentence says the same thing without inventing them.
///
/// A **free function** rather than a `match` inside the closure, because the
/// closure cannot report it any other way and a `catch_unwind` arm that also has to
/// build the message is the place a message goes wrong.
///
/// ## Why the payload is taken **by value**
///
/// Because the downcast is done with [`Box::downcast`], and that is the one
/// spelling that cannot be got wrong: `downcast_ref` on a `&(dyn Any + Send)`
/// does **not** find the payload's type — the trait object's lifetime bound is
/// the reference's and not `'static`, and the answer is `None` for a payload
/// that is a `String`.
///
/// That was measured, not guessed, and it is why the spelling is here rather
/// than left to the next reader: the same words written as
/// `downcast_ref` on a `&Box<dyn Any + Send>` happen to work, and the same
/// words written on a `&(dyn Any + Send)` do not — and the difference is a
/// sentence with no words in it, which is the one answer a person cannot use.
pub(super) fn panic_reason(name: &str, payload: Box<dyn std::any::Any + Send>) -> String {
    match panic_words(payload) {
        Some(words) => tr!("status.connect-panic", "name" => name, "words" => &words),
        None => tr!("status.connect-panic-bare", "name" => name),
    }
}

/// The words a panic carried, when it carried any.
///
/// The one place the answer is worked out, because two callers needed it and
/// two copies of it were two copies that could disagree.
pub(super) fn panic_words(payload: Box<dyn std::any::Any + Send>) -> Option<String> {
    match payload.downcast::<String>() {
        Ok(words) => Some(*words),
        Err(payload) => match payload.downcast::<&'static str>() {
            Ok(words) => Some((*words).to_string()),
            Err(_) => None,
        },
    }
}

/// The reason a **running** session's reader panicked, as the status strip says
/// it.
///
/// The same shape as [`panic_reason`] — the words when the payload had any, and
/// a sentence without them when it did not — because the two answers are the
/// same kind of thing: a defect of this program, named. The difference is the
/// subject: this one is about a session that was **already open**, and the
/// words are about the code that was reading it.
pub(super) fn session_panic_reason(payload: Box<dyn std::any::Any + Send>) -> String {
    match panic_words(payload) {
        Some(words) => tr!("status.session-panic", "words" => &words),
        None => tr!("status.session-panic-bare").to_string(),
    }
}

/// Whether the RSS sampler should write a line at `now`.
///
/// A **free function** and not a private method, for two reasons that both showed up while
/// this was being written:
///
/// * A test that reaches into `app.last_rss_log` to move the clock
///   would mean making a private field `pub` for a test — and a field a test can write is a field
///   a bug can write. Here the rule is a **value**, so it can be asked about directly.
/// * A caller reading one function sees all three.
///
/// `last` is `None` before the first sample, and that means "never written", **not** "due":
/// a window that writes its memory figure before it has drawn anything reports the size of
/// a process that has not started, and that is the number a reader would quote.
pub fn rss_due(
    now: std::time::Instant,
    last: Option<std::time::Instant>,
    every: std::time::Duration,
) -> bool {
    // Zero is **off**, not "every frame": an unbounded log is worse than no log, and the
    // only way to say "log every frame" is to say it in a loop.
    if every.is_zero() {
        return false;
    }
    match last {
        None => false,
        Some(at) => now.saturating_duration_since(at) >= every,
    }
}

/// What a zoom says on the bottom bar: `14.3 pt (Ctrl+0 resets)`.
///
/// ## Why the reset key is an argument
///
/// Because it is `terminal.zoom_reset_key`, and a literal `Ctrl+0` here would be a second place the
/// answer lives — and would be **wrong** for every person who moved the binding. [`Binding::spec`]
/// is what writes it back out.
///
/// ## Why it says the size and not a percentage
///
/// Because the size is what `terminal.font_size`, `terminal.min_font_size` and
/// `terminal.max_font_size` are all written in: a person comparing this with their settings file is
/// comparing two numbers in the same unit.
pub fn zoom_note(pt: f32, reset_spec: &str) -> String {
    let pt = format!("{pt:.1}");
    tr!("status.zoom-note", "pt" => &pt, "reset" => reset_spec)
}

/// The **range** `ui.ui_scale` may hold, read from the schema.
///
/// ## Why the range is asked for and not written here
///
/// The runtime zoom multiplies `ui.ui_scale`, so the product is kept inside the range a
/// person could have written into their own settings file — widen the schema's range and the
/// zoom widens with it, with no second edit. A key with no bound in the schema is treated as
/// unbounded on that side, which is the honest reading of "the schema says nothing".
pub fn ui_scale_range() -> (f32, f32) {
    let spec = emuterra_session::defaults::spec_for("ui.ui_scale");
    (
        spec.and_then(|s| s.min).unwrap_or(0.0) as f32,
        spec.and_then(|s| s.max).unwrap_or(f32::MAX as f64) as f32,
    )
}

/// The **interface's** runtime zoom factor one step from `current`, on top of `ui.ui_scale`.
///
/// `current` is a **factor** and not a scale: `1.0` is the person's own `ui.ui_scale`, and the
/// number the chrome is built at is `ui.ui_scale × current`. Reset is `1.0` — the setting,
/// which is the only "the size it started at" there is.
///
/// The product is clamped to the schema's own range for `ui.ui_scale`, so a runtime zoom can
/// never reach a scale a settings file could not hold. The factors 0, negative, NaN and
/// infinite are held at `1.0` rather than let into the chrome's arithmetic: a `Pixmap` of a
/// non-finite size is not a window, and the caller that handed one over has a bug.
pub fn chrome_zoomed(current: f32, zoom: crate::mouse::Zoom, step: f32, ui_scale: f32) -> f32 {
    let base = if ui_scale.is_finite() && ui_scale > 0.0 {
        ui_scale
    } else {
        1.0
    };
    let current = if current.is_finite() && current > 0.0 {
        current
    } else {
        1.0
    };
    let step = if step.is_finite() && step > 0.0 {
        step
    } else {
        1.0
    };
    let next = match zoom {
        crate::mouse::Zoom::Reset => 1.0,
        crate::mouse::Zoom::In => current * step,
        crate::mouse::Zoom::Out => current / step,
    };
    let (min, max) = ui_scale_range();
    let low = (min / base).max(0.0);
    let high = (max / base).max(low);
    // `low > high` can only be a schema whose minimum is above its maximum, and a factor of
    // one is then the only answer that is not a guess.
    if low > high || !low.is_finite() || !high.is_finite() {
        return 1.0;
    }
    next.clamp(low, high)
}

/// Whether an interface zoom from `current` would change anything.
///
/// The same question [`crate::mouse::MouseConfig::zoom_would_change`] asks of the font, so the
/// two paths refuse at a bound for the same reason: a wheel held down at the limit must not
/// redraw an identical frame sixty times a second.
pub fn chrome_zoom_would_change(
    current: f32,
    zoom: crate::mouse::Zoom,
    step: f32,
    ui_scale: f32,
) -> bool {
    (chrome_zoomed(current, zoom, step, ui_scale) - current).abs() > f32::EPSILON
}

/// What an **interface** zoom says on the bottom bar: `interface 1.2× (ctrl+0 resets)`.
///
/// The scale it reports is the one the chrome is built at — `ui.ui_scale ×` the runtime
/// factor — which is the number a person can compare with their settings file. The reset key
/// is an argument for the reason [`zoom_note`]'s is: a literal here would be wrong for
/// everybody who moved `terminal.zoom_reset_key`.
pub fn ui_zoom_note(scale: f32, reset_spec: &str) -> String {
    let scale = format!("{scale:.2}");
    tr!("status.ui-zoom-note", "scale" => &scale, "reset" => reset_spec)
}

/// Whether `title` is a default local-tab title: the product's old name, or the
/// catalogue's "Local" of **any** shipped language — a title written in one
/// language follows a change to another.
pub(super) fn is_default_local_title(title: &str) -> bool {
    title == "emuterra"
        || emuterra_session::i18n::LANGUAGES.iter().any(|lang| {
            emuterra_session::i18n::builtin(lang)
                .and_then(|c| c.get("pane.local").map(str::to_string))
                .is_some_and(|local| local == title)
        })
}
