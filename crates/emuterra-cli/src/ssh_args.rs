//! OpenSSH's flags, read the way OpenSSH reads them.
//!
//! ## What this is
//!
//! The **command-line layer of the resolver**. OpenSSH's rule is *"the first
//! obtained value for each parameter is used"*, and the command line is
//! obtained **before** the file — so `-p 2222` wins over the `Port` of the
//! `Host` block, and `-o Port=2222` wins over it too.
//!
//! The layer itself is **not** here: `emuterra-sshconf`'s resolver already has
//! it (`ResolveOpts::command_line`), and the `-o` parser is already written
//! (`emuterra_sshconf::parser::parse_dash_o`). What is here is the **half
//! that is the shell's**: the spelling of the flags, the rules about which of
//! them are refused, and the one setting that turns the short forms off.
//!
//! ## The rules
//!
//! * **`-p`, `-l`, `-i`, `-F`, `-J` and every `-o Key=Value`** are the flags
//!   that map onto the resolver's layer. `-p` and `-l` are the port and the
//!   user; `-i` is the identity file; `-F` is the **configuration file** the
//!   whole resolution is read from; `-J` is the jump host.
//! * **`-L`, `-R` and `-D`** are the **forward** flags, and they are **parsed
//!   and run**: the forward engine is built and proved, and a flag that is
//!   silently ignored is a flag the person believes is in force. The
//!   specification is OpenSSH's own and the glued form (`-L8080:host:80`) is
//!   read as well as the separate one; the core's `forwards` module reads it
//!   and the session runs it.
//! * **`-N`** is `emt ssh`'s own flag ("no shell") and it is refused
//!   here: `exec` runs a command and ends.
//! * **`cli.ssh_compat = false` turns the short forms off.** The long forms
//!   (`--port`, `--user`, `--identity-file`, `--config`, `--jump-host`,
//!   `--option`, `--expose`) stay, because they are this program's own and
//!   not OpenSSH's.
//!
//! ## The order of the words
//!
//! `emt exec [flags] HOST [-- CMD…]` — and the **command** is what is
//! left after the host. A word that is a **known flag** is a flag wherever it
//! stands; a word that is not one starts the command, and everything after it
//! is the command **verbatim** (`ls -la` is a command with a flag of its own,
//! and not a flag of ours).

use std::path::PathBuf;

/// The flags `emt exec` understands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshArgs {
    /// The host — an alias of the ssh config, or an address.
    pub host: String,
    /// The port (`-p`).
    pub port: Option<u16>,
    /// The user (`-l`).
    pub user: Option<String>,
    /// The identity file (`-i`).
    pub identity_file: Option<PathBuf>,
    /// The configuration file (`-F`) — the whole resolution is read from it.
    pub config_file: Option<PathBuf>,
    /// The jump host (`-J`)
    ///
    /// Replaces each host's `ProxyJump` for this run.
    pub jump_host: Option<String>,
    /// The `-o Key=Value` options, **parsed**.
    pub options: Vec<(String, String)>,
    /// The **forwards** the command line asks for — `-L`, `-R` and `-D`.
    ///
    /// They are **parsed**, not refused: the flag is OpenSSH's and the
    /// forward engine is built. The specification is kept **as it was
    /// written** and is read by the core's `forwards` module, so the flag
    /// and the config's `LocalForward` are one rule.
    pub forwards: Vec<ForwardFlag>,
    /// `--expose`: the person's answer to "this bind is outside the
    /// loopback".
    ///
    /// It is the **same** answer the panel's tunnels ask for
    /// (`emt tunnel add --expose`): one rule and not two doors.
    pub expose: bool,
    /// The command to run — empty means "the remote's own shell".
    pub command: Vec<String>,
    /// The person asked for the **help**: `--help` before the host.
    ///
    /// It is a field and not a refusal because it is not a fault: the answer
    /// is the usage, on **stdout**, and the exit code is **0**.
    pub help: bool,
}

/// One forward of the command line — the letter and the specification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardFlag {
    /// The letter: `L`, `R` or `D`.
    pub letter: char,
    /// The specification, as it was written.
    pub spec: String,
}

impl ForwardFlag {
    /// The kind the letter names — the tunnels model's own.
    pub fn kind(&self) -> emuterra_tunnels::model::TunnelKind {
        match self.letter {
            'L' => emuterra_tunnels::model::TunnelKind::Local,
            'R' => emuterra_tunnels::model::TunnelKind::Remote,
            _ => emuterra_tunnels::model::TunnelKind::Dynamic,
        }
    }

