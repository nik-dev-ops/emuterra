use super::*;

impl TerminalApp {
    /// The URL under the pointer, and the modifier the window was configured
    /// with — what a person would need to know to click it.
    pub fn url_modifier(&self) -> crate::urls::UrlOpenModifier {
        self.url_modifier
    }

    /// The URL under the pointer, if the pointer is over one.
    ///
    /// The **whole** URL, including the part a wrap put on the next row, so
    /// the text the status strip shows is the text that would open.
    pub fn url_under_pointer(&self, x: f32, y: f32) -> Option<String> {
        self.target_under_pointer(x, y).map(|t| t.url().to_string())
    }
}
impl TerminalApp {
    /// Opens the URL under the pointer, if the gesture says so.
    ///
    /// The **verdict** comes from [`crate::urls::verdict_for_target`] and
    /// nothing here decides anything: the rule is one function, and this is
    /// the hand that carries it out.
    ///
    /// A **link** (`OSC 8`) and a URL found in the text are both asked about
    /// through that one function, so the two cannot answer differently — and
    /// the scheme allow-list, the length bound and the `file:` rule are the
    /// same for both.
    pub(super) fn open_url_under_pointer(&mut self, x: f32, y: f32) {
        let ctrl = self.mods.contains(winit::keyboard::ModifiersState::CONTROL);
        let target = self.target_under_pointer(x, y);
        let host = self.session_host().map(str::to_string);
        match crate::urls::verdict_for_target(
            self.url_modifier,
            ctrl,
            target.as_ref(),
            host.as_deref(),
        ) {
            crate::urls::Verdict::NotOpenable => {}
            crate::urls::Verdict::Refused(reason) => {
                self.say_for(reason);
            }
            crate::urls::Verdict::Open(url) => {
                let outcome = self.url_opener.open(&url);
                match outcome {
                    Ok(()) => self.say_for(tr!("status.url-opened", "url" => &url)),
                    Err(reason) => self.say_for(reason),
                }
            }
        }
    }
}
