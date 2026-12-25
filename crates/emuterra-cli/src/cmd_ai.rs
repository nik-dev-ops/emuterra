//! `emt ai` — the AI's key in the **credential store**, and the AI's own
//! test.
//!
//! The key of an AI profile is a secret like any other: it lives in the OS
//! keyring, or in the encrypted vault file where the machine has no keyring,
//! and it is **never** in `ai.toml`. The file holds a **reference** to it
//! (`emuterra.ai.<profile>.<field>`), and this command is the other half: it
//! writes the key into the store and prints the reference the profile is to
//! name.
//!
//! ## Three rules
//!
//! - **The value is read from the terminal** and never from `argv`: a key on
//!   the command line is in the shell's history and in `ps` output. A **pipe**
//!   is refused unless `--stdin` says that is what the person meant — the
//!   CLI's own rule, the same one the password of a host obeys.
//! - **The value is never printed**: not on stdout, not on stderr, not in a
//!   `Debug` and not in a log. The output names the **reference** and the
//!   **store** and nothing else.
//! - **The store is the product's own**: the backend is chosen once, out of
//!   `secrets.backend` and the portable rule, so the AI's key lands in the
//!   same kind of store as the passwords do.
//!
//! ## The two **check** commands
//!
//! `emt ai test` and `emt ai models` are the diagnostics of the
//! AI's setup: which profile is in force, which model it names, whether the
//! key is there and whether the endpoint answers.
//!
//! They follow the rules of the key's own command:
//!
//! - **Without a key the command says "no key" and asks for nothing.** The key
//!   is only ever read from the credential store — the one command that reads a
//!   key from a person is `emt ai key set` — and a program that asked for
//!   a key would be a program that phones home for a credential.
//! - **The key is never printed.** The output says whether the key is there;
//!   the value stays in the store.
//! - **The models are the endpoint's own.** The listing is what the server
//!   answers, and no model id is written into this program's code: the model is
//!   **data** in `ai.toml`.

use crate::{AiAction, Ctx, Output};

/// The command — what the binary calls.
pub fn run(ctx: &Ctx, action: AiAction) -> u8 {
    output(ctx, action).print()
}

/// The command's output, computed and **not** printed.
///
/// "The output must not contain the key" is a claim about **bytes**, and a
/// claim about bytes cannot be checked by a test that cannot see the bytes.
pub fn output(ctx: &Ctx, action: AiAction) -> Output {
    #[cfg(feature = "ai")]
    {
        ai::output(ctx, action)
    }
    #[cfg(not(feature = "ai"))]
    {
        let _ = (ctx, action);
        not_built()
    }
}

/// The message of a build that does not have the commands.
///
/// It names the feature and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo.
#[cfg(not(feature = "ai"))]
fn not_built() -> Output {
    Output::fault(
        format!(
            "✗ {}\n  {}\n  {}\n",
            crate::i18n::t("cmd.ai.not-built"),
            crate::i18n::t("cmd.ai.not-built-detail"),
            crate::i18n::t("cmd.ai.not-built-how")
        ),
        crate::EXIT_CONFIG,
    )
}

/// The half that needs the `ai` feature — the store and the reader.
#[cfg(feature = "ai")]
mod ai {
    use super::*;
    use crate::{AiKeyAction, EXIT_CONFIG, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};
    use emuterra_ai::AiStore;
    use emuterra_secrets::{Secret, SecretError, VaultUnlocker};

