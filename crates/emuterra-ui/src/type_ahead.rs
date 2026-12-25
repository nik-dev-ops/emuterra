//! **Type to jump** in the file lists (Files redesign, part 7).
//!
//! Typing letters in a list moves the cursor to the first entry that starts
//! with what was typed. The letters make one prefix while they come quickly;
//! a pause starts a new one.

use std::time::{Duration, Instant};

/// How long a pause ends the prefix.
pub const RESET_AFTER: Duration = Duration::from_millis(1000);

/// The prefix typed so far.
#[derive(Debug, Clone, Default)]
pub struct TypeAhead {
    text: String,
    last: Option<Instant>,
}

impl TypeAhead {
    /// Adds `c` typed at `now` and returns the prefix to jump to.
    pub fn push(&mut self, c: char, now: Instant) -> &str {
        if self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) > RESET_AFTER)
        {
            self.text.clear();
        }
        self.text.push(c);
        self.last = Some(now);
        &self.text
    }

    /// Whether a prefix is being built at `now` (a space is then a letter of
    /// it and not the selection key).
    pub fn is_active(&self, now: Instant) -> bool {
        !self.text.is_empty()
            && self
                .last
                .is_some_and(|at| now.saturating_duration_since(at) <= RESET_AFTER)
    }

    /// Forgets the prefix.
    pub fn clear(&mut self) {
        self.text.clear();
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_letters_make_one_prefix_and_a_pause_starts_over() {
        let mut t = TypeAhead::default();
        let t0 = Instant::now();
        assert_eq!(t.push('b', t0), "b");
        assert_eq!(t.push('r', t0 + Duration::from_millis(300)), "br");
        assert!(t.is_active(t0 + Duration::from_millis(400)));
        assert_eq!(t.push('a', t0 + Duration::from_millis(2000)), "a");
        assert!(!t.is_active(t0 + Duration::from_millis(4000)));
    }
}
