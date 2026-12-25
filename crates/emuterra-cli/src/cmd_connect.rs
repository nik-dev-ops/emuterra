//! `emt connect --dry-run` — the chain, validated and printed.
//!
//! ## Why a command that connects to nothing
//!
//! What the shell can do **today** is answer the question the chain raises —
//! *is this chain valid?* — and that question is worth a command of its own
//! because it is the one a person asks when the window says "the chain comes
//! back to a host it has already gone through".
//!
//! ## What it prints
//!
//! The **chain**: every hop, in the order the hops are used, with the address
//! each one is reached at. The last line is the host itself.
//!
//! ## The exit codes
//!
//! * `0` — the chain is valid;
//! * `2` — the chain is refused (a cycle, a chain that is too deep, a hop
//!   that cannot be resolved): a **usage** fault, because the fix is in the
//!   config the person wrote;
//! * `5` — there is no host of that name.
//!
//! Nothing is dialled, and the test proves it: the command has no code path
//! that opens a socket.

use crate::cmd_hosts::{not_found_message, suggest};
use crate::{load_ssh_config, resolve_ssh_config, Ctx, Output, EXIT_OK, EXIT_USAGE};
use emuterra_sshconf::chain::{validate_chain, ChainError, ConfigResolver};
use emuterra_sshconf::{resolve_with, ResolvedHost};

/// The arguments of `emt connect`.
pub struct ConnectArgs<'a> {
    /// The host — an alias from the ssh config
    pub alias: &'a str,
    /// Validate the chain and connect to nothing
    pub dry_run: bool,
}

/// `emt connect --dry-run <alias>` — prints and returns the exit code.
pub fn run(ctx: &Ctx, alias: &str, dry_run: bool) -> u8 {
    output(ctx, &ConnectArgs { alias, dry_run }).print()
}

/// The same command, **computed** and not printed.
///
/// The two shapes every command of this crate has: `run` prints, `output`
/// hands back the bytes. "The chain is refused and the exit code is 2" is a
/// claim about bytes and a code, and a claim about bytes cannot be checked by
/// a test that cannot see them.
pub fn output(ctx: &Ctx, args: &ConnectArgs<'_>) -> Output {
    let alias = args.alias;
    if !args.dry_run {
        return Output::fault(
            format!(
                "✗ `connect` does not open a session\n\
                 \x20 use `emt connect --dry-run {alias}` to validate the chain\n"
            ),
            EXIT_USAGE,
        );
    }
    let path = match resolve_ssh_config(ctx.ssh_config.as_deref()) {
        Ok(p) => p,
        Err(e) => return Output::fault(format!("✗ {e}\n"), EXIT_USAGE),
    };
    let (parsed, opts) = load_ssh_config(&path);

    // The list of the hosts of the config — including the included files —
    // so that "no host named" is the same answer `emt show` gives.
    let report = parsed.scan_all(&opts);
    let known: Vec<String> = report
        .hosts
        .iter()
        .flat_map(|block| block.patterns.iter())
        .filter(|pattern| emuterra_sshconf::is_concrete_alias(pattern))
        .cloned()
        .collect();
    if !known.iter().any(|name| name == alias) {
        // The same sentence and the same code as `emt show`.
        let (text, code) =
            not_found_message(alias, suggest(alias, known.iter().map(|s| s.as_str())));
        return Output::fault(text, code);
    }

    let target = resolve_with(&parsed, alias, &opts);
    let resolver = ConfigResolver::new(parsed.clone(), opts.clone());
    let max_depth = match crate::jump_max_depth(ctx) {
        Ok(depth) => depth,
        Err(e) => return Output::fault(format!("✗ {e}\n"), crate::EXIT_CONFIG),
    };
    let chain = match validate_chain(&target, &resolver, max_depth) {
        Ok(chain) => chain,
        Err(error) => return refuse(&error),
    };

    if ctx.json {
        let text = serde_json::to_string_pretty(&serde_json::json!({
            "alias": alias,
            "chain": chain.iter().map(|hop| serde_json::json!({
                "alias": hop.alias,
                "hostname": hop.hostname,
                "port": hop.port,
                "user": hop.user,
            })).collect::<Vec<_>>(),
            "max_depth": max_depth,
            "proxy_command": target.proxy_command,
        }))
        .unwrap_or_default();
        return Output::data(format!("{text}\n"), EXIT_OK);
    }

    let mut text = format!("{alias}\n");
    for (index, hop) in chain.iter().enumerate() {
        let role = if index + 1 == chain.len() {
            "target"
        } else {
            "hop"
        };
        text.push_str(&format!(
            "  {role:<8} {:<16} {}@{}:{}\n",
            hop.alias, hop.user, hop.hostname, hop.port
        ));
    }
    if let Some(command) = &target.proxy_command {
        text.push_str(&format!(
            "  \u{26a0} proxy_command  {command}\n    \
             this build does not run a `ProxyCommand`; the chain above is the one that \
             would be used\n"
        ));
    }
    Output::data(text, EXIT_OK)
}

/// The chain is refused: the reason is printed and the exit code is the
/// **usage** fault, because the fix is in the config.
fn refuse(error: &ChainError) -> Output {
    let mut text = format!("✗ {error}\n");
    match error {
        ChainError::TooDeep { max, .. } => {
            text.push_str(&format!(
                "  raise the bound with: emt config set ssh.jump_max_depth {max}\n"
            ));
        }
        ChainError::Cycle(_) => {
            text.push_str("  the chain must not come back to a host it has already gone through\n");
        }
        ChainError::UnresolvableHop(_) => {
            text.push_str("  the hop must name a host of the config or a host name\n");
        }
    }
    Output::fault(text, EXIT_USAGE)
}

/// The chain as one line — the way the status bar shows it.
pub fn chain_line(chain: &[ResolvedHost]) -> String {
    emuterra_sshconf::chain::chain_text(chain)
}