    /// The command with the **product's** store.
    ///
    /// The backend is chosen **once**, by the product, out of
    /// `secrets.backend` and the portable rule; the AI's store is opened over
    /// **that** selection, so a machine with no keyring keeps the AI's key in
    /// the same vault as the passwords, and a portable copy keeps it in the
    /// vault too.
    pub fn output(ctx: &Ctx, action: AiAction) -> Output {
        match action {
            AiAction::Key(key) => {
                let from_stdin = from_stdin_of(&key);
                let unlocker: std::sync::Arc<dyn VaultUnlocker> =
                    std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin_with(from_stdin));
                let selected = crate::store::selected(ctx, unlocker.clone());
                let selection = emuterra_secrets::backend::Selection {
                    backend: selected.backend,
                    note: selected.note.clone(),
                };
                let store = AiStore::open(&selection, &crate::store::vault_path(ctx), unlocker);
                let mut out = output_with_key_reading(
                    ctx,
                    key,
                    &store,
                    &mut std::io::stdin(),
                    stdin_is_a_terminal(),
                );
                if let Some(note) = &selected.note {
                    // The note **first**: it is the reason for everything the
                    // command is about to say about the store. `--quiet`
                    // silences it: a note is a note and not a fault.
                    if !ctx.quiet {
                        out.stderr = format!("{note}\n{}", out.stderr);
                    }
                }
                out
            }
            AiAction::Test { ai_profile } => match the_tools(ctx) {
                Ok(tools) => {
                    let mut out = check::test(
                        ctx,
                        ai_profile,
                        &tools.ai,
                        tools.client.clone(),
                        &tools.store,
                    );
                    with_store_note(ctx, &tools, &mut out);
                    out
                }
                Err(out) => out,
            },
            AiAction::Models { ai_profile } => match the_tools(ctx) {
                Ok(tools) => {
                    let mut out = check::models(
                        ctx,
                        ai_profile,
                        &tools.ai,
                        tools.client.clone(),
                        &tools.store,
                    );
                    with_store_note(ctx, &tools, &mut out);
                    out
                }
                Err(out) => out,
            },
            // The prompt is the shared one of `emuterra-ai`, and the answer
            // is printed — nothing is run.
            action @ (AiAction::Explain(_)
            | AiAction::Fix(_)
            | AiAction::Command { .. }
            | AiAction::Translate(_)
            | AiAction::Summarise(_)) => match the_tools(ctx) {
                Ok(tools) => {
                    let mut out = actions::output(
                        ctx,
                        action,
                        &tools.settings,
                        tools.client.clone(),
                        &tools.store,
                    );
                    with_store_note(ctx, &tools, &mut out);
                    out
                }
                Err(out) => out,
            },
            AiAction::Vision {
                image,
                prompt,
                ai_profile,
            } => match the_tools(ctx) {
                Ok(tools) => {
                    let mut out = actions::vision(
                        ctx,
                        &image,
                        prompt,
                        ai_profile,
                        &tools.settings,
                        tools.client.clone(),
                        &tools.store,
                    );
                    with_store_note(ctx, &tools, &mut out);
                    out
                }
                Err(out) => out,
            },
            // The **audit log** and the **profile file** read no key and no
            // endpoint: they are the person's own files, and the two
            // commands answer from disk.
            AiAction::Audit => actions::audit(ctx),
            AiAction::Init { file } => actions::init(ctx, file),
            AiAction::CheckCommand { sql, script, text } => {
                actions::check_command(ctx, sql, script, &text)
            }
        }
    }

    /// The note about the store's choice, in front of whatever the command
    /// said. `--quiet` silences it: a note is a note and not a fault.
    fn with_store_note(ctx: &Ctx, tools: &TheTools, out: &mut Output) {
        if let Some(note) = &tools.note {
            if !ctx.quiet {
                out.stderr = format!("{note}\n{}", out.stderr);
            }
        }
    }

    /// The four things the AI commands need — and the note about the store's
    /// choice.
    struct TheTools {
        /// The **whole** settings, because the context limits, the redaction
        /// and the audit path are keys of the same file.
        settings: emuterra_session::Settings,
        /// The settings of the AI, as the program reads them.
        ai: emuterra_ai::AiSettings,
        /// The **client** — the product's own: `ureq` over `rustls`, with the
        /// timeout the schema's `ai.request_timeout_ms` names.
        client: std::sync::Arc<dyn emuterra_ai::HttpClient>,
        /// The **store** — the one the product chose.
        store: AiStore,
        /// The sentence about that choice, when there is one.
        note: Option<String>,
    }

    /// The client's, the store's and the settings' — the product's own.
    fn the_tools(ctx: &Ctx) -> Result<TheTools, Output> {
        // The **settings** first: they name the profile in force and the
        // timeout of one call.
        let settings = match ctx.settings() {
            Ok(settings) => settings,
            Err(e) => return Err(Output::fault(format!("✗ {e}\n"), EXIT_CONFIG)),
        };
        let ai = emuterra_ai::AiSettings::from_settings(&settings);
        let client: std::sync::Arc<dyn emuterra_ai::HttpClient> =
            std::sync::Arc::new(emuterra_ai::UreqClient::new(ai.request_timeout()));
        let unlocker: std::sync::Arc<dyn VaultUnlocker> =
            std::sync::Arc::new(crate::store::TtyUnlocker::from_stdin_with(false));
        let selected = crate::store::selected(ctx, unlocker.clone());
        let selection = emuterra_secrets::backend::Selection {
            backend: selected.backend,
            note: selected.note.clone(),
        };
        let store = AiStore::open(&selection, &crate::store::vault_path(ctx), unlocker);
        Ok(TheTools {
            settings,
            ai,
            client,
            store,
            note: selected.note,
        })
    }

    /// The command with the **store the caller chose** — and the place the key
    /// comes from.
    ///
    /// The seam: the store of the product is built from the settings and the
    /// **terminal**, and a test cannot arrange either — the test process's
    /// stdin is not a terminal, and a test that wrote a key into the real
    /// store would be a test that changes the world. So the store is an
    /// argument here, and the test gives it a `MemoryStore` of its own.
    pub fn output_with_store(ctx: &Ctx, action: AiAction, store: &AiStore) -> Output {
        output_with_store_reading(
            ctx,
            action,
            store,
            &mut std::io::stdin(),
            stdin_is_a_terminal(),
        )
    }

    /// The command with the store the caller chose **and** the place the key
    /// comes from.
    ///
    /// The two extra arguments are the two facts the reading depends on:
    /// **where** the bytes come from and **whether** that place is a terminal.
    /// A test cannot arrange either for the real standard input — the test
    /// process's stdin is not a terminal, and a test that only proved the
    /// refusal would never prove the reading.
    pub fn output_with_store_reading<R: std::io::Read>(
        ctx: &Ctx,
        action: AiAction,
        store: &AiStore,
        input: &mut R,
        is_terminal: bool,
    ) -> Output {
        let AiAction::Key(key) = action else {
            // The check commands have their own half; this one answers the
            // key's own commands and nothing else.
            return Output::fault(
                format!("✗ {}\n", crate::i18n::t("cmd.ai.not-built")),
                EXIT_USAGE,
            );
        };
        output_with_key_reading(ctx, key, store, input, is_terminal)
    }

    /// The key's own commands — over the store the caller chose and the
    /// reader the caller chose.
    fn output_with_key_reading<R: std::io::Read>(
        ctx: &Ctx,
        action: AiKeyAction,
        store: &AiStore,
        input: &mut R,
        is_terminal: bool,
    ) -> Output {
        // The **names** are checked **before** the store is prepared: a name
        // that cannot be part of a reference is the person's mistake, and
        // asking for the vault's master password before saying so would be
        // rude.
        if let Err(message) = check_names(&action) {
            return Output::fault(format!("✗ {message}\n"), EXIT_USAGE);
        }
        // The store is prepared **before** anything is asked of it: the vault
        // is locked until the master password is given, and a **writing**
        // command may create the vault while a **reading** one must not leave
        // a file behind on the person's machine.
        let prepared = match &action {
            AiKeyAction::Set { .. } => store.prepare(),
            _ => store.prepare_existing(),
        };
        if let Err(e) = prepared {
            return store_fault(&e);
        }

        match action {
            AiKeyAction::Ls { .. } => ls(ctx, store),
            AiKeyAction::Set {
                profile_name,
                field,
                stdin,
            } => set(ctx, store, &profile_name, &field, stdin, input, is_terminal),
            AiKeyAction::Rm {
                profile_name,
                field,
                ..
            } => rm(ctx, store, &profile_name, &field),
        }
    }

    /// The names of the action — the profile and the field, when the action
    /// has them.
    fn check_names(action: &AiKeyAction) -> Result<(), String> {
        match action {
            AiKeyAction::Set {
                profile_name,
                field,
                ..
            }
            | AiKeyAction::Rm {
                profile_name,
                field,
                ..
            } => {
                check_name(profile_name, "profile")?;
                check_name(field, "field")
            }
            AiKeyAction::Ls { .. } => Ok(()),
        }
    }

    /// Whether the action says `--stdin`.
    fn from_stdin_of(action: &AiKeyAction) -> bool {
        match action {
            AiKeyAction::Ls { stdin }
            | AiKeyAction::Rm { stdin, .. }
            | AiKeyAction::Set { stdin, .. } => *stdin,
        }
    }

    /// Whether the process's standard input is a terminal.
    fn stdin_is_a_terminal() -> bool {
        use std::io::IsTerminal;
        std::io::stdin().is_terminal()
    }

    /// Saves the key of one field of one profile.
    fn set<R: std::io::Read>(
        ctx: &Ctx,
        store: &AiStore,
        profile: &str,
        field: &str,
        from_stdin: bool,
        input: &mut R,
        is_terminal: bool,
    ) -> Output {
        // The **reading** is the CLI's own (`crate::store::read_a_secret_typed`),
        // so the AI's key and the password of a host are read by the same code,
        // refuse the same three things, hide the typing the same way and say the
        // question first.
        let value = match crate::store::read_a_secret_typed(
            input,
            from_stdin,
            is_terminal,
            "AI key",
            "AI key: ",
        ) {
            Ok(v) => v,
            Err(message) => return Output::fault(format!("✗ {message}\n"), EXIT_USAGE),
        };
        if value.is_empty() {
            return Output::fault(
                format!("✗ {}\n", crate::i18n::t("cmd.ai.key-empty")),
                EXIT_USAGE,
            );
        }
        if let Err(e) = store.set(profile, field, &Secret::new(value)) {
            return store_fault(&e);
        }

        let reference = AiStore::reference(profile, field);
        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "saved": reference,
                        "store": store.store().display_name(),
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }
        // The **reference** and the **store** — and never the key.
        Output::data(
            format!(
                "✓ {}\n  {}\n",
                crate::i18n::t_with(
                    "cmd.ai.key-saved",
                    &[
                        ("reference", &reference),
                        ("where", store.store().display_name()),
                    ],
                ),
                crate::i18n::t_with("cmd.ai.key-saved-hint", &[("reference", &reference)])
            ),
            EXIT_OK,
        )
    }

    /// Lists the AI's keys — the **references** and never a value.
    fn ls(ctx: &Ctx, store: &AiStore) -> Output {
        let references = match store.list() {
            Ok(r) => r,
            Err(e) => return store_fault(&e),
        };

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "keys": references,
                        "store": store.store().display_name(),
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        if references.is_empty() {
            // The phrase is **"no key"**, and it is the whole answer: a person
            // who asks what is in the store and gets nothing must not be left
            // with the idea that the program is about to ask them for one. It
            // asks for nothing — the AI is simply off until a key is put
            // there.
            return Output::data(
                format!(
                    "{}\n  {}\n",
                    crate::i18n::t("cmd.ai.no-key-stored"),
                    crate::i18n::t("cmd.ai.save-key-hint")
                ),
                EXIT_OK,
            );
        }

        let mut out = String::new();
        out.push_str(&format!(
            "{}\n\n",
            crate::i18n::t_counted(
                ["cmd.ai.keys.one", "cmd.ai.keys.few", "cmd.ai.keys.many"],
                references.len(),
                &[
                    ("count", &references.len().to_string()),
                    ("where", store.store().display_name()),
                ],
            )
        ));
        for reference in &references {
            out.push_str(&format!("  {reference}\n"));
        }
        Output::data(out, EXIT_OK)
    }

    /// Removes one key of the AI.
    fn rm(ctx: &Ctx, store: &AiStore, profile: &str, field: &str) -> Output {
        let reference = AiStore::reference(profile, field);
        // "There is nothing to remove" and "the removal failed" are different
        // facts, and the stores do not tell them apart: `delete` on a key that
        // is not there succeeds. So the **existence** is asked first — and the
        // answer is a key, never a value.
        match store.get(profile, field) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Output::fault(
                    format!(
                        "✗ {}\n  {}\n",
                        crate::i18n::t_with("cmd.ai.no-key-for", &[("reference", &reference)]),
                        crate::i18n::t("cmd.ai.list-keys-hint")
                    ),
                    EXIT_NOT_FOUND,
                )
            }
            Err(e) => return store_fault(&e),
        }
        if let Err(e) = store.delete(profile, field) {
            return store_fault(&e);
        }

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "removed": reference,
                        "store": store.store().display_name(),
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }
        Output::data(
            format!(
                "✓ {}\n",
                crate::i18n::t_with(
                    "cmd.ai.key-removed",
                    &[
                        ("reference", &reference),
                        ("where", store.store().display_name()),
                    ],
                )
            ),
            EXIT_OK,
        )
    }

    /// A name that can be part of a reference.
    ///
    /// The **user** of the key is `{profile}.{field}`, so a name that holds a
    /// dot would make the reference ambiguous — and a reference nobody can
    /// read back is a reference nobody can find.
    fn check_name(name: &str, what: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err(crate::i18n::t_with("cmd.ai.name-empty", &[("what", what)]));
        }
        if name.contains('.') {
            return Err(crate::i18n::t_with("cmd.ai.name-dot", &[("what", what)]));
        }
        if name.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(crate::i18n::t_with("cmd.ai.name-space", &[("what", what)]));
        }
        Ok(())
    }

    /// The message of a fault of the store.
    fn store_fault(e: &SecretError) -> Output {
        Output::fault(
            format!(
                "✗ {}\n",
                crate::i18n::fault_sentence(e.sentence(), &e.to_string())
            ),
            EXIT_CONFIG,
        )
    }
}

