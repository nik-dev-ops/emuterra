//! Optional, persistent guidance for a genuinely empty first launch.

/// The action opened by a first-run step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingAction {
    /// Import configured hosts or add a host.
    ImportHosts,
    /// Start a connection from Home's quick-connect field.
    Connect,
    /// Open the SFTP file browser.
    FindFiles,
}

/// One step shown on Home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardingStep {
    pub action: OnboardingAction,
    pub title_key: &'static str,
    pub button_key: &'static str,
    pub detail_key: &'static str,
    pub state_key: &'static str,
}

impl OnboardingStep {
    pub fn title(&self) -> String {
        emuterra_session::tr!(self.title_key)
    }

    pub fn button(&self) -> String {
        emuterra_session::tr!(self.button_key)
    }

    pub fn detail(&self) -> String {
        emuterra_session::tr!(self.detail_key)
    }

    pub fn done_label(&self) -> String {
        emuterra_session::tr!("onboarding.done")
    }

    pub fn skip_label(&self) -> String {
        emuterra_session::tr!("onboarding.skip-step")
    }
}

/// Stable step order and the settings key that records completion or skipping.
pub const ONBOARDING_STEPS: [OnboardingStep; 3] = [
    OnboardingStep {
        action: OnboardingAction::ImportHosts,
        title_key: "onboarding.import-hosts.title",
        button_key: "onboarding.import-hosts.button",
        detail_key: "onboarding.import-hosts.detail",
        state_key: "ui.onboarding_import_hosts_done",
    },
    OnboardingStep {
        action: OnboardingAction::Connect,
        title_key: "onboarding.connect.title",
        button_key: "onboarding.connect.button",
        detail_key: "onboarding.connect.detail",
        state_key: "ui.onboarding_connect_done",
    },
    OnboardingStep {
        action: OnboardingAction::FindFiles,
        title_key: "onboarding.find-files.title",
        button_key: "onboarding.find-files.button",
        detail_key: "onboarding.find-files.detail",
        state_key: "ui.onboarding_find_files_done",
    },
];

pub const DO_NOT_SHOW_KEY: &str = "ui.onboarding_do_not_show";
pub const STARTED_KEY: &str = "ui.onboarding_started";
pub const DO_NOT_SHOW_LABEL_KEY: &str = "onboarding.do-not-show-again";

/// Whether automatic onboarding applies to this launch.
///
/// A previously started first run remains eligible after its first persisted
/// step creates settings.toml. A settings file or bookmark on an uninitialized
/// install identifies an existing user and suppresses the strip.
pub fn automatic_first_run(
    settings_file_exists: bool,
    bookmarks_exist: bool,
    started: bool,
) -> bool {
    started || (!settings_file_exists && !bookmarks_exist)
}

/// Steps still pending, unless the person has hidden the strip globally.
pub fn steps(settings: &emuterra_session::Settings, automatic: bool) -> Vec<OnboardingStep> {
    if !automatic || settings.bool_or_default(DO_NOT_SHOW_KEY) {
        return Vec::new();
    }
    pending_steps(settings)
}

/// Pending steps regardless of automatic visibility, for the Help menu's
/// explicit "show me again" action.
pub fn pending_steps(settings: &emuterra_session::Settings) -> Vec<OnboardingStep> {
    ONBOARDING_STEPS
        .iter()
        .copied()
        .filter(|step| !settings.bool_or_default(step.state_key))
        .collect()
}

/// The labels used by the strip's global dismissal control.
pub fn do_not_show_label() -> String {
    emuterra_session::tr!(DO_NOT_SHOW_LABEL_KEY)
}

/// The Home strip's transient state. Durable state is written by the caller
/// through `Settings::update`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Onboarding {
    steps: Vec<OnboardingStep>,
    hidden: bool,
}

impl Onboarding {
    pub fn from_steps(steps: Vec<OnboardingStep>) -> Self {
        Self {
            steps,
            hidden: false,
        }
    }

    pub fn steps(&self) -> &[OnboardingStep] {
        if self.hidden {
            &[]
        } else {
            &self.steps
        }
    }

    pub fn step(&self, index: usize) -> Option<&OnboardingStep> {
        if self.hidden {
            None
        } else {
            self.steps.get(index)
        }
    }

    pub fn complete(&mut self, index: usize) -> Option<OnboardingStep> {
        (index < self.steps.len()).then(|| self.steps.remove(index))
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() || self.hidden
    }

    pub fn hide(&mut self) {
        self.hidden = true;
    }

    pub fn show(&mut self) {
        self.hidden = false;
    }

    pub fn replace(&mut self, steps: Vec<OnboardingStep>) {
        self.steps = steps;
        self.hidden = false;
    }
}
