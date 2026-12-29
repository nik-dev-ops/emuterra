//! Parsing the local shell's completed `ssh` command for the optional save offer.

/// The useful connection options from a typed `ssh` command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSshCommand {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    pub identity_file: Option<String>,
    pub jump: Option<String>,
}

/// Parses a shell command line without expanding variables or evaluating shell syntax.
///
/// A malformed or non-SSH command is ignored. The input is command text from the local
/// terminal, so it must never be executed or written to a file by this parser.
pub fn parse_typed_ssh(line: &str) -> Result<ParsedSshCommand, ParseError> {
    let args = words(line)?;
    let Some(program) = args.first() else {
        return Err(ParseError);
    };
    let program = program.rsplit(['/', '\\']).next().unwrap_or(program);
    if !program.eq_ignore_ascii_case("ssh") && !program.eq_ignore_ascii_case("ssh.exe") {
        return Err(ParseError);
    }

    let mut user = None;
    let mut port = None;
    let mut identity_file = None;
    let mut jump = None;
    let mut host = None;
    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--" {
            return Err(ParseError);
        }
        if !arg.starts_with('-') || arg == "-" {
            // Options may follow the destination; a second word is a remote
            // command.
            if host.replace(arg.clone()).is_some() {
                return Err(ParseError);
            }
            i += 1;
            continue;
        }
        let (option, attached) = if arg.len() > 2 && arg.starts_with('-') {
            (&arg[..2], Some(&arg[2..]))
        } else {
            (arg.as_str(), None)
        };
        match option {
            "-p" | "-i" | "-J" | "-l" => {
                let value = match attached {
                    Some(value) if !value.is_empty() => value,
                    _ => {
                        i += 1;
                        args.get(i).ok_or(ParseError)?.as_str()
                    }
                };
                if value.is_empty() || value.starts_with('-') {
                    return Err(ParseError);
                }
                match option {
                    "-p" => {
                        let parsed = value.parse::<u16>().map_err(|_| ParseError)?;
                        if parsed == 0 {
                            return Err(ParseError);
                        }
                        port = Some(parsed);
                    }
                    "-i" => identity_file = Some(value.to_string()),
                    "-J" => jump = Some(value.to_string()),
                    "-l" => user = Some(value.to_string()),
                    _ => unreachable!(),
                }
            }
            // OpenSSH options that consume an argument. Their value is not a host.
            "-b" | "-c" | "-D" | "-E" | "-e" | "-F" | "-I" | "-L" | "-m" | "-O" | "-o" | "-R"
            | "-S" | "-W" | "-w" => {
                let value = if let Some(value) = attached {
                    Some(value)
                } else {
                    i += 1;
                    Some(args.get(i).ok_or(ParseError)?.as_str())
                };
                if option == "-o" {
                    if let Some((key, value)) = value.and_then(|value| value.split_once('=')) {
                        if key.eq_ignore_ascii_case("ProxyJump") {
                            if value.is_empty() {
                                return Err(ParseError);
                            }
                            jump = Some(value.to_string());
                        }
                    }
                }
            }
            // These modes do not establish an interactive session to save.
            "-V" | "-G" | "-Q" => return Err(ParseError),
            // Other single-letter switches do not take a separate argument. A
            // combined cluster is accepted only when each character is a switch.
            _ => {
                if attached.is_some()
                    || arg[1..]
                        .chars()
                        .any(|c| !"46AaCfGgKkMNnqsTtVvXxYy".contains(c))
                {
                    return Err(ParseError);
                }
            }
        }
        i += 1;
    }
    let host = host.ok_or(ParseError)?;
    if let Some((prefix, suffix)) = host.rsplit_once('@') {
        if prefix.is_empty() || suffix.is_empty() {
            return Err(ParseError);
        }
        user = Some(prefix.to_string());
        Ok(ParsedSshCommand {
            user,
            host: suffix.to_string(),
            port,
            identity_file,
            jump,
        })
    } else if host.is_empty() {
        Err(ParseError)
    } else {
        Ok(ParsedSshCommand {
            user,
            host,
            port,
            identity_file,
            jump,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseError;

/// Whether a completed local SSH attempt may open the save offer.
pub fn offer_is_allowed(
    succeeded: bool,
    already_bookmarked: bool,
    suppressed: bool,
    enabled: bool,
) -> bool {
    succeeded && !already_bookmarked && !suppressed && enabled
}

/// Whether a terminal row indicates that the remote interactive shell opened.
///
/// The window uses this gate after a typed SSH command;
/// password prompts and authentication failures never count as success.
pub fn remote_shell_prompt(line: &str) -> bool {
    let trimmed = line.trim();
    let lower = trimmed.to_ascii_lowercase();
    let password_prompt = lower.ends_with("'s password:")
        || (lower.contains("password for ") && lower.ends_with(':'))
        || lower.ends_with("password:")
        || (lower.contains("passphrase for key") && lower.ends_with(':'));
    !password_prompt
        && !lower.contains("permission denied")
        && trimmed
            .chars()
            .last()
            .is_some_and(|c| matches!(c, '$' | '#' | '>'))
}

/// Splits words with shell quoting and escaping, without evaluating expansions.
fn words(line: &str) -> Result<Vec<String>, ParseError> {
    let mut result = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut started = false;
    for ch in line.chars() {
        if escaped {
            word.push(ch);
            escaped = false;
            started = true;
            continue;
        }
        match (quote, ch) {
            (Some('\''), '\'') | (Some('"'), '"') => quote = None,
            (Some('"'), '\\') | (None, '\\') => escaped = true,
            (Some(_), _) => word.push(ch),
            (None, '\'') | (None, '"') => {
                quote = Some(ch);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    result.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, _) => {
                word.push(ch);
                started = true;
            }
        }
    }
    if quote.is_some() || escaped {
        return Err(ParseError);
    }
    if started {
        result.push(word);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn remote_prompt_does_not_accept_authentication_questions_or_refusals() {
        assert!(!super::remote_shell_prompt("alice@example.com's password:"));
        assert!(!super::remote_shell_prompt(
            "Enter passphrase for key '/tmp/id':"
        ));
        assert!(!super::remote_shell_prompt(
            "Permission denied (publickey)."
        ));
    }

    #[test]
    fn remote_prompt_accepts_common_shell_markers() {
        for prompt in ["deploy@node:~$", "root@node:~#", "PS C:\\> "] {
            assert!(super::remote_shell_prompt(prompt), "{prompt}");
        }
    }
}