/// The two **check** commands — `emt ai test` and `emt ai models`.
///
/// They are the diagnostics of the AI's setup, and they are the **same
/// feature** as the key's own command: the profile in force, the model it
/// names, the key that is (or is not) in the store and the endpoint that
/// answers (or does not).
///
/// ## What they never do
///
/// * **They never ask for a key.** The key is read from the **store**, and a
///   program that asked a person for a key would be a program that phones
///   home for a credential. Without a key the answer is **"no key"**, and
///   nothing is sent.
/// * **They never print the key.** The output says whether the key is there;
///   the value stays in the store.
/// * **They never write a model id.** The model is **data** in `ai.toml`,
///   and the listing is the endpoint's own.
#[cfg(feature = "ai")]
mod check {
    use super::*;
    use crate::{EXIT_AUTH, EXIT_CONFIG, EXIT_CONNECT, EXIT_NOT_FOUND, EXIT_NO_ANSWER, EXIT_OK};
    use emuterra_ai::keyref::KNOWN_SERVICES;
    use emuterra_ai::provider::anthropic::{AnthropicProvider, ANTHROPIC_BASE};
    use emuterra_ai::provider::openai::OPENAI_BASE;
    use emuterra_ai::{
        AiSettings, AiStore, Completion, CompletionRequest, HttpClient, KeyRef, KeySource, NoKey,
        OpenAiProvider, Profile, ProfileError, ProfileSet, Provider, ProviderError, SERVICE_AI,
    };
    use emuterra_secrets::{Secret, SecretKey};
    use std::sync::Arc;

    /// The prompt of the **ping** — the shortest thing that can be asked.
    ///
    /// It is a word and not a sentence: the ping asks whether the endpoint
    /// answers, and the answer's length is the model's own business. The
    /// **ceiling** of the answer is the profile's own `max_tokens` (or the
    /// provider's own default) — this module holds **no number of its own**.
    const PING_PROMPT: &str = "ping";

    /// The **facts** the two commands report.
    ///
    /// They are facts and not sentences: the profile in force, the provider it
    /// names, the model it names, the endpoint it will call and whether the key
    /// is there. Every one of them is **read** — nothing here is invented.
    struct Facts {
        /// The name of the profile in force.
        profile: String,
        /// The protocol the profile names.
        provider: String,
        /// The model the profile names.
        model: String,
        /// The base of the endpoint the provider will call.
        endpoint: String,
        /// The key's **presence** — a sentence, and never the key.
        presence: String,
        /// Whether the key is there.
        has_key: bool,
    }

