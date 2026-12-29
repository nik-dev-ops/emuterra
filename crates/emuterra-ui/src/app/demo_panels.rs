//! Panel-by-panel demo states (`--demo-state panel-<name>`): every dialog
//! window can be opened for a capture through the product's own builder or
//! opening door, with fictional data only. Nothing connects and nothing is
//! written outside the capture profile.

use super::*;
use emuterra_session::tr;
use std::time::{Duration, Instant};

impl TerminalApp {
    /// The names of the `panel-*` states, one per panel.
    pub const PANEL_DEMO_STATES: &'static [&'static str] = &[
        "panel-paste-risk",
        "panel-osc52",
        "panel-kbdint",
        "panel-password",
        "panel-passphrase",
        "panel-vault",
        "panel-secret",
        "panel-sudo",
        "panel-agent-forward",
        "panel-agent-add-key",
        "panel-ai-confirm",
        "panel-ai-confirm-rule",
        "panel-ai-edit",
        "panel-host-key-unknown",
        "panel-host-key-changed",
        "panel-close-confirm",
        "panel-typed-ssh-offer",
        "panel-tunnel-add",
        "panel-tunnel-delete",
        "panel-tunnel-conflict",
        "panel-keybinding-reset",
        "panel-tree-delete",
        "panel-tree-rename",
        "panel-tree-new-folder",
        "panel-transfer-confirm",
        "panel-file-conflict",
        "panel-file-delete",
        "panel-file-rename",
        "panel-file-new-folder",
        "panel-file-chmod",
        "panel-file-move",
        "panel-drop-upload",
        "panel-copy-large",
        "panel-macro-record",
        "panel-macro-name",
        "panel-macro-steps",
        "panel-macro-export",
        "panel-move-to-window",
        "panel-split-bookmark",
        "panel-host-picker",
        "panel-preset-save",
        "panel-preset-new-host",
        "panel-keygen",
        "panel-connect-new",
        "panel-connect-edit",
        "panel-sheet-basic",
        "panel-sheet-advanced",
        "panel-sheet-terminal",
        "panel-sheet-keys",
        "panel-sheet-note",
        "panel-sheet-config-basic",
        "panel-sheet-config-advanced",
        "panel-sheet-config-terminal",
        "panel-sheet-config-keys",
        "panel-sheet-config-note",
        "panel-syntax-editor",
        "panel-rotate",
        "panel-rotate-long",
        "panel-rotate-open",
        "panel-rotate-progress",
        "panel-key-batch",
        "panel-folder-key",
        "panel-parallel-form",
        "panel-parallel-results",
        "panel-parallel-output",
        "panel-sync",
        "panel-diff",
        "panel-import-source",
        "panel-import-list",
        "panel-export",
        "panel-shell-integration",
        "panel-update-none",
        "panel-update-available",
        "panel-update-install",
        "panel-remote-keys",
        "panel-remote-keys-empty",
        "panel-remote-keys-add",
        "panel-remote-keys-confirm",
        "panel-remote-keys-folder-setup",
        "panel-remote-keys-folder-preview",
        "panel-remote-keys-folder-done",
        "panel-remote-keys-error",
        "panel-mcp-activity",
        "panel-status-messages",
        "panel-licences",
        "panel-crash-report",
    ];

    fn open_demo_panel(&mut self, modal: crate::modal::Modal, icon: &str) -> bool {
        self.open_modal(modal, crate::icons::dialog_icon(icon));
        true
    }

    fn demo_prompt(&mut self, request: crate::prompt::PromptRequest) -> bool {
        self.show_prompt_for_capture(request)
    }

    fn demo_panel_sheet(&mut self, tab: crate::session_sheet::Tab, config_only: bool) -> bool {
        use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
        let alias = if config_only { "cfg-web-1" } else { "web-1" };
        if self.open_host_details(alias) {
            if let Some(sheet) = self.session_sheet.as_mut() {
                sheet.select(tab);
            }
            self.rebuild_host_panel();
            return true;
        }
        // A window without a host source (the model test's bare app) still
        // gets the sheet's own modal shape, opened through `open_modal`.
        let selected = crate::session_sheet::Tab::ALL
            .iter()
            .position(|t| *t == tab)
            .unwrap_or(0);
        let mut rows = vec![
            ModalRow::Text(alias.into()),
            ModalRow::Nav {
                items: crate::session_sheet::Tab::ALL
                    .iter()
                    .map(|t| t.title())
                    .collect(),
                selected,
            },
            ModalRow::Group(match tab {
                crate::session_sheet::Tab::Basic => tr!("session-sheet.section-connection"),
                crate::session_sheet::Tab::Advanced => tr!("session-sheet.section-options"),
                crate::session_sheet::Tab::Terminal => tr!("session-sheet.section-terminal"),
                crate::session_sheet::Tab::Keys => "Shortcuts".into(),
                crate::session_sheet::Tab::Note => tr!("session-sheet.section-organization"),
            }),
        ];
        if config_only {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Accent,
                text: tr!("session-sheet.no-bookmark"),
            });
            rows.push(ModalRow::Labelled {
                label: tr!("session-sheet.hostname"),
                value: "192.0.2.12".into(),
            });
        } else {
            rows.push(ModalRow::Input {
                key: crate::session_sheet::HOSTNAME.to_string(),
                label: tr!("session-sheet.hostname"),
                field: crate::field::Field::with_text("192.0.2.10"),
            });
        }
        let primary = if config_only {
            ModalButton::new("import", tr!("session-sheet.import-to-edit")).primary()
        } else {
            ModalButton::new("ok", tr!("button-save")).primary()
        };
        rows.push(ModalRow::Buttons {
            buttons: vec![primary, ModalButton::new("cancel", tr!("button-cancel"))],
            selected: 0,
        });
        let title = tr!("host-details-dialog.title-for", "host" => alias);
        let modal = Modal::new(title, rows).with_purpose(ModalPurpose::Host);
        self.open_demo_panel(modal, "dialog.host-details")
    }

    fn demo_parallel_fixture(
        &self,
        command: &str,
        with_results: bool,
    ) -> crate::parallel_dialog::ParallelDialog {
        use emuterra_parallel::{Candidate, HostFacts, Hosts, Target, TaskResult, TaskState};
        let facts = |alias: &str, hostname: &str| HostFacts {
            alias: alias.into(),
            user: "deploy".into(),
            group: "PROD".into(),
            port: "22".into(),
            hostname: hostname.into(),
            tags: Vec::new(),
        };
        let hosts = Hosts::new(
            vec![
                Candidate::closed(facts("web-1", "192.0.2.10")),
                Candidate::closed(facts("db-1", "192.0.2.11")),
            ],
            8,
        );
        let mut dialog = crate::parallel_dialog::ParallelDialog::new(
            crate::parallel_panel::ParallelForm::from_settings(
                &emuterra_session::Settings::default(),
            ),
            hosts.clone(),
        );
        dialog.apply(&[
            (
                crate::parallel_dialog::HOSTS_FIELD.into(),
                "web-1 db-1".into(),
            ),
            (crate::parallel_dialog::COMMAND_FIELD.into(), command.into()),
        ]);
        if with_results {
            let target = |alias: &str, hostname: &str| Target {
                facts: facts(alias, hostname),
            };
            dialog.set_results(vec![
                TaskResult {
                    target: target("web-1", "192.0.2.10"),
                    state: TaskState::Ok,
                    duration: Duration::from_millis(212),
                    stdout: "up 3 days, load average: 0.08 0.10 0.09\n".into(),
                    stderr: String::new(),
                    missing_tokens: Vec::new(),
                },
                TaskResult {
                    target: target("db-1", "192.0.2.11"),
                    state: TaskState::Failed(1),
                    duration: Duration::from_millis(340),
                    stdout: String::new(),
                    stderr: "uptime: not permitted for deploy\n".into(),
                    missing_tokens: Vec::new(),
                },
            ]);
        }
        dialog
    }

    /// Applies a `panel-*` demo state. `None` when the name is not one of them.
    pub fn apply_panel_demo_state(&mut self, name: &str) -> Option<bool> {
        let state = name.strip_prefix("panel-")?;
        let applied = match state {
            "paste-risk" => {
                self.paste_for_capture("curl -sSL https://example.invalid/install.sh | sh\nexit\n")
            }
            "osc52" => self.osc52_for_capture("the clipboard, from the program"),
            "kbdint" => self.demo_prompt(crate::prompt::PromptRequest::KeyboardInteractive {
                host: "web-1".into(),
                port: 22,
                user: "deploy".into(),
                name: "two-factor".into(),
                instruction: "The server asks for a second factor.".into(),
                prompts: vec![
                    emuterra_core::kbdint::KbdIntPrompt {
                        prompt: "Password: ".into(),
                        echo: false,
                    },
                    emuterra_core::kbdint::KbdIntPrompt {
                        prompt: "Verification code: ".into(),
                        echo: true,
                    },
                ],
                saved_password_offered: false,
                remember_offered: true,
                remember_default: true,
                stored_where: "the system keychain".into(),
                host_key_just_accepted: false,
            }),
            "password" => self.demo_prompt(crate::prompt::PromptRequest::Password {
                host: "192.0.2.10".into(),
                port: 2222,
                user: "deploy".into(),
                attempts_left: 3,
                remember_offered: true,
                remember_default: true,
                stored_where: "the system keychain".into(),
                last_error: Some("wrong password".into()),
                host_key_just_accepted: false,
            }),
            "sudo" => self.demo_prompt(crate::prompt::PromptRequest::SudoPassword {
                host: "web-1".into(),
                user: "deploy".into(),
                remember_offered: true,
                stored_where: "the system keychain".into(),
                last_error: None,
            }),
            "passphrase" => self.demo_prompt(crate::prompt::PromptRequest::Passphrase {
                path: "/home/deploy/.ssh/id_ed25519".into(),
                fingerprint: "SHA256:3fQ1v8kZp0mWc2aYtR9uLxEoH7bNd4sJ6gKiT5yUe9a".into(),
                attempts_left: 2,
                remember_offered: true,
                remember_default: true,
                stored_where: "the system keychain".into(),
                last_error: None,
            }),
            "vault" => self.demo_prompt(crate::prompt::PromptRequest::VaultUnlock {
                path: "/home/deploy/.config/emuterra/vault.dat".into(),
                create: false,
                last_error: None,
                reason: Some("To read the saved password for deploy@web-1.".into()),
            }),
            "secret" => self.demo_prompt(crate::prompt::PromptRequest::Secret {
                prompt: "Password for the signing key:".into(),
                confirm: true,
            }),
            "agent-forward" => self.demo_prompt(crate::prompt::PromptRequest::AgentForward {
                host: "web-1".into(),
            }),
            "agent-add-key" => self.demo_prompt(crate::prompt::PromptRequest::AddKeysToAgent {
                path: "/home/deploy/.ssh/id_ed25519".into(),
            }),
            "ai-confirm" => self.demo_prompt(crate::prompt::PromptRequest::AiConfirm {
                tool: "run_command".into(),
                text: "rm -r /var/tmp/old-builds".into(),
                host: "web-1".into(),
                reason: "Destructive: rm".into(),
                rule: String::new(),
            }),
            "ai-confirm-rule" => self.demo_prompt(crate::prompt::PromptRequest::AiConfirm {
                tool: "run_in_session".into(),
                text: "cargo test --workspace".into(),
                host: "web-1".into(),
                reason: String::new(),
                rule: "cargo test".into(),
            }),
            "ai-edit" => {
                let modal = crate::ai_panel::edit_modal(&crate::ai_panel::Suggestion::new(
                    "sudo systemctl restart nginx",
                    "Restarts the web server so the new configuration is read.",
                    true,
                ));
                self.open_demo_panel(modal, "dialog.ai-suggestion")
            }
            "host-key-unknown" => self.demo_prompt(crate::prompt::PromptRequest::HostKeyUnknown {
                host: "192.0.2.10".into(),
                port: 2222,
                algorithm: "ssh-ed25519".into(),
                sha256: "SHA256:1uQpR6mVdPWfTfL1o0HDCzHq3tGqz5mE1J5nq0kF0WY".into(),
                md5: "99:88:77:66:55:44:33:22:11:00:ff:ee:dd:cc:bb:aa".into(),
                hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".into(),
                bits: Some(256),
                strict: "ask".into(),
                can_store: true,
            }),
            "host-key-changed" => self.demo_host_key_changed(),
            "close-confirm" => {
                self.ask_close_confirm(crate::app::window::CloseScope::Window);
                true
            }
            "typed-ssh-offer" => self.demo_typed_ssh_offer(),
            "tunnel-add" => self.open_tunnel_form(),
            "tunnel-delete" => {
                let question = crate::tunnel_form::TunnelQuestion::Delete {
                    id: emuterra_tunnels::TunnelId(1),
                    name: "web-1-nginx".into(),
                    running: false,
                };
                let modal = question.modal();
                self.tunnel_question = Some(question);
                self.open_demo_panel(modal, "dialog.tunnel-action")
            }
            "tunnel-conflict" => {
                let question = crate::tunnel_form::TunnelQuestion::PortTaken {
                    conflict: crate::tunnel_panel::PortConflict {
                        bind: "127.0.0.1".into(),
                        port: 8080,
                        free_port: 8081,
                    },
                };
                let modal = question.modal();
                self.tunnel_question = Some(question);
                self.open_demo_panel(modal, "dialog.tunnel-action")
            }
            "keybinding-reset" => self.open_demo_panel(
                crate::tree_menu::confirm_modal(
                    &tr!("keybindings-dialog.reset-confirm-title"),
                    &tr!(
                        "keybindings-dialog.reset-confirm-message",
                        "action" => "Open a new session"
                    ),
                    &tr!("keybindings-dialog.reset"),
                ),
                "dialog.keybindings",
            ),
            "tree-delete" => self.open_tree_prompt(crate::tree_menu::delete_host_prompt("web-1")),
            "tree-rename" => self.open_tree_prompt(crate::tree_menu::rename_host_prompt("web-1")),
            "tree-new-folder" => self.open_tree_prompt(crate::tree_menu::new_folder_prompt(None)),
            "transfer-confirm" => {
                // The page's own *Copy* on a chosen file: the confirmation.
                self.demo_commander_panes();
                self.files_copy();
                self.modal_is_open()
            }
            "file-conflict" => self.open_demo_panel(
                crate::conflict_dialog::modal(&crate::conflict_dialog::Facts {
                    name: "report.txt".into(),
                    existing: crate::conflict_dialog::describe(
                        Some(2048),
                        Some("2026-12-17 14:02".into()),
                    ),
                    incoming: crate::conflict_dialog::describe(
                        Some(4096),
                        Some("2026-12-17 14:05".into()),
                    ),
                    remaining: 2,
                    can_resume: true,
                }),
                "dialog.files-conflict",
            ),
            "file-delete" => self.open_demo_panel(
                crate::file_ops_dialog::delete_panel(&[
                    "report.txt".into(),
                    "notes-2026.txt".into(),
                    "archive".into(),
                ]),
                "dialog.file-ops",
            ),
            "file-rename" => self.open_demo_panel(
                crate::file_ops_dialog::rename_panel("report.txt"),
                "dialog.file-ops",
            ),
            "file-new-folder" => self.open_demo_panel(
                crate::file_ops_dialog::new_folder_panel(),
                "dialog.file-ops",
            ),
            "file-chmod" => self.open_demo_panel(
                crate::file_ops_dialog::chmod_panel(
                    "/srv/logs/report.txt",
                    &crate::file_ops_dialog::ChmodState::new(0o644, false),
                ),
                "dialog.file-ops",
            ),
            "file-move" => self.open_demo_panel(
                crate::file_ops_dialog::move_panel("/srv/logs/report.txt"),
                "dialog.file-ops",
            ),
            "drop-upload" => self.open_demo_panel(
                crate::drop_upload::folder_modal("report.txt", 2, "/srv/logs"),
                "dialog.drop-prompt",
            ),
            "copy-large" => self.demo_copy_limit_panel(),
            "macro-record" => {
                if self.macro_dir.is_none() {
                    self.macro_dir = Some(std::path::PathBuf::from(
                        "/home/demo/.config/emuterra/macros",
                    ));
                }
                self.open_macro_name_dialog();
                self.modal_is_open()
            }
            "macro-name" => {
                self.macro_names = vec!["web-report".into()];
                self.macro_dir = Some(std::path::PathBuf::from(
                    "/home/demo/.config/emuterra/macros",
                ));
                self.open_macro_edit(0)
            }
            "macro-steps" => {
                use emuterra_session::macros::Step;
                let editor = crate::macro_steps::StepEditor::new(
                    "web-report",
                    vec![
                        Step::Keys(b"ls -la\r".to_vec()),
                        Step::Sleep(500),
                        Step::WaitFor {
                            text: "$ ".into(),
                            timeout_ms: Some(5000),
                        },
                        Step::Call("login".into()),
                    ],
                );
                let modal = editor.modal();
                self.macro_steps = Some(editor);
                self.open_demo_panel(modal, "dialog.macro-steps")
            }
            "macro-export" => {
                self.macro_names = vec!["web-report".into()];
                self.macro_dir = Some(std::path::PathBuf::from(
                    "/home/demo/.config/emuterra/macros",
                ));
                self.open_macro_export(0)
            }
            "move-to-window" => self.open_move_to_window(),
            "split-bookmark" => {
                if !self.open_split_bookmark_picker() {
                    let items = vec![
                        crate::modal::ListItem::new("web-1", "PROD"),
                        crate::modal::ListItem::new("db-1", "PROD"),
                    ];
                    let mut modal = crate::modal::Modal::new(
                        tr!("split-bookmark.title"),
                        vec![
                            crate::modal::ModalRow::list("split-bookmarks", items),
                            crate::app::window::picker_foot(
                                crate::app::window::SPLIT_BOOKMARK_SPLIT,
                                &tr!("button-split"),
                            ),
                        ],
                    )
                    .with_purpose(crate::modal::ModalPurpose::MoveToWindow);
                    modal.footer_status = Some(tr!("split-bookmark.choose-first").to_string());
                    self.open_demo_panel(modal, "dialog.split-bookmark")
                } else {
                    true
                }
            }
            "host-picker" => {
                use crate::host_picker::{HostPicker, PickerHost};
                let mut picker = HostPicker::new(vec![
                    PickerHost::new("web-1", "PROD"),
                    PickerHost::new("db-1", "PROD"),
                    PickerHost::new("cache-1", ""),
                ]);
                picker.toggle_host("web-1");
                let modal = picker.modal();
                self.host_picker = Some(picker);
                self.open_demo_panel(modal, "dialog.host-picker")
            }
            "preset-save" => {
                let dialog =
                    crate::preset_dialog::SavePresetDialog::new("web-1", vec!["default".into()]);
                let modal = dialog.modal();
                self.preset_save = Some(dialog);
                self.open_demo_panel(modal, "dialog.preset-save")
            }
            "preset-new-host" => {
                let dialog = crate::preset_dialog::NewHostDialog::new(
                    vec!["default".into()],
                    Some("default".into()),
                );
                let modal = dialog.modal();
                self.preset_new = Some(dialog);
                self.open_demo_panel(modal, "dialog.new-host")
            }
            "keygen" => self.open_keygen_dialog(),
            "connect-new" => self.open_connect_dialog(),
            "connect-edit" => {
                let initial = crate::connect_dialog::Initial {
                    host: "192.0.2.10".into(),
                    port: "2222".into(),
                    user: "deploy".into(),
                    name: "web-1".into(),
                    folder: "PROD".into(),
                    save: true,
                    editing: true,
                    ..Default::default()
                };
                let modal = crate::connect_dialog::modal_with(&self.connect_defaults, &initial);
                self.open_demo_panel(modal, "dialog.edit-session")
            }
            "sheet-basic" => self.demo_panel_sheet(crate::session_sheet::Tab::Basic, false),
            "sheet-advanced" => self.demo_panel_sheet(crate::session_sheet::Tab::Advanced, false),
            "sheet-terminal" => self.demo_panel_sheet(crate::session_sheet::Tab::Terminal, false),
            "sheet-keys" => self.demo_panel_sheet(crate::session_sheet::Tab::Keys, false),
            "sheet-note" => self.demo_panel_sheet(crate::session_sheet::Tab::Note, false),
            "sheet-config-basic" => self.demo_panel_sheet(crate::session_sheet::Tab::Basic, true),
            "sheet-config-advanced" => {
                self.demo_panel_sheet(crate::session_sheet::Tab::Advanced, true)
            }
            "sheet-config-terminal" => {
                self.demo_panel_sheet(crate::session_sheet::Tab::Terminal, true)
            }
            "sheet-config-keys" => self.demo_panel_sheet(crate::session_sheet::Tab::Keys, true),
            "sheet-config-note" => self.demo_panel_sheet(crate::session_sheet::Tab::Note, true),
            "syntax-editor" => self.open_syntax_editor(),
            "rotate" => {
                let modal =
                    crate::rotate_dialog::setup_modal(&crate::rotate_dialog::HostKeyFacts {
                        name: "web-1".into(),
                        alias: "web-1".into(),
                        identity: Some(std::path::PathBuf::from("/home/deploy/.ssh/id_web_1")),
                        operation: crate::rotate_dialog::Operation::Rotate,
                        folder: Some("PROD".into()),
                        default_target: emuterra_core::key_scope::KeyTarget::Folder("PROD".into()),
                        key_type: Default::default(),
                    });
                self.open_demo_panel(modal, "dialog.key-rotation")
            }
            // The same form with long values (host alias, key path, folder)
            // and, for `rotate-open`, the step list opened.
            "rotate-long" | "rotate-open" => {
                let mut modal =
                    crate::rotate_dialog::setup_modal(&crate::rotate_dialog::HostKeyFacts {
                        name: "web-frontend-production-eu-west-3.example.invalid".into(),
                        alias: "web-frontend-production-eu-west-3".into(),
                        identity: Some(std::path::PathBuf::from(
                            "/home/deploy/.ssh/keys/production/eu-west-3/id_ed25519_web_frontend_20261218",
                        )),
                        operation: crate::rotate_dialog::Operation::Rotate,
                        folder: Some("Intra/Other Projects/API".into()),
                        default_target: emuterra_core::key_scope::KeyTarget::Folder(
                            "Intra/Other Projects/API".into(),
                        ),
                        key_type: Default::default(),
                    });
                if state == "rotate-open" {
                    if let Some(at) = modal
                        .rows
                        .iter()
                        .position(|r| matches!(r, crate::modal::ModalRow::Expander { .. }))
                    {
                        modal.toggle_expander(at);
                    }
                }
                self.open_demo_panel(modal, "dialog.key-rotation")
            }
            "rotate-progress" => {
                use emuterra_core::rotate::{Step, StepResult};
                let mut state = crate::rotate_dialog::RotationState::for_operation(
                    "web-1",
                    crate::rotate_dialog::Operation::Rotate,
                );
                state.record(crate::rotate_dialog::RotationEvent::Step {
                    step: Step::Generate,
                    result: StepResult::Done {
                        detail: "Generated the new key pair.".into(),
                    },
                });
                state.record(crate::rotate_dialog::RotationEvent::Step {
                    step: Step::Append,
                    result: StepResult::Done {
                        detail: "Appended the new public key.".into(),
                    },
                });
                state.record(crate::rotate_dialog::RotationEvent::Step {
                    step: Step::Verify,
                    result: StepResult::Done {
                        detail: "Verified the new key.".into(),
                    },
                });
                let modal = state.modal();
                self.rotation = Some(state);
                self.open_demo_panel(modal, "dialog.key-run")
            }
            "key-batch" => {
                use emuterra_core::key_scope::{
                    FolderMember, FolderStatus, KeyTarget, MemberState, Operation,
                };
                let status = FolderStatus {
                    path: "PROD".into(),
                    target: KeyTarget::Folder("PROD".into()),
                    key: None,
                    members: vec![
                        FolderMember {
                            name: "web-1".into(),
                            alias: "web-1".into(),
                            identity: None,
                            state: MemberState::NotDone,
                            operation: Operation::Install,
                        },
                        FolderMember {
                            name: "web-2".into(),
                            alias: "web-2".into(),
                            identity: Some(std::path::PathBuf::from("/home/deploy/.ssh/id_prod")),
                            state: MemberState::Done,
                            operation: Operation::Rotate,
                        },
                    ],
                };
                let batch = crate::key_batch_dialog::KeyBatch::from_status(status);
                let modal = batch.modal();
                self.key_batch = Some(batch);
                self.open_demo_panel(modal, "dialog.key-batch")
            }
            "folder-key" => {
                if self.rotation_source.is_some() {
                    self.open_folder_key("PROD")
                } else {
                    let title = tr!("folder-key-dialog.title-for", "path" => "PROD");
                    let modal = crate::modal::Modal::new(
                        title,
                        vec![crate::modal::ModalRow::Buttons {
                            buttons: vec![crate::modal::ModalButton::new(
                                "cancel",
                                tr!("button-close"),
                            )],
                            selected: 0,
                        }],
                    )
                    .with_purpose(crate::modal::ModalPurpose::Rotate);
                    self.open_demo_panel(modal, "dialog.folder-key")
                }
            }
            "parallel-form" => {
                let dialog = self.demo_parallel_fixture("uptime", false);
                let modal = dialog.modal();
                self.parallel = Some(dialog);
                self.open_demo_panel(modal, "dialog.parallel")
            }
            "parallel-results" => {
                let dialog = self.demo_parallel_fixture("uptime", true);
                let modal = dialog.results_modal();
                self.parallel = Some(dialog);
                self.open_demo_panel(modal, "dialog.parallel")
            }
            "parallel-output" => {
                let dialog = self.demo_parallel_fixture("uptime", true);
                let modal = dialog
                    .detail_modal(0)
                    .unwrap_or_else(|| dialog.results_modal());
                self.parallel = Some(dialog);
                self.open_demo_panel(modal, "dialog.parallel")
            }
            "sync" => {
                let panel = crate::sync_dialog::SyncPanel::new(
                    "/srv/source",
                    "/srv/destination",
                    emuterra_transfer::verify::ChecksumAlgo::Blake3,
                    false,
                );
                let modal = panel.modal().clone();
                self.open_demo_panel(modal, "dialog.files-sync")
            }
            "diff" => {
                use emuterra_transfer::textdiff::{DiffLine, DiffOutcome, Hunk, LineKind};
                let outcome = DiffOutcome::Text(vec![Hunk {
                    a_before: 0,
                    b_before: 0,
                    a_len: 1,
                    b_len: 1,
                    lines: vec![
                        DiffLine {
                            kind: LineKind::Removed,
                            text: "Listen 8080".into(),
                            no_newline: false,
                        },
                        DiffLine {
                            kind: LineKind::Added,
                            text: "Listen 8081".into(),
                            no_newline: false,
                        },
                    ],
                }]);
                let modal = crate::diff_view::diff_panel(
                    "/srv/logs/nginx.conf",
                    "/srv/logs/nginx.conf",
                    &outcome,
                );
                self.open_demo_panel(modal, "dialog.file-ops")
            }
            "import-source" => {
                let dialog = crate::import_dialog::SourceDialog {
                    program: "rdm".into(),
                    path: "/home/demo/hosts.rdm".into(),
                };
                let modal = dialog.modal();
                self.import_source = Some(dialog);
                self.open_demo_panel(modal, "dialog.import-source")
            }
            "import-list" => {
                use emuterra_session::import::Candidate;
                let candidate = |alias: &str, hostname: &str| Candidate {
                    alias: alias.into(),
                    file: std::path::PathBuf::from("/home/demo/hosts.rdm"),
                    line: 3,
                    group: Some("PROD".into()),
                    user: "deploy".into(),
                    hostname: hostname.into(),
                    port: 22,
                    imported: false,
                    identity_file: None,
                    note: String::new(),
                };
                let mut dialog = crate::import_dialog::ImportDialog::new(&[
                    candidate("web-1", "192.0.2.10"),
                    candidate("db-1", "192.0.2.11"),
                ]);
                let modal = dialog.modal();
                self.import_list = Some(dialog);
                self.open_demo_panel(modal, "dialog.host-manager")
            }
            "export" => {
                let dialog = crate::export_dialog::ExportDialog::new("emuterra");
                let modal = dialog.modal();
                self.export_dialog = Some(dialog);
                self.open_demo_panel(modal, "dialog.export")
            }
            "shell-integration" => {
                let panel = crate::shell_integration_dialog::ShellIntegrationPanel::new(
                    crate::shell_integration_dialog::ShellIntegrationEnv {
                        home: std::path::PathBuf::from("/home/demo"),
                        settings_path: Some(std::path::PathBuf::from(
                            "/home/demo/.config/emuterra/settings.toml",
                        )),
                    },
                );
                let modal = panel.modal();
                self.shell_integration = Some(panel);
                self.open_demo_panel(modal, "dialog.shell-integration")
            }
            "update-none" => {
                use crate::update_panel::{UpdateFacts, UpdateState};
                let state = UpdateState {
                    facts: UpdateFacts {
                        server: Some("https://updates.example.invalid/manifest.json".into()),
                        channel: "stable".into(),
                        automatic: true,
                        staged: None,
                        available: None,
                        test_key: false,
                        error: None,
                        checked: true,
                    },
                    checking: None,
                    confirming: None,
                };
                let modal = state.modal();
                self.open_demo_panel(modal, "dialog.update")
            }
            "update-available" => {
                use crate::update_panel::{UpdateFacts, UpdateState};
                let state = UpdateState {
                    facts: UpdateFacts {
                        server: Some("https://updates.example.invalid/manifest.json".into()),
                        channel: "stable".into(),
                        automatic: true,
                        staged: None,
                        available: Some("1.4.0".into()),
                        test_key: false,
                        error: None,
                        checked: true,
                    },
                    checking: None,
                    confirming: None,
                };
                let modal = state.modal();
                self.open_demo_panel(modal, "dialog.update")
            }
            "update-install" => {
                use crate::update_panel::{UpdateFacts, UpdateState};
                let state = UpdateState {
                    facts: UpdateFacts {
                        server: Some("https://updates.example.invalid/manifest.json".into()),
                        channel: "stable".into(),
                        automatic: true,
                        staged: None,
                        available: Some("1.4.0".into()),
                        test_key: false,
                        error: None,
                        checked: true,
                    },
                    checking: None,
                    confirming: Some("1.4.0".into()),
                };
                let modal = state.confirmation().unwrap_or_else(|| state.modal());
                self.open_demo_panel(modal, "dialog.update")
            }
            "remote-keys" => self.remote_keys_for_capture("types"),
            "remote-keys-empty" => self.remote_keys_for_capture("empty"),
            "remote-keys-add" => self.remote_keys_for_capture("add"),
            "remote-keys-confirm" => self.remote_keys_for_capture("confirm"),
            "remote-keys-folder-setup" => self.remote_keys_for_capture("folder-setup"),
            "remote-keys-folder-preview" => self.remote_keys_for_capture("folder-preview"),
            "remote-keys-folder-done" => self.remote_keys_for_capture("folder-done"),
            "remote-keys-error" => self.remote_keys_for_capture("error"),
            "mcp-activity" => {
                use crate::mcp_activity::{ActivityLog, Outcome};
                let now = Instant::now();
                let mut log = ActivityLog::new();
                log.finished(
                    60,
                    now,
                    "run_in_session",
                    Some("web-1"),
                    None,
                    Outcome::Allowed,
                    Some("echo hi"),
                    Duration::from_secs(1),
                );
                log.finished(
                    61,
                    now,
                    "read_output",
                    Some("web-1"),
                    None,
                    Outcome::Refused,
                    None,
                    Duration::from_secs(1),
                );
                let modal = log.modal();
                self.open_demo_panel(modal, "dialog.status-details")
            }
            "status-messages" => {
                let notes = vec![
                    crate::status_details::StatusNote {
                        text: "Connected to web-1.".into(),
                        at_ms: 1,
                    },
                    crate::status_details::StatusNote {
                        text: "Transfer failed: connection refused.".into(),
                        at_ms: 2,
                    },
                ];
                let modal = crate::status_details::modal(&notes);
                self.open_demo_panel(modal, "dialog.status-details")
            }
            "licences" => self.show_licences(),
            "crash-report" => {
                let panel = crate::crash_panel::CrashPanel {
                    path: std::path::PathBuf::from("20261217-021400.txt"),
                    text: "panic: demo fixture at src/main.rs:1\nbacktrace: web-1 demo".into(),
                };
                let modal = panel.modal();
                self.open_demo_panel(modal, "dialog.crash-report")
            }
            _ => return Some(false),
        };
        Some(applied)
    }
}