    /// The flag as it was written — `-L 8080:host:80`.
    pub fn sentence(&self) -> String {
        format!("-{} {}", self.letter, self.spec)
    }
}

/// The flag that was refused, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The flag as it was written.
    pub flag: String,
    /// The sentence the person reads.
    pub reason: String,
}

impl Refusal {
    /// The sentence, with the flag's name in front of it.
    pub fn sentence(&self) -> String {
        format!("{}: {}", self.flag, self.reason)
    }
}

/// The short flags this build knows.
///
/// The list is **here** and not in the parser of the flags, because the rule
/// "a word after the host that is a known flag is a flag, and anything else
/// starts the command" needs to know the flags — and a second list would be a
/// second answer to "which flags does `exec` know".
const SHORT_FLAGS: &[char] = &['p', 'l', 'i', 'F', 'J', 'o', 'L', 'R', 'D'];

/// Reads the flags of `emt exec`.
///
/// `compat` is `cli.ssh_compat`: when it is off, the **short** forms are
/// refused and the long forms stay.
///
/// The answer is the **refusal** and not a string, because the refusals are
/// three different facts — a flag this build does not have, a flag that is
/// built in another phase, and a short form that the settings turned off —
/// and a caller that has to tell them apart cannot do it with a sentence.
pub fn parse(args: &[String], compat: bool) -> Result<SshArgs, Refusal> {
    let mut parsed = SshArgs::default();
    let mut command: Vec<String> = Vec::new();
    let mut host_seen = false;
    let mut index = 0;
    let mut only_command = false;

    while index < args.len() {
        let argument = args[index].clone();
        index += 1;

        // `--` ends the flags: everything after it is the command, verbatim.
        if only_command {
            command.push(argument);
            continue;
        }
        if argument == "--" {
            only_command = true;
            continue;
        }

        // The **help**, before the host: the answer is the usage, and it is
        // not a fault. After the host the word is the **command's** — `grep
        // --help` is a command with a flag of its own.
        if !host_seen && (argument == "--help" || argument == "-h") {
            parsed.help = true;
            return Ok(parsed);
        }

        if argument.starts_with('-') && argument.len() > 1 {
            // A word after the host is a flag **only when it is a known one**:
            // `ls -la` is a command with a flag of its own, and not a flag of
            // ours.
            if host_seen && !is_known_flag(&argument) {
                command.push(argument);
                command.extend(args[index..].iter().cloned());
                break;
            }
            let flag = read_flag(&argument, args, &mut index)?;
            apply(&mut parsed, flag, compat)?;
            continue;
        }

        if !host_seen {
            parsed.host = argument;
            host_seen = true;
            continue;
        }

        // The command starts here, and everything after it is the command.
        command.push(argument);
        command.extend(args[index..].iter().cloned());
        break;
    }

    parsed.command = command;
    if parsed.host.is_empty() {
        return Err(Refusal {
            flag: "exec".to_string(),
            reason: "there is no host to connect to".to_string(),
        });
    }
    Ok(parsed)
}

/// Whether the word is one of the flags this build knows.
fn is_known_flag(word: &str) -> bool {
    let Some(rest) = word.strip_prefix('-') else {
        return false;
    };
    if rest.starts_with('-') {
        // A **long** option: the names are listed, because a long option that
        // is not one of ours is a mistake the person has to see.
        return LONG_FLAGS.iter().any(|name| {
            let name = name.trim_start_matches('-');
            rest == name || rest.starts_with(&format!("{name}="))
        });
    }
    rest.chars()
        .next()
        .is_some_and(|c| SHORT_FLAGS.contains(&c))
}

/// The long flags this build knows.
const LONG_FLAGS: &[&str] = &[
    "--port",
    "--user",
    "--identity-file",
    "--config",
    "--jump-host",
    "--option",
    "--expose",
];

/// The flag that was read: its name and its value.
struct Flag {
    /// The name, without the dashes.
    name: String,
    /// The value, when the flag takes one.
    value: Option<String>,
    /// Whether the **short** form was written — the thing `cli.ssh_compat`
    /// turns off.
    short: bool,
}