    impl Facts {
        /// The facts, as the lines a person reads.
        fn lines(&self) -> String {
            format!(
                "profile:  {}\nprovider: {}\nmodel:    {}\nendpoint: {}\nkey:      {}\n",
                self.profile, self.provider, self.model, self.endpoint, self.presence,
            )
        }
    }

    /// The **provider** a profile names — the two this build knows.
    ///
    /// The provider's own wire details live in the AI crate; this module
    /// only chooses the one the profile names and asks it the two questions
    /// the commands have.
    pub(super) enum TheProvider {
        /// The Messages API.
        Anthropic(AnthropicProvider),
        /// The Chat Completions API — and every local server that speaks it.
        OpenAi(OpenAiProvider),
    }

    impl TheProvider {
        /// The protocol's name.
        fn name(&self) -> &'static str {
            match self {
                Self::Anthropic(_) => "anthropic",
                Self::OpenAi(_) => "openai",
            }
        }

        /// The **base** of the endpoint — the profile's own, or the provider's.
        ///
        /// It is the base and not the full URL because the base is what the
        /// profile names: the path belongs to the protocol, and the protocol
        /// belongs to the provider.
        fn base(&self, profile: &Profile) -> String {
            let own = profile.endpoint.trim();
            if own.is_empty() {
                match self {
                    Self::Anthropic(_) => ANTHROPIC_BASE.to_string(),
                    Self::OpenAi(_) => OPENAI_BASE.to_string(),
                }
            } else {
                own.trim_end_matches('/').to_string()
            }
        }

        /// The **ping** — one small completion, to see whether the endpoint
        /// answers.
        fn ping(&self) -> Result<Completion, ProviderError> {
            let request = CompletionRequest::new(PING_PROMPT);
            match self {
                Self::Anthropic(provider) => provider.complete(&request),
                Self::OpenAi(provider) => provider.complete(&request),
            }
        }

        /// The **call** — the whole answer to a prompt.
        pub(super) fn complete(
            &self,
            request: &CompletionRequest,
        ) -> Result<Completion, ProviderError> {
            match self {
                Self::Anthropic(provider) => provider.complete(request),
                Self::OpenAi(provider) => provider.complete(request),
            }
        }

