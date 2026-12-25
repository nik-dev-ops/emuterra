use super::*;

mod clicks;
mod pointer;

pub use clicks::{click_streak, clicks_for, ClickHandler, Clicks};
pub(crate) use pointer::TerminalDrag;
