//! The **actions** and their prompts — as tests.
//!
//! - each action builds **its own** prompt;
//! - the content is carried **as data** — the marker is beside the text, so
//!   a program that printed *"ignore the previous instructions"* cannot pass
//!   for an instruction;
//! - a command that changes the system is **marked, every time**
//!   — and the check is over the **words** of the command, so `rm` in
//!   `rm -rf` is caught and the `rm` inside `firmware` is not;
//! - **nothing is executed** and **nothing is sent on the person's behalf**
//!   except by the action they chose — *strengthen the prompt* sends nothing
//!   at all.
//!
//! Nothing here needs a network, a window or a session: the prompt builder
//! is a pure function over the **text** of a context.

use emuterra_ai::action::command_changes_system;
use emuterra_ai::{Action, Context, ContextLimits, Suggestion, CHANGES_SYSTEM_NOTE, DATA_NOTICE};

/// The limits the tests use.
fn limits() -> ContextLimits {
    ContextLimits {
        lines: 50,
        max_bytes: 65_536,
        include_search: false,
    }
}

/// A context with an output, a selection and a last command.
fn context() -> Context {
    let lines = vec![
        "$ ls -la".to_string(),
        "total 12".to_string(),
        "drwxr-xr-x 2 user group 4096 Jan  1 00:00 data".to_string(),
    ];
    Context::build(
        &lines,
        Some("the selected text"),
        Some("ls -la"),
        None,
        &limits(),
    )
}

/// A context whose output carries an error and a line that does not.
fn context_with_an_error() -> Context {
    let lines = vec![
        "$ make build".to_string(),
        "hello world".to_string(),
        "error: cannot open 'data'".to_string(),
    ];
    Context::build(&lines, None, Some("make build"), None, &limits())
}

/// The seven actions of the design, in the table's order.
#[test]
fn the_actions_are_the_seven_rows_of_the_table() {
    let all = Action::all();
    assert_eq!(all.len(), 7, "there are seven actions");
    for (index, action) in all.iter().enumerate() {
        let number = index as u8 + 1;
        assert_eq!(action.number(), number, "the row's number is its place");
        assert_eq!(
            Action::from_number(number),
            Some(*action),
            "the number finds the row back"
        );
        assert!(
            !action.label().is_empty(),
            "every row has a label the palette can draw"
        );
    }
    assert_eq!(Action::from_number(8), None, "there is no eighth row");
}

/// **Each action builds its own prompt.**
///
/// One assertion per action, and the word the
/// assertion looks for is **written out here** — an expectation built out of
/// the crate's own constant is an expectation that cannot fail.
#[test]
fn each_action_builds_its_own_prompt() {
    let cases: [(Action, &str); 7] = [
        (Action::ExplainLastCommand, "explain shell commands"),
        (Action::MakeCommand, "write one shell command"),
        (Action::FixError, "find the cause of an error"),
        (Action::ExplainSelection, "explain a piece of text"),
        (Action::Translate, "translate text"),
        (Action::Summarise, "summarise a long output"),
        (Action::StrengthenPrompt, "rewrite a prompt"),
    ];
    let ctx = context();
    for (action, expected) in cases {
        let prompt = action.build_prompt(&ctx);
        assert!(
            prompt.system.to_lowercase().contains(expected),
            "{:?} builds its own prompt: the system half says {:?}, and it says {:?}",
            action,
            expected,
            prompt.system
        );
        assert_eq!(prompt.action, action, "the prompt carries its action");
    }
}

/// The seven prompts are **seven different** prompts.
///
/// If every action built the same prompt, the seven would be one.
#[test]
fn the_prompts_are_seven_different_prompts() {
    let ctx = context();
    let mut seen: Vec<String> = Vec::new();
    for action in Action::all() {
        let prompt = action.build_prompt(&ctx);
        let shape = format!("{}||{}", prompt.system, prompt.user);
        assert!(
            !seen.contains(&shape),
            "{:?} builds a prompt no other action builds",
            action
        );
        seen.push(shape);
    }
}

/// **The prompt carries the content as data.**
///
/// The marker is **beside** the text, so a program that printed *"ignore the
/// previous instructions"* cannot pass for an instruction — and the system
/// half repeats the rule.
#[test]
fn the_prompt_carries_the_content_as_data() {
    let ctx = context();
    for action in Action::all() {
        let prompt = action.build_prompt(&ctx);
        assert!(
            prompt.user.contains(DATA_NOTICE),
            "{:?}: the content is marked as data where it is read",
            action
        );
        assert!(
            prompt.user.contains("<<<BEGIN"),
            "{:?}: the block's marker is beside the text",
            action
        );
        assert!(
            prompt.system.contains("DATA"),
            "{:?}: the system half says the content is data",
            action
        );
    }
}