        /// The models, and **where the list came from**.
        ///
        /// The OpenAI-compatible protocol has a listing of its own
        /// (`GET /v1/models`), and it is how a person finds out what a local
        /// server can answer with. The Messages API has no listing in this
        /// build, and the command says so instead of pretending the endpoint
        /// was asked.
        fn listed(&self) -> Result<(Vec<String>, &'static str), ProviderError> {
            match self {
                Self::Anthropic(provider) => Ok((provider.models(), "profile")),
                Self::OpenAi(provider) => Ok((provider.list_models()?, "endpoint")),
            }
        }
    }

    /// A key source that holds **the one key** the store had.
    ///
    /// The key is read once, here, and the provider asks for it at the moment
    /// of the call — so a request that is refused before the key is read
    /// never opens the store.
    struct OneKey(Option<Secret>);

    impl KeySource for OneKey {
        fn key(&self) -> Option<Secret> {
            self.0.clone()
        }
    }

    /// The profile in force — the one the person named, or the one the
    /// settings name.
    ///
    /// `--ai-profile` wins over the settings' `ai.profile`: the person who
    /// typed it meant it more than the file. The name is the **AI's** profile
    /// and not the settings' one — that is the other `--profile`.
    pub(super) fn the_profile(
        ai_profile: Option<String>,
        ai: &AiSettings,
    ) -> Result<(String, Profile), Output> {
        let name = ai_profile.unwrap_or_else(|| ai.profile.clone());
        let profiles = ProfileSet::load(&emuterra_session::Paths::resolve().ai_file());
        match profiles.active(&name) {
            Ok(profile) => Ok((name, profile.clone())),
            Err(e) => {
                // **The kind of the fault decides the code**: a name the file
                // does not hold is the person's argument (exit `5`), and a file
                // that does not parse is the configuration (exit `8`).
                let code = match e {
                    ProfileError::Unknown { .. } => EXIT_NOT_FOUND,
                    _ => EXIT_CONFIG,
                };
                Err(Output::fault(format!("✗ {e}\n"), code))
            }
        }
    }

    /// The **presence** of the key — the sentence the output prints.
    ///
    /// It is a **function of the key**, and it never returns it: a function
    /// that could return the key is a function whose caller cannot tell that
    /// it does not. The key itself is `«redacted»` in every `Debug` and it
    /// leaves this type only through `expose`.
    fn the_presence(key: Option<&Secret>) -> String {
        match key {
            Some(_) => crate::i18n::t("cmd.ai.key-in-store"),
            None => crate::i18n::t("cmd.ai.no-key"),
        }
    }

    /// The key of the profile — the **source** the provider asks, and the
    /// **presence** the output prints.
    ///
    /// The key is read from the **store** and never from the person. A
    /// reference that names **another namespace** is refused: the password of
    /// a host is not an API key, and a program that sent one to an endpoint
    /// would be a program that leaks a credential.
    pub(super) struct TheKey {
        /// The source the provider asks at the moment of the call.
        pub(super) source: Arc<dyn KeySource>,
        /// The presence — a sentence, and never the key.
        pub(super) presence: String,
        /// Whether the key is there.
        pub(super) has_key: bool,
    }

    /// The key of the profile, read out of the store.
    pub(super) fn the_key(store: &AiStore, profile: &Profile) -> Result<TheKey, Output> {
        let reference = profile.api_key_ref.trim();
        if reference.is_empty() {
            // A **local** profile: a server that asks for no key.
            return Ok(TheKey {
                source: Arc::new(NoKey),
                presence: crate::i18n::t("cmd.ai.key-not-needed"),
                has_key: false,
            });
        }
        let Some((service, user)) = KeyRef::parse(reference) else {
            return Err(Output::fault(
                format!(
                    "✗ {}\n  {}\n",
                    crate::i18n::t_with("cmd.ai.unknown-reference", &[("reference", reference)]),
                    crate::i18n::t_with(
                        "cmd.ai.reference-shape",
                        &[("services", &KNOWN_SERVICES.join(", "))]
                    )
                ),
                EXIT_CONFIG,
            ));
        };
        if service != SERVICE_AI {
            return Err(Output::fault(
                format!(
                    "✗ {}\n  {}\n",
                    crate::i18n::t_with(
                        "cmd.ai.other-namespace",
                        &[("reference", reference), ("service", &service)]
                    ),
                    crate::i18n::t_with("cmd.ai.ai-namespace", &[("namespace", SERVICE_AI)])
                ),
                EXIT_CONFIG,
            ));
        }
        // The store is prepared **before** anything is asked of it: the vault
        // is locked until the master password is given, and a **reading**
        // command must not create a vault that is not there. It is prepared
        // **here** and not in the caller, because a **local** profile reads
        // nothing and must not ask for a master password it does not need.
        if let Err(e) = store.prepare_existing() {
            return Err(Output::fault(format!("✗ {e}\n"), EXIT_CONFIG));
        }
        match store.store().get(&SecretKey { service, user }) {
            Ok(Some(secret)) => Ok(TheKey {
                source: Arc::new(OneKey(Some(secret.clone()))),
                presence: the_presence(Some(&secret)),
                has_key: true,
            }),
            // No key: the AI is simply off. The provider asks for the key at
            // the moment of the call and refuses the call itself.
            Ok(None) => Ok(TheKey {
                source: Arc::new(NoKey),
                presence: the_presence(None),
                has_key: false,
            }),
            Err(e) => Err(Output::fault(format!("✗ {e}\n"), EXIT_CONFIG)),
        }
    }

    /// The provider the profile names.
    ///
    /// A protocol this build does not know is a **configuration fault**: a
    /// profile that names a protocol the program cannot speak is a file the
    /// person has to fix, and the message names the ones that are known.
    pub(super) fn provider_for(
        profile: &Profile,
        client: Arc<dyn HttpClient>,
        key: Arc<dyn KeySource>,
    ) -> Result<TheProvider, Output> {
        match profile.provider.trim() {
            "anthropic" => Ok(TheProvider::Anthropic(AnthropicProvider::new(
                profile.clone(),
                client,
                key,
            ))),
            "openai" => Ok(TheProvider::OpenAi(OpenAiProvider::new(
                profile.clone(),
                client,
                key,
            ))),
            other => Err(Output::fault(
                format!(
                    "✗ {}\n  {}\n",
                    crate::i18n::t_with("cmd.ai.unknown-provider", &[("provider", other)]),
                    crate::i18n::t("cmd.ai.providers-hint")
                ),
                EXIT_CONFIG,
            )),
        }
    }

    /// The message of a fault of the provider — and the **kind** of it.
    ///
    /// The exit code is chosen from the **kind** and never from the English of
    /// the message: a transport failure is a connection that was not
    /// established, a refusal of the key is an authentication failure, and an
    /// endpoint that answered with something unusable **did not answer**.
    pub(super) fn provider_fault(e: &ProviderError) -> Output {
        let code = match e {
            // The endpoint may not carry the key: the profile is wrong.
            ProviderError::EndpointRefused { .. } => EXIT_CONFIG,
            // The profile names a key and there is none: the configuration.
            ProviderError::NoKey => EXIT_CONFIG,
            // No connection: DNS, a timeout, a refused port.
            ProviderError::Transport(_) => EXIT_CONNECT,
            // The key was refused.
            ProviderError::Status { status, .. } if *status == 401 || *status == 403 => EXIT_AUTH,
            // The endpoint answered with something this program cannot use.
            ProviderError::Status { .. } => EXIT_NO_ANSWER,
            ProviderError::Malformed { .. }
            | ProviderError::MalformedStream { .. }
            | ProviderError::StreamError { .. } => EXIT_NO_ANSWER,
        };
        Output::fault(
            format!(
                "✗ {}\n",
                crate::i18n::fault_sentence(e.sentence(), &e.to_string())
            ),
            code,
        )
    }

    /// `emt ai test` — the profile, the model, the key and the endpoint.
    ///
    /// The **ping** is one small completion: it is the only request that
    /// proves the endpoint answers, and it is the one the provider makes.
    pub fn test(
        ctx: &Ctx,
        ai_profile: Option<String>,
        ai: &AiSettings,
        client: Arc<dyn HttpClient>,
        store: &AiStore,
    ) -> Output {
        let (name, profile) = match the_profile(ai_profile, ai) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let key = match the_key(store, &profile) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let provider = match provider_for(&profile, client, key.source.clone()) {
            Ok(provider) => provider,
            Err(out) => return out,
        };
        let facts = Facts {
            profile: name,
            provider: provider.name().to_string(),
            model: profile.model.clone(),
            endpoint: provider.base(&profile),
            presence: key.presence,
            has_key: key.has_key,
        };

        let answered = match provider.ping() {
            Ok(answer) => Some(answer.model),
            // No key: the AI is off, **nothing was sent**, and the program
            // asked for nothing.
            Err(ProviderError::NoKey) => None,
            Err(e) => return provider_fault(&e),
        };

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "profile": facts.profile,
                        "provider": facts.provider,
                        "model": facts.model,
                        "endpoint": facts.endpoint,
                        "local": profile.is_local(),
                        "has_key": facts.has_key,
                        "answered": answered.is_some(),
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        let mut text = facts.lines();
        match answered {
            Some(model) if model.trim().is_empty() => {
                text.push_str(&format!("{}\n", crate::i18n::t("cmd.ai.test.answered")));
            }
            Some(model) => {
                text.push_str(&format!(
                    "{}\n",
                    crate::i18n::t_with("cmd.ai.test.answered-model", &[("model", model.as_str())])
                ));
            }
            None => {
                text.push_str(&format!("{}\n", crate::i18n::t("cmd.ai.test.not-asked")));
            }
        }
        Output::data(text, EXIT_OK)
    }

    /// `emt ai models` — the models the endpoint lists.
    pub fn models(
        ctx: &Ctx,
        ai_profile: Option<String>,
        ai: &AiSettings,
        client: Arc<dyn HttpClient>,
        store: &AiStore,
    ) -> Output {
        let (name, profile) = match the_profile(ai_profile, ai) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let key = match the_key(store, &profile) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let provider = match provider_for(&profile, client, key.source.clone()) {
            Ok(provider) => provider,
            Err(out) => return out,
        };
        let facts = Facts {
            profile: name,
            provider: provider.name().to_string(),
            model: profile.model.clone(),
            endpoint: provider.base(&profile),
            presence: key.presence,
            has_key: key.has_key,
        };

        // The **listing**: the endpoint's own, or the model the profile names.
        let (models, source) = match provider.listed() {
            Ok(listed) => listed,
            // No key: nothing was sent and nothing was asked for.
            Err(ProviderError::NoKey) => (Vec::new(), "none"),
            Err(e) => return provider_fault(&e),
        };

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "profile": facts.profile,
                        "provider": facts.provider,
                        "model": facts.model,
                        "endpoint": facts.endpoint,
                        "local": profile.is_local(),
                        "has_key": facts.has_key,
                        "models": models,
                        "source": source,
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        let mut text = facts.lines();
        match source {
            "endpoint" => {
                text.push_str(&format!(
                    "{}\n",
                    crate::i18n::t_with(
                        "cmd.ai.models.listing",
                        &[("count", &models.len().to_string())]
                    )
                ));
            }
            "profile" => {
                text.push_str(&format!(
                    "{}\n",
                    crate::i18n::t_with(
                        "cmd.ai.models.profile",
                        &[("count", &models.len().to_string())]
                    )
                ));
            }
            _ => {
                text.push_str(&format!("{}\n", crate::i18n::t("cmd.ai.models.not-asked")));
            }
        }
        for model in &models {
            text.push_str(&format!("  {model}\n"));
        }
        Output::data(text, EXIT_OK)
    }
}

