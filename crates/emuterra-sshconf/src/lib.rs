pub mod algo;
pub mod chain;
pub mod defaults;
pub mod diagnostics;
pub mod forwards;
pub mod groups;
pub mod home;
pub mod include;
pub mod lexer;
pub mod parser;
pub mod resolve;
pub mod unsupported;

pub use algo::{AlgoList, AlgoMode};
pub use chain::{chain_text, validate_chain, ChainError, ConfigResolver, HostResolver};
pub use diagnostics::{Diagnostic, Origin};
pub use forwards::{ForwardDirective, ForwardKind};
pub use home::home_dir;
pub use include::{expand_tokens, glob_matches, IncludeLoader, TokenCtx};
pub use lexer::{lex, Lexed, LexedLine, Token};
pub use parser::{
    blocks_by_alias, is_concrete_alias, parse, parse_dash_o, Directive, HostBlock, HostHints, Item,
    MatchBlock, MatchCondition, ParsedConfig,
};
pub use resolve::{
    block_verdict, parse_jump_hop, parse_jump_list, resolve, resolve_with, AuthPolicy,
    BlockVerdict, ForwardPolicy, JumpHop, KbdInteractiveOrder, ResolveOpts, ResolvedHost,
    ScanReport, StrictMode, COMMAND_LINE_SOURCE,
};
pub use unsupported::{
    auth_method_spec_for, spec_for, unsupported_auth_sentence, unsupported_for,
    unsupported_in_command_line, Location, UnsupportedAuthMethod, UnsupportedDirective,
    UnsupportedScanner, UnsupportedSpec, UNSUPPORTED_AUTH_METHODS, UNSUPPORTED_DIRECTIVES,
    VERSION_TWO,
};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_loads() {
        assert_eq!(2 + 2, 4, "sane math");
    }
}
