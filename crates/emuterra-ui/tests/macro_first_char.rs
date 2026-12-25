//! A macro replayed into a **fresh** shell types every byte, the first one
//! included. Thirty rounds of record + replay (`echo abc` into a new shell each time), the
//! screen read for the typed line and for the command's own output.
//!
//! An observed report said a replay once lost its first character. The loop is the
//! reproduction attempt.
//!
//! The loop runs on **Windows** too: the shell is the platform's own (`cmd.exe` under a
//! ConPTY), the command is one both shells understand, and the first character is the
//! first character on both. The file was Unix-only until then, so the Windows run of
//! `WIN_TEST_ONLY=macro_first_char` had **nothing to run** and said so with a green `0
//! passed` — a check that proves nothing and looks like a check.

use std::time::{Duration, Instant};

use emuterra_session::macros::{MacroStore, Step};
use emuterra_ui::app::{Action, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;

fn an_app(dir: &std::path::Path) -> TerminalApp {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    TerminalApp::with_session(
        "macro-loop",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(font),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_macro_dir(dir)
}

fn rows(app: &TerminalApp) -> Vec<String> {
    app.pane_snapshot(0)
        .expect("pane 0")
        .lines
        .iter()
        .map(|line| {
            line.cells
                .iter()
                .map(|c| c.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

#[test]
fn a_replay_into_a_fresh_shell_loses_no_character_in_thirty_rounds() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for round in 0..30 {
        // The macro's name is the round's own: a recording **refuses** a name
        // that is taken, and every round writes into the same directory.
        let name = format!("abc{round}");
        // Record.
        let mut recorder = an_app(dir.path());
        crate::shell_ready::wait_for_shell_ready("the local macro recording shell", || {
            recorder.tick();
            recorder.pane_has_output(0)
        });
        assert!(recorder.start_recording(&name), "round {round}: recording");
        recorder.apply(Action::Write(b"echo abc\r".to_vec()));
        assert!(recorder.stop_recording(), "round {round}: saved");
        let recorded = MacroStore::new(dir.path()).load(&name).expect("written");
        assert_eq!(recorded.steps, vec![Step::Keys(b"echo abc\r".to_vec())]);
        drop(recorder);

        // Replay, **at once** into a shell that has only just been started: the race a
        // person has when they press Play on a new tab. Wait for its prompt first so
        // the replay measures character delivery rather than shell startup.
        let mut player = an_app(dir.path());
        crate::shell_ready::wait_for_shell_ready("the fresh local macro playback shell", || {
            player.tick();
            player.pane_has_output(0)
        });
        assert!(player.play_macro(&name), "round {round}: {}", player.note());
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut seen = false;
        while Instant::now() < deadline {
            player.tick();
            let screen = rows(&player);
            // The command's **output** is a line that is exactly `abc`.
            if screen.iter().any(|row| row == "abc") {
                seen = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let screen = rows(&player);
        assert!(
            seen,
            "round {round}: the shell never printed `abc`; the screen was {screen:#?}"
        );
        assert!(
            screen.iter().any(|row| row.ends_with("echo abc")),
            "round {round}: the typed line is not `echo abc`: {screen:#?}"
        );
        assert!(
            !screen.iter().any(|row| row.contains("command not found")),
            "round {round}: the shell did not understand the line: {screen:#?}"
        );
    }
}