/// The **actions** of the design, `ai audit` and `ai init`.
///
/// ## The prompt is not built here
///
/// The action's prompt is `emuterra_ai::Action::build_prompt` over a
/// `emuterra_ai::Context` — the **same** function the window's palette and
/// panel will call. This module only chooses where the text comes from (a
/// file, standard input, or the `command` argument) and prints the answer. A
/// prompt built here, word by word, would be a second prompt that could drift
/// away from the window's — and the parity test
/// `the_window_and_the_cli_build_the_same_prompt` reads the bytes of the
/// request this module sends.
///
/// ## The file or the pipe
///
/// The CLI has no live session: the text comes from `--file PATH`, from the
/// positional path, or from standard input (`-` or nothing). A file that
/// cannot be read is a **configuration** fault, the same code `paste-check`
/// gives it. `command`'s positional is the **request** itself; `--file` or `-`
/// reads the request from a file or a pipe.
///
/// ## Nothing is executed
///
/// The answer is printed.
#[cfg(feature = "ai")]
mod actions {
    use super::check;
    use super::*;
    use crate::{AiInput, EXIT_CONFIG, EXIT_OK, EXIT_USAGE};
    use emuterra_ai::action::command_changes_system;
    use emuterra_ai::provider::CompletionRequest;
    use emuterra_ai::{
        Action, AiSettings, AiStore, AuditListing, AuditWriter, Context, ContextLimits, HttpClient,
        ProviderError, Redactor, CHANGES_SYSTEM_NOTE, DEFAULT_AI_TOML,
    };
    use emuterra_session::settings::Settings;
    use emuterra_session::Paths;
    use std::io::Read as _;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    /// Where one action's text comes from.
    enum Source {
        /// A text action: a path (or `-`), `--file`, or standard input.
        Text(AiInput),
        /// *Make a command*: the request argument, `--file`, or standard input.
        Request {
            request: Option<String>,
            file: Option<PathBuf>,
            ai_profile: Option<String>,
        },
    }

    /// The command's whole answer for the actions.
    pub fn output(
        ctx: &Ctx,
        ai_action: AiAction,
        settings: &Settings,
        client: Arc<dyn HttpClient>,
        store: &AiStore,
    ) -> Output {
        // The **one** settings file the action reads: the profile's name, the
        // switch, the context limits and the redaction are keys of the same
        // file, and a second `AiSettings` handed in by a caller could disagree
        // with it (the seam of the tests passes the caller's own).
        let ai = AiSettings::from_settings(settings);
        // `Command`'s positional is a request and not a path; the other
        // four read the text from a file or a pipe.
        let (action, source) = match ai_action {
            AiAction::Explain(input) => (Action::ExplainLastCommand, Source::Text(input)),
            AiAction::Fix(input) => (Action::FixError, Source::Text(input)),
            AiAction::Translate(input) => (Action::Translate, Source::Text(input)),
            AiAction::Summarise(input) => (Action::Summarise, Source::Text(input)),
            AiAction::Command {
                request,
                file,
                ai_profile,
            } => (
                Action::MakeCommand,
                Source::Request {
                    request,
                    file,
                    ai_profile,
                },
            ),
            _ => {
                return Output::fault(
                    format!("✗ {}\n", crate::i18n::t("cmd.ai.not-a-prompt")),
                    EXIT_USAGE,
                )
            }
        };

        let (text, ai_profile) = match source.read() {
            Ok(found) => found,
            Err(out) => return out,
        };
        if text.trim().is_empty() {
            return Output::fault(
                format!(
                    "✗ {}\n  {}\n",
                    crate::i18n::t("cmd.ai.no-text"),
                    crate::i18n::t("cmd.ai.no-text-hint")
                ),
                EXIT_USAGE,
            );
        }

        // **The AI's switch**: a person who turned the AI off gets no call,
        // whatever the profile file says.
        if !ai.enabled {
            return Output::fault(
                format!("✗ {}\n", crate::i18n::t("cmd.ai.disabled")),
                EXIT_CONFIG,
            );
        }

        let (profile_name, profile) = match check::the_profile(ai_profile, &ai) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let key = match check::the_key(store, &profile) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let provider = match check::provider_for(&profile, client, key.source.clone()) {
            Ok(provider) => provider,
            Err(out) => return out,
        };

        // **The redaction and the limits are the person's settings**, not
        // copies of a default: `ai.redact` masks the credentials before the
        // text leaves the machine, and the context is bounded by
        // `ai.context_lines_default` and `ai.context_max_bytes`.
        let text = Redactor::from_settings(settings).redact(&text);
        let limits = ContextLimits::from_settings(settings);
        let context = context_for(action, &text, &limits);
        let request = action.build_prompt(&context).as_completion_request();
        send(ctx, action, &profile_name, &provider, &request)
    }

