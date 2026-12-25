//! The URL-open policy.
use emuterra_session::tr;
use emuterra_termcore::url as termurl;

pub const MAX_URL_LEN: usize = 2048;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlOpenModifier {
    Ctrl,
    None,
}
impl UrlOpenModifier {
    pub const ALL: [Self; 2] = [Self::Ctrl, Self::None];
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::None => "none",
        }
    }
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ctrl" => Some(Self::Ctrl),
            "none" => Some(Self::None),
            _ => None,
        }
    }
    pub fn from_settings(settings: &emuterra_session::Settings) -> Self {
        apply_file_policy(settings);
        Self::parse(settings.str_or_default("terminal.url_open_modifier")).unwrap_or(Self::Ctrl)
    }
}
/// Applies `terminal.url_allow_file` (default off) to the process-wide link
/// policy. Called whenever a front end reads its URL settings.
pub fn apply_file_policy(settings: &emuterra_session::Settings) {
    termurl::set_file_links_allowed(settings.bool_or_default("terminal.url_allow_file"));
}
pub fn opens(modifier: UrlOpenModifier, ctrl: bool) -> bool {
    matches!(modifier, UrlOpenModifier::Ctrl) && ctrl
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    NotOpenable,
    Refused(String),
    Open(String),
}
pub const TRAILING_PUNCTUATION: &[char] = &['.', ',', ';', ':', ')', '\'', '"'];
pub fn for_the_opener(url: &str) -> &str {
    url.trim_end_matches(TRAILING_PUNCTUATION)
}
pub fn verdict(modifier: UrlOpenModifier, ctrl: bool, url: Option<&str>) -> Verdict {
    if !opens(modifier, ctrl) {
        return Verdict::NotOpenable;
    }
    let Some(url) = url else {
        return Verdict::NotOpenable;
    };
    let url = for_the_opener(url);
    let length = url.chars().count();
    if length > MAX_URL_LEN {
        return Verdict::Refused(
            tr!("urls.too-long", "length" => &length.to_string(), "limit" => &MAX_URL_LEN.to_string()),
        );
    }
    if !termurl::scheme_is_allowed(url) {
        return refusal_for(url);
    }
    if let Some(refused) = launcher_refusal(url) {
        return refused;
    }
    Verdict::Open(url.to_string())
}
/// The path of a `file:` URL, percent-decoded, without the query or fragment.
fn file_url_path(url: &str) -> Option<String> {
    let rest = url.get(..5).filter(|p| p.eq_ignore_ascii_case("file:"))?;
    let rest = &url[rest.len()..];
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let path = match rest.strip_prefix("//") {
        Some(after) => after.find('/').map_or("", |i| &after[i..]),
        None => rest,
    };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}
/// A `file:` link to a type the system would **run** is never handed to the
/// opener: the path is percent-decoded first, so `a%2Eexe` is the launcher
/// type `a.exe` it names.
fn launcher_refusal(url: &str) -> Option<Verdict> {
    let path = file_url_path(url)?;
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    emuterra_core::edit::is_launcher_name(name)
        .then(|| Verdict::Refused(tr!("urls.launcher-refused", "name" => name)))
}
fn refusal_for(url: &str) -> Verdict {
    match termurl::scheme(url).or_else(|| termurl::scheme_prefix(url)) {
        Some(s) => Verdict::Refused(tr!("urls.not-a-scheme", "scheme" => s)),
        None => Verdict::Refused(tr!("urls.not-a-url")),
    }
}
pub fn verdict_for_target(
    modifier: UrlOpenModifier,
    ctrl: bool,
    target: Option<&termurl::Target>,
    session_host: Option<&str>,
) -> Verdict {
    if !opens(modifier, ctrl) {
        return Verdict::NotOpenable;
    }
    match target {
        None => Verdict::NotOpenable,
        Some(termurl::Target::Url(url)) => verdict(modifier, ctrl, Some(url)),
        Some(termurl::Target::Link { link, text }) => {
            if let Some((visible, target)) = termurl::link_text_mismatch(text, &link.url) {
                return Verdict::Refused(
                    tr!("urls.text-mismatch", "visible" => &visible, "target" => &target),
                );
            }
            let length = link.url.chars().count();
            if length > MAX_URL_LEN {
                return Verdict::Refused(
                    tr!("urls.link-too-long", "length" => &length.to_string(), "limit" => &MAX_URL_LEN.to_string()),
                );
            }
            // Another machine's `file:` path is named as such even while
            // `file:` links are off, so the note says why (it is refused
            // either way).
            if termurl::scheme(&link.url).is_some_and(|s| s.eq_ignore_ascii_case("file")) {
                match termurl::host_of(&link.url) {
                    Some(host) => {
                        if !session_host.is_some_and(|own| own.eq_ignore_ascii_case(&host)) {
                            return Verdict::Refused(tr!("urls.not-own-host", "host" => &host));
                        }
                    }
                    // A host-less `file:///path` names a LOCAL path. In a tab
                    // of a remote session the text came from the remote side,
                    // so the link is refused there.
                    None if session_host.is_some() => {
                        return Verdict::Refused(tr!("urls.file-from-remote-session"));
                    }
                    None => {}
                }
            }
            if !termurl::scheme_is_allowed(&link.url) {
                return refusal_for(&link.url);
            }
            if let Some(refused) = launcher_refusal(&link.url) {
                return refused;
            }
            Verdict::Open(link.url.clone())
        }
    }
}
pub fn hover_text(target: &termurl::Target) -> String {
    match target {
        termurl::Target::Url(url) => url.clone(),
        termurl::Target::Link { link, text } => {
            if termurl::link_text_mismatch(text, &link.url).is_some() {
                format!("{} → {}", text.trim(), link.url)
            } else {
                link.url.clone()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_modified_click_on_a_web_url_opens_it() {
        assert_eq!(
            verdict(UrlOpenModifier::Ctrl, true, Some("https://example.org).")),
            Verdict::Open("https://example.org".into())
        );
        assert_eq!(
            verdict(UrlOpenModifier::Ctrl, false, Some("https://example.org")),
            Verdict::NotOpenable
        );
        assert_eq!(
            verdict(UrlOpenModifier::None, true, Some("https://example.org")),
            Verdict::NotOpenable
        );
        assert!(matches!(
            verdict(UrlOpenModifier::Ctrl, true, Some("file:///tmp/x")),
            Verdict::Refused(_)
        ));
        for unsafe_url in ["javascript:alert(1)", "data:text/plain,x"] {
            assert!(matches!(
                verdict(UrlOpenModifier::Ctrl, true, Some(unsafe_url)),
                Verdict::Refused(_)
            ));
        }
    }
    #[test]
    fn file_links_are_refused_by_default() {
        let target = |url: &str| termurl::Target::Link {
            link: emuterra_termcore::hyperlink::Link::new(url),
            text: url.into(),
        };
        assert!(matches!(
            verdict_for_target(
                UrlOpenModifier::Ctrl,
                true,
                Some(&target("file://remote/tmp/x")),
                Some("local")
            ),
            Verdict::Refused(_)
        ));
        // `file:` is opt-in: even the session's own host is refused by
        // default, and so is a host-less link from a remote session.
        for url in ["file://local/tmp/x", "file:///tmp/x"] {
            assert!(matches!(
                verdict_for_target(
                    UrlOpenModifier::Ctrl,
                    true,
                    Some(&target(url)),
                    Some("local")
                ),
                Verdict::Refused(_)
            ));
        }
    }
}