/// Reads one flag — and its value, which may be the next word or attached.
fn read_flag(word: &str, args: &[String], index: &mut usize) -> Result<Flag, Refusal> {
    let rest = word.trim_start_matches('-');
    let (short, body) = if word.starts_with("--") {
        (false, rest)
    } else {
        (true, rest)
    };
    // The **glued** form of a forward flag: OpenSSH writes `-L8080:host:80`
    // as well as `-L 8080:host:80`, and the two are the same flag.
    if short && body.len() > 1 {
        let letter = body.chars().next().unwrap_or('L');
        if matches!(letter, 'L' | 'R' | 'D') {
            let value = body[letter.len_utf8()..].to_string();
            return Ok(Flag {
                name: letter.to_string(),
                value: Some(value),
                short: true,
            });
        }
    }
    let (name, attached) = match body.split_once('=') {
        Some((name, value)) => (name, Some(value.to_string())),
        None => (body, None),
    };
    let takes_a_value = matches!(name, "p" | "l" | "i" | "F" | "J" | "o" | "L" | "R" | "D")
        || matches!(
            name,
            "port" | "user" | "identity-file" | "config" | "jump-host" | "option"
        );
    let value = match (takes_a_value, attached) {
        (true, Some(value)) => Some(value),
        (true, None) => {
            let value = args.get(*index).cloned().ok_or_else(|| Refusal {
                flag: word.to_string(),
                reason: "the flag needs a value".to_string(),
            })?;
            *index += 1;
            Some(value)
        }
        (false, Some(_)) => {
            return Err(Refusal {
                flag: word.to_string(),
                reason: "the flag takes no value".to_string(),
            })
        }
        (false, None) => None,
    };
    Ok(Flag {
        name: name.to_string(),
        value,
        short,
    })
}