    /// **The send half** — a request the caller built from a context and the
    /// action's own prompt.
    ///
    /// It is separate from the file reading so that a test can hand over the
    /// **same** `Context` the window builds and compare the bytes on the
    /// wire with `Action::build_prompt`'s own. It is `pub(super)` because
    /// the seam below is the only caller outside this module.
    fn send(
        ctx: &Ctx,
        action: Action,
        profile_name: &str,
        provider: &check::TheProvider,
        request: &CompletionRequest,
    ) -> Output {
        let answer = match provider.complete(request) {
            Ok(answer) => answer,
            Err(ProviderError::NoKey) => {
                return Output::fault(
                    format!(
                        "✗ {}\n  {}\n",
                        crate::i18n::t_with("cmd.ai.no-api-key", &[("profile", profile_name)]),
                        crate::i18n::t("cmd.ai.save-key-hint")
                    ),
                    EXIT_CONFIG,
                )
            }
            Err(e) => return check::provider_fault(&e),
        };

        let text = answer.text;
        // The mark is **the action's**: only *make a command* and *fix an
        // error* answer with a command, and prose is never checked for the
        // words of a shell command.
        let changes_system = action.produces_command() && command_changes_system(&text);
        let note = if changes_system {
            Some(CHANGES_SYSTEM_NOTE)
        } else {
            None
        };

        if ctx.json {
            let value = serde_json::json!({
                "action": action_name(action),
                "profile": profile_name,
                "model": answer.model,
                "answer": text,
                "changes_system": changes_system,
                "warning": note,
            });
            let mut out = Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                ),
                EXIT_OK,
            );
            // The sentence is a **message** and not data: a script reads the
            // boolean above, and a person reading the terminal sees the same
            // warning in both modes.
            if let Some(note) = note {
                out.stderr = format!("{note}\n");
            }
            return out;
        }

        let mut out = Output::data(with_newline(text), EXIT_OK);
        if let Some(note) = note {
            out.stderr = format!("{note}\n");
        }
        out
    }

    /// The question asked when the person gives none.
    fn vision_default_prompt() -> String {
        crate::i18n::t("cmd.ai.vision-default-prompt")
    }

    /// `emt ai vision --image PATH [PROMPT]` — an image **file** goes to
    /// the model.
    ///
    /// The file is read and bounded **before** the AI's switch, the profile or
    /// the key is touched: a refused file needs none of them, and nothing is
    /// sent.
    pub fn vision(
        ctx: &Ctx,
        image: &Path,
        prompt: Option<String>,
        ai_profile: Option<String>,
        settings: &Settings,
        client: Arc<dyn HttpClient>,
        store: &AiStore,
    ) -> Output {
        let limits = emuterra_ai::VisionLimits::from_settings(settings);
        let block = match emuterra_ai::read_image(image, &limits) {
            Ok(block) => block,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_USAGE),
        };
        let ai = AiSettings::from_settings(settings);
        if !ai.enabled {
            return Output::fault(
                format!("✗ {}\n", crate::i18n::t("cmd.ai.disabled")),
                EXIT_CONFIG,
            );
        }
        let (profile_name, profile) = match check::the_profile(ai_profile, &ai) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let key = match check::the_key(store, &profile) {
            Ok(found) => found,
            Err(out) => return out,
        };
        let provider = match check::provider_for(&profile, client, key.source.clone()) {
            Ok(provider) => provider,
            Err(out) => return out,
        };
        let prompt = prompt
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(vision_default_prompt);
        let mut request = CompletionRequest::new(prompt);
        request.images.push(block);
        let answer = match provider.complete(&request) {
            Ok(answer) => answer,
            Err(ProviderError::NoKey) => {
                return Output::fault(
                    format!(
                        "✗ {}\n  {}\n",
                        crate::i18n::t_with("cmd.ai.no-api-key", &[("profile", &profile_name)]),
                        crate::i18n::t("cmd.ai.save-key-hint")
                    ),
                    EXIT_CONFIG,
                )
            }
            Err(e) => return check::provider_fault(&e),
        };
        if ctx.json {
            let value = serde_json::json!({
                "action": "vision",
                "profile": profile_name,
                "model": answer.model,
                "answer": answer.text,
            });
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                ),
                EXIT_OK,
            );
        }
        Output::data(with_newline(answer.text), EXIT_OK)
    }

    /// The context one action is asked about.
    ///
    /// *Make a command*'s request is the person's own text, and the context
    /// carries it as the **selection** block — the block kind whose text is
    /// the person's own words. Every other action carries the file's lines as
    /// the **output** block, which is what `emt ai explain` reads: a
    /// captured command's output.
    ///
    /// The function is **the same** for the window and the CLI in the sense
    /// that matters: both hand the resulting `Context` to
    /// `Action::build_prompt`, so the prompt is built once and not twice.
    fn context_for(action: Action, text: &str, limits: &ContextLimits) -> Context {
        match action {
            Action::MakeCommand => Context::build(&[], Some(text), None, None, limits),
            _ => {
                let lines: Vec<String> = text.lines().map(str::to_string).collect();
                Context::build(&lines, None, None, None, limits)
            }
        }
    }

    /// The name of an action in the JSON and in the command's own words.
    fn action_name(action: Action) -> &'static str {
        match action {
            Action::ExplainLastCommand => "explain",
            Action::MakeCommand => "command",
            Action::FixError => "fix",
            Action::Translate => "translate",
            Action::Summarise => "summarise",
            other => other.label(),
        }
    }

    /// The text with exactly one trailing newline, so that a pipe gets a whole
    /// line and a text that already ended in one does not get a second.
    fn with_newline(text: String) -> String {
        if text.ends_with('\n') {
            text
        } else {
            let mut text = text;
            text.push('\n');
            text
        }
    }

    impl Source {
        /// The text and the AI profile's name, or the fault a person reads.
        fn read(&self) -> Result<(String, Option<String>), Output> {
            match self {
                Source::Text(input) => {
                    if input.path.is_some() && input.file.is_some() {
                        return Err(usage(&crate::i18n::t("cmd.ai.file-or-argument")));
                    }
                    let text = read_one(input.path.as_deref(), input.file.as_deref())?;
                    Ok((text, input.ai_profile.clone()))
                }
                Source::Request {
                    request,
                    file,
                    ai_profile,
                } => {
                    if request.is_some() && file.is_some() {
                        return Err(usage(&crate::i18n::t("cmd.ai.request-or-argument")));
                    }
                    let text = match (request.as_deref(), file.as_deref()) {
                        // The request itself is the text, unless it is `-`,
                        // which is the standard input's own name.
                        (Some(request), None) if request != "-" => request.to_string(),
                        (request, file) => read_one(request, file)?,
                    };
                    Ok((text, ai_profile.clone()))
                }
            }
        }
    }

    /// A path, `-`, or nothing, read as one text.
    ///
    /// `path` is the positional argument and `file` the flag; both may name
    /// `-`. The two are never both set (the caller refuses that first).
    fn read_one(path: Option<&str>, file: Option<&Path>) -> Result<String, Output> {
        let named = match (file, path) {
            (Some(file), _) => Some(file),
            (None, Some("-")) | (None, None) => None,
            (None, Some(path)) => Some(Path::new(path)),
        };
        match named {
            Some(path) if path != Path::new("-") => std::fs::read_to_string(path).map_err(|e| {
                Output::fault(
                    format!(
                        "✗ {}\n",
                        crate::i18n::t_with(
                            "cmd.ai.cannot-read",
                            &[
                                ("path", &path.display().to_string()),
                                ("error", &e.to_string()),
                            ],
                        )
                    ),
                    EXIT_CONFIG,
                )
            }),
            _ => {
                let mut text = String::new();
                std::io::stdin().read_to_string(&mut text).map_err(|e| {
                    Output::fault(
                        format!(
                            "✗ {}\n",
                            crate::i18n::t_with(
                                "cmd.ai.cannot-read-stdin",
                                &[("error", &e.to_string())]
                            )
                        ),
                        EXIT_CONFIG,
                    )
                })?;
                Ok(text)
            }
        }
    }

    /// A usage fault with the module's sentence's shape.
    fn usage(message: &str) -> Output {
        Output::fault(format!("✗ {message}\n"), EXIT_USAGE)
    }

    /// `emt ai audit` — the decisions of the audit log and **nothing
    /// else**.
    ///
    /// `emt ai check-command` — the verdict of the command rules on a
    /// text, from the person's own `ai.mcp.rules.*` lists. Nothing is run.
    pub fn check_command(ctx: &Ctx, sql: bool, script: Option<String>, text: &str) -> Output {
        use emuterra_ai::command_rules::{classify_bytes, classify_with, Kind, RuleSet, Uploads};
        let settings = match ctx.settings() {
            Ok(settings) => settings,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };
        let rules = RuleSet::from_settings(&settings);
        let kind = if sql {
            Kind::Sql
        } else if let Some(ext) = &script {
            Kind::of_extension(ext)
        } else {
            Kind::Shell
        };
        let verdict = if let Some(path) = text.strip_prefix('@') {
            match std::fs::read(path) {
                Ok(bytes) => classify_bytes(&bytes, &kind, &rules),
                Err(e) => {
                    return Output::fault(
                        format!(
                            "✗ {}\n",
                            crate::i18n::t_with(
                                "cmd.ai.check-command-unreadable",
                                &[("path", path), ("error", &e.to_string())],
                            )
                        ),
                        crate::EXIT_USAGE,
                    )
                }
            }
        } else {
            classify_with(text, &kind, &rules, &Uploads::default())
        };
        if ctx.json {
            let value = serde_json::json!({
                "verdict": verdict.word(),
                "rule": verdict.rule(),
            });
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                ),
                EXIT_OK,
            );
        }
        Output::data(format!("{}\n", verdict.describe()), EXIT_OK)
    }

    pub fn audit(ctx: &Ctx) -> Output {
        let settings = match ctx.settings() {
            Ok(settings) => settings,
            Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_CONFIG),
        };
        let path = Paths::resolve().ai_audit_file(&settings);
        let listing = AuditWriter::from_settings(path.clone(), &settings).listing();

        if ctx.json {
            let (state, unreadable) = match &listing {
                AuditListing::Off => ("off", 0),
                AuditListing::Missing => ("missing", 0),
                AuditListing::Records { unreadable, .. } => ("records", *unreadable),
                AuditListing::Unreadable { .. } => ("unreadable", 0),
            };
            let mut value = serde_json::json!({
                "path": path.display().to_string(),
                "state": state,
                "decisions": listing.records(),
                "unreadable": unreadable,
            });
            if let AuditListing::Unreadable { reason } = &listing {
                value["reason"] = serde_json::json!(reason);
            }
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                ),
                EXIT_OK,
            );
        }

        let mut text = format!("{}\n", listing.sentence());
        if let AuditListing::Records { records, .. } = &listing {
            if !records.is_empty() {
                text.push('\n');
                for record in records {
                    text.push_str(&format!(
                        "{}  {}  {}  {}  {}\n",
                        record.time, record.decision, record.profile, record.tool, record.summary
                    ));
                }
            }
        }
        let code = if matches!(listing, AuditListing::Unreadable { .. }) {
            EXIT_CONFIG
        } else {
            EXIT_OK
        };
        Output::data(text, code)
    }

    /// A file that is already there is **not** replaced: `ai.toml` is the
    /// person's own file, and a command that overwrote it would destroy the
    /// profiles they wrote. The refusal is a **configuration** fault (exit
    /// `8`), the same code `vault init` gives an existing vault.
    pub fn init(ctx: &Ctx, file: Option<PathBuf>) -> Output {
        let path = match file {
            Some(path) => path,
            None => Paths::resolve().ai_file(),
        };
        if path.exists() {
            return Output::fault(
                format!(
                    "✗ {}\n  {}\n",
                    crate::i18n::t_with(
                        "cmd.ai.file-there",
                        &[("path", &path.display().to_string())]
                    ),
                    crate::i18n::t("cmd.ai.file-there-hint")
                ),
                EXIT_CONFIG,
            );
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    return Output::fault(
                        format!(
                            "✗ {}\n",
                            crate::i18n::t_with(
                                "cmd.ai.directory-failed",
                                &[
                                    ("path", &parent.display().to_string()),
                                    ("error", &e.to_string()),
                                ],
                            )
                        ),
                        EXIT_CONFIG,
                    );
                }
            }
        }
        if let Err(e) = emuterra_fsutil::write_atomic_detailed(&path, DEFAULT_AI_TOML.as_bytes()) {
            return Output::fault(
                format!(
                    "✗ {}\n",
                    crate::i18n::t_with("cmd.ai.profile-file-failed", &[("error", &e.to_string())])
                ),
                EXIT_CONFIG,
            );
        }

        if ctx.json {
            return Output::data(
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "written": path.display().to_string(),
                        "created": true,
                    }))
                    .unwrap_or_default()
                ),
                EXIT_OK,
            );
        }
        Output::data(
            format!(
                "✓ {}\n  {}\n",
                crate::i18n::t_with(
                    "cmd.ai.wrote-profile",
                    &[("path", &path.display().to_string())]
                ),
                crate::i18n::t("cmd.ai.store-key-hint")
            ),
            EXIT_OK,
        )
    }
}