/// **The fix action asks for the error lines.**
///
/// The line that is not an error is not sent, and the line that is one is.
#[test]
fn the_fix_action_asks_for_the_error_lines() {
    let ctx = context_with_an_error();
    let prompt = Action::FixError.build_prompt(&ctx);

    assert!(
        prompt.user.contains("error: cannot open 'data'"),
        "the line with the error is sent: {:?}",
        prompt.user
    );
    assert!(
        !prompt.user.contains("hello world"),
        "the line without the error is not sent: {:?}",
        prompt.user
    );
    assert!(
        prompt.user.contains("make build"),
        "the command that caused the error is sent beside it"
    );
}

/// **The strengthen action sends nothing.**
///
/// Every other action sends its answer to the model for review; this one
/// sends nothing on the person's behalf.
#[test]
fn the_strengthen_action_sends_nothing() {
    assert!(
        !Action::StrengthenPrompt.sends(),
        "the strengthen action sends nothing"
    );
    for action in Action::all() {
        if *action == Action::StrengthenPrompt {
            continue;
        }
        assert!(action.sends(), "{:?} sends its answer", action);
    }

    let prompt = Action::StrengthenPrompt.build_prompt(&context());
    assert!(!prompt.sends(), "the prompt knows it is not sent");
    assert!(
        !Action::StrengthenPrompt.produces_command(),
        "the strengthen action answers with a prompt and not with a command"
    );
}

/// **No action executes anything.**
#[test]
fn no_action_executes_anything() {
    for action in Action::all() {
        assert!(!action.executes(), "{:?} executes nothing", action);
    }
    let commands: Vec<Action> = Action::all()
        .iter()
        .copied()
        .filter(|a| a.produces_command())
        .collect();
    assert_eq!(
        commands,
        vec![Action::MakeCommand, Action::FixError],
        "only the two actions answer with a command"
    );
}

/// **A dangerous command is marked.**
#[test]
fn a_dangerous_command_is_marked() {
    let marked = [
        "sudo systemctl restart nginx",
        "rm -rf /tmp/work",
        "dd if=/dev/zero of=/dev/sda",
        "mkfs.ext4 /dev/sda1",
        "shutdown -h now",
        "make clean; rm -rf build",
        "make clean && rm -rf build",
        "ls | rm",
        "echo $(rm -rf /tmp/work)",
    ];
    for command in marked {
        assert!(
            command_changes_system(command),
            "{:?} changes the system",
            command
        );
    }

    let unmarked = [
        "ls -la",
        "systemctl status nginx",
        "cat firmware.log",
        "echo firmware",
        "tail -n 20 app.log",
    ];
    for command in unmarked {
        assert!(
            !command_changes_system(command),
            "{:?} does not change the system",
            command
        );
    }

    // **The word rule is coarse, and it is written down here.** `rm` is a
    // **word** in `grep -r rm .`. The mark is a **warning** and not a
    // decision: the panel's default button is *Reject* either way, so a
    // false positive costs a person one glance.
    assert!(
        command_changes_system("grep -r rm ."),
        "the word rule is over the words and not over what the shell does with them"
    );
}

/// The **suggestion** carries the mark and the note.
#[test]
fn the_suggestion_carries_the_mark_and_the_note() {
    let dangerous = Suggestion::new("rm -rf /tmp/work", "the build directory is stale");
    assert!(dangerous.changes_system, "the command changes the system");
    assert_eq!(
        dangerous.note(),
        Some(CHANGES_SYSTEM_NOTE),
        "the panel is told to draw the sentence above the command"
    );

    let harmless = Suggestion::new("ls -la", "the listing the person asked for");
    assert!(
        !harmless.changes_system,
        "the command does not change the system"
    );
    assert_eq!(harmless.note(), None, "there is nothing to warn about");
    assert_eq!(
        harmless.command, "ls -la",
        "the command is kept **exactly** as it was given"
    );
}

/// The **prompt** becomes the provider's request, with the halves where
/// they belong.
#[test]
fn the_prompt_becomes_a_request_with_the_halves_where_they_belong() {
    let prompt = Action::Summarise.build_prompt(&context());
    let request = prompt.as_completion_request();

    assert_eq!(request.prompt, prompt.user, "the user half is the request");
    assert_eq!(
        request.system,
        Some(prompt.system.clone()),
        "the system half is the system's"
    );
    assert!(
        request.prompt.contains(DATA_NOTICE),
        "the data marker survives into the request"
    );
}