/// Puts the flag into the answer.
fn apply(parsed: &mut SshArgs, flag: Flag, compat: bool) -> Result<(), Refusal> {
    let name = flag.name.as_str();
    let value = flag.value.clone().unwrap_or_default();
    // **The short forms are off** when `cli.ssh_compat` is off. The refusal
    // names the setting, because the person has to know which knob turned it
    // off.
    if flag.short && !compat {
        return Err(Refusal {
            flag: format!("-{name}"),
            reason: "the short flags are off: `cli.ssh_compat` is false".to_string(),
        });
    }
    match name {
        "p" | "port" => {
            let port: u16 = value.trim().parse().map_err(|_| Refusal {
                flag: format!("-{name} {value}"),
                reason: "the port is a number between 1 and 65535".to_string(),
            })?;
            if port == 0 {
                return Err(Refusal {
                    flag: format!("-{name} {value}"),
                    reason: "the port is a number between 1 and 65535".to_string(),
                });
            }
            parsed.port = Some(port);
            Ok(())
        }
        "l" | "user" => {
            if value.trim().is_empty() {
                return Err(Refusal {
                    flag: format!("-{name}"),
                    reason: "the user may not be empty".to_string(),
                });
            }
            parsed.user = Some(value);
            Ok(())
        }
        "i" | "identity-file" => {
            if value.trim().is_empty() {
                return Err(Refusal {
                    flag: format!("-{name}"),
                    reason: "the identity file may not be empty".to_string(),
                });
            }
            parsed.identity_file = Some(PathBuf::from(value));
            Ok(())
        }
        "F" | "config" => {
            if value.trim().is_empty() {
                return Err(Refusal {
                    flag: format!("-{name}"),
                    reason: "the configuration file may not be empty".to_string(),
                });
            }
            parsed.config_file = Some(PathBuf::from(value));
            Ok(())
        }
        "J" | "jump-host" => {
            if value.trim().is_empty() {
                return Err(Refusal {
                    flag: format!("-{name}"),
                    reason: "the jump host may not be empty".to_string(),
                });
            }
            parsed.jump_host = Some(value);
            Ok(())
        }
        "o" | "option" => {
            // The **parser of the config's own** — the same lexer, the same
            // split of a key and a value — so `-o "Port = 2222"` and a line in
            // the file are read the same way.
            let pair = emuterra_sshconf::parse_dash_o(&value).map_err(|reason| Refusal {
                flag: format!("-o {value}"),
                reason,
            })?;
            parsed.options.push(pair);
            Ok(())
        }
        // **`--expose`**: the person's answer to "this bind is outside the
        // loopback" — the **same** answer the panel's tunnels ask for.
        "expose" => {
            parsed.expose = true;
            Ok(())
        }
        // **The forwards are parsed and run**: the flag is OpenSSH's and the
        // forward engine is built. A flag that is silently ignored is a flag
        // the person believes is in force.
        "L" | "R" | "D" => {
            let letter = name.chars().next().unwrap_or('L');
            let spec = value.trim().to_string();
            if spec.is_empty() {
                return Err(Refusal {
                    flag: format!("-{name}"),
                    reason: "the flag needs a specification".to_string(),
                });
            }
            parsed.forwards.push(ForwardFlag { letter, spec });
            Ok(())
        }
        // **`-N`** is `emt ssh`'s flag: it means "no shell", and `exec`
        // runs a command. The sentence says where the flag lives.
        "N" => Err(Refusal {
            flag: "-N".to_string(),
            reason: "`-N` is `emt ssh`'s flag — `exec` runs a command and ends".to_string(),
        }),
        other => Err(Refusal {
            flag: format!("-{other}"),
            reason: "there is no such flag".to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn the_host_and_the_command_are_read() {
        let parsed = parse(&args(&["web-1", "--", "ls", "-la"]), true).expect("the flags are read");
        assert_eq!(parsed.host, "web-1");
        assert_eq!(parsed.command, vec!["ls".to_string(), "-la".to_string()]);
    }

    #[test]
    fn a_command_without_the_separator_keeps_its_own_flags() {
        let parsed = parse(&args(&["web-1", "ls", "-la"]), true).expect("the flags are read");
        assert_eq!(parsed.host, "web-1");
        assert_eq!(parsed.command, vec!["ls".to_string(), "-la".to_string()]);
    }

    #[test]
    fn the_short_flags_map_onto_the_resolver() {
        let parsed = parse(
            &args(&[
                "-p", "2222", "-l", "root", "-i", "/tmp/id", "-J", "bastion", "web-1",
            ]),
            true,
        )
        .expect("the flags are read");
        assert_eq!(parsed.port, Some(2222));
        assert_eq!(parsed.user.as_deref(), Some("root"));
        assert_eq!(parsed.identity_file, Some(PathBuf::from("/tmp/id")));
        assert_eq!(parsed.jump_host.as_deref(), Some("bastion"));
        assert_eq!(parsed.host, "web-1");
    }

    #[test]
    fn the_short_flags_are_off_when_the_setting_says_so() {
        let refusal =
            parse(&args(&["-p", "2222", "web-1"]), false).expect_err("the short flags are refused");
        assert!(refusal.sentence().contains("cli.ssh_compat"), "{refusal:?}");
    }

    #[test]
    fn the_long_flags_stay_when_the_short_ones_are_off() {
        let parsed = parse(&args(&["--port", "2222", "web-1"]), false).expect("the flags are read");
        assert_eq!(parsed.port, Some(2222));
    }

    #[test]
    fn the_forwards_are_parsed_and_not_refused() {
        let parsed = parse(&args(&["-L", "8080:localhost:80", "web-1"]), true)
            .expect("the forward flag is parsed");
        assert_eq!(
            parsed.forwards,
            vec![ForwardFlag {
                letter: 'L',
                spec: "8080:localhost:80".to_string()
            }]
        );
    }

    #[test]
    fn the_glued_form_of_a_forward_is_read() {
        let parsed = parse(&args(&["-L8080:localhost:80", "web-1"]), true)
            .expect("the glued forward flag is parsed");
        assert_eq!(
            parsed.forwards,
            vec![ForwardFlag {
                letter: 'L',
                spec: "8080:localhost:80".to_string()
            }]
        );
    }

    #[test]
    fn the_proxy_and_the_remote_forward_are_read() {
        let parsed = parse(
            &args(&["-D", "1080", "-R", "9090:localhost:80", "web-1"]),
            true,
        )
        .expect("the forward flags are parsed");
        assert_eq!(parsed.forwards.len(), 2);
        assert_eq!(parsed.forwards[0].letter, 'D');
        assert_eq!(parsed.forwards[0].spec, "1080");
        assert_eq!(parsed.forwards[1].letter, 'R');
        assert_eq!(parsed.forwards[1].spec, "9090:localhost:80");
    }

    #[test]
    fn the_no_shell_flag_is_the_ssh_commands_own() {
        let refusal = parse(&args(&["-N", "web-1"]), true).expect_err("exec has no -N");
        assert!(refusal.sentence().contains("emt ssh"), "{refusal:?}");
    }

    #[test]
    fn an_option_is_parsed_by_the_configs_own_parser() {
        let parsed = parse(&args(&["-o", "Port=2222", "web-1"]), true).expect("the flags are read");
        assert_eq!(
            parsed.options,
            vec![("Port".to_string(), "2222".to_string())]
        );
    }
}