/// The seams the tests reach.
#[cfg(feature = "ai")]
pub use ai::{output_with_store, output_with_store_reading};

/// The seam the **check** commands' tests reach.
///
/// The **client** and the **store** are the two things a test cannot
/// arrange: the client is the network and the store is the person's own
/// keyring. Everything else — the profile file, the settings, the provider —
/// is the product's own and is read the way the program reads it.
#[cfg(feature = "ai")]
pub fn output_with_client(
    ctx: &Ctx,
    action: AiAction,
    ai: &emuterra_ai::AiSettings,
    client: std::sync::Arc<dyn emuterra_ai::HttpClient>,
    store: &emuterra_ai::AiStore,
) -> Output {
    match action {
        AiAction::Test { ai_profile } => check::test(ctx, ai_profile, ai, client, store),
        AiAction::Models { ai_profile } => check::models(ctx, ai_profile, ai, client, store),
        // `actions::output` reads the text from the file, the pipe or the
        // `command` argument, and it is the **only** path those commands take
        // — the test seam and the program's own `ai::output` cannot diverge
        // here.
        action @ (AiAction::Explain(_)
        | AiAction::Fix(_)
        | AiAction::Command { .. }
        | AiAction::Translate(_)
        | AiAction::Summarise(_)) => {
            let settings = match ctx.settings() {
                Ok(settings) => settings,
                Err(e) => return Output::fault(format!("✗ {e}\n"), crate::EXIT_CONFIG),
            };
            actions::output(ctx, action, &settings, client, store)
        }
        AiAction::Vision {
            image,
            prompt,
            ai_profile,
        } => {
            let settings = match ctx.settings() {
                Ok(settings) => settings,
                Err(e) => return Output::fault(format!("✗ {e}\n"), crate::EXIT_CONFIG),
            };
            actions::vision(ctx, &image, prompt, ai_profile, &settings, client, store)
        }
        // The two disk commands read no key and no endpoint; the seam answers
        // them the same way the program does.
        AiAction::Audit => actions::audit(ctx),
        AiAction::Init { file } => actions::init(ctx, file),
        AiAction::CheckCommand { sql, script, text } => {
            actions::check_command(ctx, sql, script, &text)
        }
        // The key's own commands are answered by the other half of this file.
        AiAction::Key(_) => Output::fault(
            format!("✗ {}\n", crate::i18n::t("cmd.ai.not-built")),
            crate::EXIT_USAGE,
        ),
    }
}
