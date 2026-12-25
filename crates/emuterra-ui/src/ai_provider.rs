//! The **AI call** the palette asks, built once for this crate.
//!
//! This file is **not** a module of the library: `src/main.rs` and
//! `examples/shell.rs` include it by path, and the library and its tests never
//! name `emuterra-ai`. The seam is `emuterra_ui::ai_request::Provider`, and
//! this is where the product supplies the real one; a test supplies a fake.
//!
//! ## What it does
//!
//! It resolves the profile (`ai.profile` names one of `ai.toml`'s), reads the
//! key **only for a keyed profile**, builds the context from the request's
//! three inputs through the redactor, asks the provider and hands the answer
//! back as the panel's `Suggestion`. The prompt is
//! `emuterra_ai::Action::build_prompt`, the same builder the CLI uses, so the
//! two halves cannot disagree about the bytes.

/// The **auditor** the suggestion panel reports its decisions to.
///
/// ## What it does
///
/// It writes **one line per decision** into the **same** audit log the MCP
/// gate writes: *Run here* is `allowed`, *Reject* is `refused` and a panel
/// that was closed without running the command is `dismissed`. The **tool**
/// field says where the decision came from — `palette:<action>` — and the
/// line carries the time, the profile, the session and the **byte count**,
/// and **never** the command the model proposed.
///
/// ## Why it is here and not in the window
///
/// Because the **log file** is the AI crate's, and the path is the paths'
/// (`ai.audit_path`, or the log directory's file). The window reports the
/// decision through [`emuterra_ui::ai_audit::Auditor`] and does not know
/// where the line goes — the same division the provider seam makes.
///
/// ## Why a refusal and a dismissal are two words
///
/// Because they are two facts: *Reject* is an answer, and a panel that was
/// closed is a decision not to run. The MCP gate's own close stays
/// `refused` — there the tool was proposed.
pub fn audit(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> emuterra_ui::ai_audit::Auditor {
    use emuterra_ai::audit::{panel_record, Decision};
    use emuterra_ai::{AiSettings, AuditWriter, Clock, SystemClock};

    let writer = AuditWriter::from_settings(paths.ai_audit_file(settings), settings);
    let profile = AiSettings::from_settings(settings).profile;
    let clock = SystemClock;
    std::sync::Arc::new(move |facts: emuterra_ui::ai_audit::Facts| {
        let decision = match facts.outcome {
            emuterra_ui::ai_audit::Outcome::Allowed => Decision::Allowed,
            emuterra_ui::ai_audit::Outcome::Refused => Decision::Refused,
            emuterra_ui::ai_audit::Outcome::Dismissed => Decision::Dismissed,
        };
        let record = panel_record(
            clock.now(),
            profile.clone(),
            &facts.action,
            facts.bytes,
            facts.session,
            decision,
        );
        // A record that breaks the rules is refused by the writer and the
        // file is not touched — the window does not panic over a log line.
        let _ = writer.append(&record);
    })
}

/// The **AI provider** the palette asks.
///
/// ## Why the call is built here and not in the window
///
/// Because the client, the profile file, the key and the prompt builder are
/// `emuterra-ai`'s, and the window is handed only a closure
/// ([`emuterra_ui::ai_request::Provider`]). The library does not name the AI
/// crate; the binary does. The call runs on the worker
/// [`emuterra_ui::ai_panel::ask_on_a_worker`] starts, never on the thread that
/// draws.
///
/// ## What is sent, and what is not
///
/// The three inputs are the request's own — the selection, the last command
/// and the pane's last `ai.context_lines_default` lines — and each is run
/// through the **redactor** the settings name before it is put into a
/// `Context`. The prompt is `Action::build_prompt`, the same builder the CLI
/// uses, so the window and the command line cannot build a prompt differently. The answer
/// is the model's own text, byte for byte: the suggestion panel shows it and
/// *Run here* is the only door to the session.
///
/// ## The failure is a sentence
///
/// A turned-off assistant, a profile the file does not hold, a key that is
/// not there and an endpoint that did not answer are all `Err(String)`, which
/// the window puts on the status strip. A provider that returned an empty
/// command on failure would be a panel that types nothing and says nothing.
pub fn build(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
    store: std::sync::Arc<dyn emuterra_secrets::SecretStore>,
) -> emuterra_ui::ai_request::Provider {
    use emuterra_ai::provider::{AnthropicProvider, KeySource, NoKey, OpenAiProvider, Provider};
    use emuterra_ai::{
        Action, AiSettings, AiStore, Context, ContextLimits, HttpClient, ProfileSet, Redactor,
        UreqClient,
    };
    use emuterra_secrets::{Secret, SecretKey};

    /// The one key a call may read — and the provider asks for it only at the
    /// moment of the call.
    struct OneKey(Option<Secret>);
    impl KeySource for OneKey {
        fn key(&self) -> Option<Secret> {
            self.0.clone()
        }
    }

    /// The two providers this build knows, behind one trait object.
    enum TheProvider {
        Anthropic(AnthropicProvider),
        OpenAi(OpenAiProvider),
    }
    impl TheProvider {
        fn complete(
            &self,
            request: &emuterra_ai::provider::CompletionRequest,
        ) -> Result<emuterra_ai::provider::Completion, emuterra_ai::provider::ProviderError>
        {
            match self {
                TheProvider::Anthropic(provider) => provider.complete(request),
                TheProvider::OpenAi(provider) => provider.complete(request),
            }
        }
    }

    // Read **once**: the profile file is a file, and the settings are a
    // snapshot the caller handed over. The timeout is the schema's.
    let settings = settings.clone();
    let ai = AiSettings::from_settings(&settings);
    let profiles = ProfileSet::load(&paths.ai_file());
    let store = AiStore::from_store(store);
    let client: std::sync::Arc<dyn HttpClient> =
        std::sync::Arc::new(UreqClient::new(ai.request_timeout()));

    std::sync::Arc::new(move |request: emuterra_ui::ai_request::Request| {
        if !ai.enabled {
            return Err(emuterra_session::tr!("ai-panel.ai-off"));
        }
        // The **action** the window chose, in the crate's vocabulary. The two
        // enums are the same seven actions in the same order; the mapping is
        // written out so a row added to one and not the other is a compile
        // error here.
        let action = match request.action {
            emuterra_ui::ai_palette::Action::ExplainLastCommand => Action::ExplainLastCommand,
            emuterra_ui::ai_palette::Action::MakeCommand => Action::MakeCommand,
            emuterra_ui::ai_palette::Action::FixError => Action::FixError,
            emuterra_ui::ai_palette::Action::ExplainSelection => Action::ExplainSelection,
            emuterra_ui::ai_palette::Action::Translate => Action::Translate,
            emuterra_ui::ai_palette::Action::Summarise => Action::Summarise,
            emuterra_ui::ai_palette::Action::StrengthenPrompt => Action::StrengthenPrompt,
        };
        let profile_name = ai.profile.clone();
        // "no such profile" is the **window's** panel (the reason and a
        // button to Settings → AI), not a sentence on the status strip.
        let profile = profiles.active(&profile_name).map_err(|e| match e {
            emuterra_ai::ProfileError::Unknown { .. } => {
                emuterra_ui::ai_request::NO_PROFILE.to_string()
            }
            other => other.to_string(),
        })?;
        // The key is read **only for a keyed profile**: a local endpoint takes
        // no key and its store is never touched.
        let key: std::sync::Arc<dyn KeySource> = if profile.is_local() {
            std::sync::Arc::new(NoKey)
        } else {
            let parsed = emuterra_ai::keyref::KeyRef::parse(&profile.api_key_ref);
            let secret = parsed.and_then(|(service, user)| {
                store
                    .store()
                    .get(&SecretKey { service, user })
                    .ok()
                    .flatten()
            });
            match secret {
                Some(secret) => std::sync::Arc::new(OneKey(Some(secret))),
                None => {
                    return Err(emuterra_session::tr!(
                        "ai-panel.no-api-key",
                        "profile" => &profile_name
                    ))
                }
            }
        };
        let provider = match profile.provider.trim() {
            "anthropic" => TheProvider::Anthropic(AnthropicProvider::new(
                profile.clone(),
                std::sync::Arc::clone(&client),
                key,
            )),
            "openai" => TheProvider::OpenAi(OpenAiProvider::new(
                profile.clone(),
                std::sync::Arc::clone(&client),
                key,
            )),
            other => {
                return Err(emuterra_session::tr!(
                    "ai-panel.unknown-provider",
                    "provider" => other
                ))
            }
        };

        // **Redaction before the context**, the same order the CLI uses: the
        // marker never reaches the request builder, and the markers' own
        // boundary text is added afterwards by `Context::build`.
        let redactor = Redactor::from_settings(&settings);
        let selection = request
            .selection
            .as_deref()
            .map(|text| redactor.redact(text));
        let last_command = request
            .last_command
            .as_deref()
            .map(|text| redactor.redact(text));
        let lines: Vec<String> = request
            .lines
            .iter()
            .map(|line| redactor.redact(line))
            .collect();
        let limits = ContextLimits::from_settings(&settings);
        let context = match action {
            // The request **is** the text: *make a command* is asked about the
            // person's own words, and the pane's output is not part of the
            // question (the CLI's rule, for the same reason).
            Action::MakeCommand => {
                let text = selection.or(last_command);
                Context::build(&[], text.as_deref(), None, None, &limits)
            }
            // *Explain the last command* and *fix an error* are about the
            // command and the output below it.
            Action::ExplainLastCommand | Action::FixError => {
                Context::build(&lines, None, last_command.as_deref(), None, &limits)
            }
            // The rest are about the selection, with the pane's lines when
            // there is no selection.
            _ => Context::build(&lines, selection.as_deref(), None, None, &limits),
        };
        let prompt = action.build_prompt(&context);
        let completion = provider
            .complete(&prompt.as_completion_request())
            .map_err(|e| e.to_string())?;
        // The mark is the AI crate's **one** function over the words of the
        // command, and only an answer that *is* a command is checked: prose
        // is never a shell command.
        let changes_system = action.produces_command()
            && emuterra_ai::action::command_changes_system(&completion.text);
        Ok(emuterra_ui::ai_panel::Suggestion::new(
            completion.text,
            "",
            changes_system,
        ))
    })
}
