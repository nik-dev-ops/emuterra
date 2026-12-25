//! The Home page's way in to the hosts.
//!
//! The sentence is the **catalogue's**: the window asks for the label and puts
//! it on the button; it never writes the words itself.

/// The catalogue key of the Home page's way in to the hosts.
pub const SHOW_HOSTS_KEY: &str = "home.show-hosts";

/// The Home page's way in to the hosts, in the language the window speaks.
pub fn show_hosts_label() -> String {
    emuterra_session::tr!(SHOW_HOSTS_KEY)
}
