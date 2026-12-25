//! The broadcast's **synchronised scrolling** — the rule, with no window in it.
//!
//! > Synchronised scrolling follows the source's distance from the bottom. The
//! > focused pane is the source; each follower is set to the same number of lines
//! > **back from the bottom**, clamped to its own history. A follower scrolled by
//! > hand detaches (the strip says so) and re-joins on the next broadcast toggle.
//!
//! ## Why the rule is a module of its own
//!
//! Because the three facts it holds — **who follows**, **who left**, and **how far
//! back the source is** — are three facts a test can hold without a window, a GPU
//! or a session. The window's part is only to *ask* the question ("the source
//! moved `n` lines back") and to *carry out* the answer ("put this pane `n` lines
//! back"), and both of those are places where a mistake is invisible: a pane that
//! silently did not follow looks exactly like a pane with nothing to show.
//!
//! ## The distance, and not the row
//!
//! The source's position is carried as **the number of lines back from the live
//! bottom** — the grid's own `viewport_top` — and not as "the row the top of the
//! view shows".
//!
//! The reason is the two histories are **not the same length**. A follower that
//! has ten lines of history and a source that has ten thousand cannot show the
//! same *row*: the follower's oldest line is a different line of the world. What
//! they can show is the same **distance from the bottom** — "ten lines back from
//! the live edge" is a statement both panes can honour, and it is what a person
//! who is comparing two hosts means by "show me the same place".
//!
//! And that distance is **clamped**: a follower with three lines of history asked
//! to go ten lines back goes three lines back, which is its oldest line. A
//! follower that was asked for more than it has must not be scrolled *past* its
//! own history — the grid would clamp it anyway, but the *answer* the model
//! gives has to be the answer the grid would give, or the window and the model
//! would disagree about where a pane is.

/// One pane that follows the source, and how much history it has.
///
/// The history is **the follower's own**: it is what the clamp is measured
/// against, and it changes as the pane's program prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Follower {
    /// The pane's index, as the window numbers its panes.
    pub pane: usize,
    /// How many lines of history the pane holds.
    pub history: usize,
}

impl Follower {
    /// A follower with `history` lines behind it.
    pub fn new(pane: usize, history: usize) -> Follower {
        Follower { pane, history }
    }
}

/// The synchronised scrolling of a broadcast.
///
/// The state is two lists: the **followers** (the panes that follow, and how much
/// history each has) and the **detached** ones (the panes that were scrolled by
/// hand and do not follow any more).
///
/// A detached pane **stays a follower** — it is still in the list, and it still
/// has its history — because "detached" is a *mode* and not a removal: the pane
/// is still there, it is simply not dragged along by the source's scroll. It
/// re-joins on the next broadcast toggle, which is [`ScrollSync::rejoin_all`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScrollSync {
    /// The panes that follow the source.
    followers: Vec<Follower>,
    /// The panes that were scrolled by hand, and do not follow.
    detached: Vec<usize>,
}

impl ScrollSync {
    /// A synchronised scrolling with no followers and nobody detached.
    pub fn new() -> ScrollSync {
        ScrollSync::default()
    }

    /// The panes that follow, and how much history each one has.
    pub fn followers(&self) -> &[Follower] {
        &self.followers
    }

    /// The panes that were scrolled by hand, and do not follow.
    pub fn detached(&self) -> &[usize] {
        &self.detached
    }

    /// Sets the panes that follow.
    ///
    /// The **detached** list is kept: a pane that left the window and a pane that
    /// was detached are two different facts, and dropping the second one because
    /// the first happened would re-join a pane the person had taken out of the
    /// synchronisation.
    pub fn set_followers(&mut self, followers: Vec<Follower>) {
        self.followers = followers;
    }

    /// The follower's history, as it is now.
    ///
    /// A pane that is not a follower is **not** a follower because of this: the
    /// call does nothing, and says so by returning `false`.
    pub fn set_history(&mut self, pane: usize, history: usize) -> bool {
        match self.followers.iter_mut().find(|f| f.pane == pane) {
            Some(follower) => {
                follower.history = history;
                true
            }
            None => false,
        }
    }

    /// The pane at `index` is **gone**: the panes above it shift down by one.
    ///
    /// The model's panes are named by **index**, and a closed pane takes its index
    /// with it — so the panes above it move down, and a detached pane above it
    /// moves down with everything else. A detached pane that was *not* shifted
    /// would detach a different pane after the close, which is the kind of defect
    /// no test of the scrolling itself would ever see.
    pub fn remove_pane(&mut self, index: usize) {
        self.followers.retain(|f| f.pane != index);
        self.detached.retain(|p| *p != index);
        for follower in &mut self.followers {
            if follower.pane > index {
                follower.pane -= 1;
            }
        }
        for pane in &mut self.detached {
            if *pane > index {
                *pane -= 1;
            }
        }
    }

    /// Whether the pane is a follower and is not detached.
    pub fn is_following(&self, pane: usize) -> bool {
        self.followers.iter().any(|f| f.pane == pane) && !self.is_detached(pane)
    }

    /// Whether the pane was scrolled by hand and does not follow.
    pub fn is_detached(&self, pane: usize) -> bool {
        self.detached.contains(&pane)
    }

    /// The source scrolled: it is `lines_back` lines **back from the bottom**.
    ///
    /// The answer is one `(pane, lines_back)` per follower that still follows, and
    /// the distance is **clamped to that follower's own history** — a follower
    /// with three lines of history asked to go ten lines back goes three lines
    /// back, which is as far back as it has.
    ///
    /// The source itself is never in the answer: it is the one that moved.
    pub fn on_source_scroll(&self, lines_back: usize) -> Vec<(usize, usize)> {
        self.followers
            .iter()
            .filter(|f| !self.is_detached(f.pane))
            .map(|f| (f.pane, lines_back.min(f.history)))
            .collect()
    }

    /// A pane was **scrolled by hand**: it detaches from the synchronisation.
    ///
    /// Whether anything changed — a pane that is not a follower, or one that is
    /// already detached, changes nothing, and the caller is told so rather than
    /// saying "this pane detached" a second time.
    pub fn on_manual_scroll(&mut self, pane: usize) -> bool {
        if !self.followers.iter().any(|f| f.pane == pane) {
            return false;
        }
        if self.is_detached(pane) {
            return false;
        }
        self.detached.push(pane);
        true
    }

    /// Every pane follows again.
    ///
    /// This is what the broadcast toggle does: the person who turned the
    /// broadcast on again wants the panes back in step, and a pane that had
    /// detached is exactly the pane they are asking for.
    pub fn rejoin_all(&mut self) {
        self.detached.clear();
    }
}

/// The sentence the status strip says when a pane leaves the synchronisation.
///
/// The wording lives in the **catalogue** (`assets/i18n/en.ftl` and
/// `assets/i18n/sr-Latn.ftl`), so a translator can say it in their own words;
/// this is the one door between the rule and the person who reads it.
pub fn detached_note(pane_title: &str) -> String {
    emuterra_session::tr!("broadcast.scroll-detached", "pane" => pane_title)
}
