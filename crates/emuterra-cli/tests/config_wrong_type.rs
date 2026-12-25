use std::process::{Command, Output};

fn cli() -> Command {
    crate::test_profile::cli()
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn config_get_reports_wrong_type_on_stderr_and_keeps_json_scalar_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.toml");
    std::fs::write(
        &settings,
        "schema = 1\n\n[terminal]\nscrollback_lines = \"not-an-integer\"\n",
    )
    .unwrap();

    let output = run(&[
        "--config",
        settings.to_str().unwrap(),
        "--json",
        "config",
        "get",
        "terminal.scrollback_lines",
    ]);

    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(0), "recoverable warning: {err}");
    assert_eq!(
        stdout(&output),
        "50000\n",
        "JSON scalar stdout is unchanged"
    );
    assert!(
        err.contains("settings.toml:4:"),
        "warning has exact source line: {err}"
    );
    assert!(
        err.contains("terminal.scrollback_lines"),
        "warning names the key: {err}"
    );
}

#[test]
fn config_get_quiet_suppresses_wrong_type_warning() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.toml");
    std::fs::write(
        &settings,
        "schema = 1\n\n[terminal]\nscrollback_lines = \"not-an-integer\"\n",
    )
    .unwrap();

    let output = run(&[
        "--quiet",
        "--config",
        settings.to_str().unwrap(),
        "--json",
        "config",
        "get",
        "terminal.scrollback_lines",
    ]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "50000\n");
    assert!(stderr(&output).is_empty(), "quiet suppresses notes");
}

#[test]
fn config_list_reports_each_settings_warning_once() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("settings.toml");
    std::fs::write(
        &settings,
        "schema = 1\n\n[terminal]\nscrollback_lines = \"not-an-integer\"\n",
    )
    .unwrap();

    let output = run(&[
        "--config",
        settings.to_str().unwrap(),
        "config",
        "list",
        "--section",
        "terminal",
    ]);

    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(0), "recoverable warning: {err}");
    assert_eq!(
        err.matches("terminal.scrollback_lines").count(),
        1,
        "the shared config loader does not duplicate list warnings: {err}"
    );
    assert!(
        err.contains("settings.toml:4:"),
        "warning has exact source line: {err}"
    );
}
