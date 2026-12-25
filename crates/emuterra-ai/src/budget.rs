//! The **account** of one session's AI use: what has been spent so far, and
//! the refusal when the next call would pass a limit.
//!
//! ## Two things are called "the budget", and this file is one of them
//!
//! The **limits** are the three `ai.budget.*` settings keys, read into one
//! struct by [`crate::config::BudgetLimits`] — what *may* be spent. This file
//! holds the **account**: what *has* been spent. They are two different
//! things, and `Budget { tokens, calls, cost }` is the account.
//!
//! Two types with the same name would be two answers to "what is the
//! budget?", so they are named apart: the limits are `BudgetLimits` and the
//! account is `Budget`. The account is what the limits are compared against,
//! and the refusal — [`BudgetExceeded`] — is about the account.
//!
//! ## The account holds the limits, so a call can be refused **before** it is
//! made
//!
//! `take` refuses a call that would pass a limit and **does not record it**:
//! the call was not made, so nothing was spent. A refused call leaves the
//! account exactly as it was.
//!
//! ## The numbers come from the schema and from nowhere else
//!
//! The limits are read by [`crate::config::AiSettings::from_settings`] out of
//! the three `ai.budget.*` keys, and a key that is absent falls back to the
//! schema's own default — so this module holds no copy of a default that could
//! drift.
//!
//! ## The cost is in US dollars, and it is only meaningful for a profile with
//! a price
//!
//! A profile without one spends `0.0`, and the cost limit is never the reason
//! a call is refused.

use crate::config::BudgetLimits;

/// The refusal: the session's budget is spent.
///
/// The reason is a sentence for a person, and it names **which** limit was
/// passed and by how much — the three numbers are the ones a person needs to
/// decide whether to raise the limit or to stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetExceeded {
    /// The reason, in a sentence.
    pub reason: String,
}

impl std::fmt::Display for BudgetExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// The **account** of one session: what has been spent so far.
///
/// The three numbers are the spent amounts; the limits they are compared
/// against are held beside them, so that a call can be refused before it is
/// made.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    /// The tokens spent so far.
    pub tokens: u64,
    /// The calls made so far.
    pub calls: u64,
    /// The cost spent so far, in US dollars.
    pub cost: f32,
    /// The limits in force.
    limits: BudgetLimits,
}

impl Budget {
    /// An **empty account** under the given limits.
    pub fn new(limits: BudgetLimits) -> Self {
        Self {
            tokens: 0,
            calls: 0,
            cost: 0.0,
            limits,
        }
    }

    /// The limits in force.
    pub fn limits(&self) -> &BudgetLimits {
        &self.limits
    }

    /// **Records one call** — `tokens` tokens and `cost` US dollars — and
    /// answers the refusal when the call would pass a limit.
    ///
    /// A refused call is **not** recorded: the call was not made, so nothing
    /// was spent, and the account is exactly as it was before.
    ///
    /// The limits are checked in a fixed order — the **tokens**, then the
    /// **calls**, then the **cost** — so the reason names the same limit every
    /// time for the same account. A limit of zero is a real limit: a session
    /// with no tokens allowed may not spend any.
    pub fn take(&mut self, tokens: u64, cost: f32) -> Result<(), BudgetExceeded> {
        if let Some(reason) = self.exceeded_by(tokens, cost) {
            return Err(BudgetExceeded { reason });
        }
        self.tokens = self.tokens.saturating_add(tokens);
        self.calls = self.calls.saturating_add(1);
        self.cost += cost;
        Ok(())
    }

    /// **The reason the next call would be refused**, or `None` when it would
    /// be allowed.
    ///
    /// The same checks as [`Budget::take`], without changing anything — so a
    /// caller can ask before it spends.
    pub fn exceeded_by(&self, tokens: u64, cost: f32) -> Option<String> {
        let tokens_after = self.tokens.saturating_add(tokens);
        if tokens_after > self.limits.max_tokens as u64 {
            return Some(format!(
                "AI budget exceeded: the tokens of this session would be {tokens_after}, \
                 over the limit of {}",
                self.limits.max_tokens
            ));
        }
        let calls_after = self.calls.saturating_add(1);
        if calls_after > self.limits.max_calls_per_session as u64 {
            return Some(format!(
                "AI budget exceeded: the calls of this session would be {calls_after}, \
                 over the limit of {}",
                self.limits.max_calls_per_session
            ));
        }
        let cost_after = self.cost + cost;
        if cost_after > self.limits.max_cost_per_session_usd {
            return Some(format!(
                "AI budget exceeded: the cost of this session would be {cost_after:.4} USD, \
                 over the limit of {:.4} USD",
                self.limits.max_cost_per_session_usd
            ));
        }
        None
    }
}
