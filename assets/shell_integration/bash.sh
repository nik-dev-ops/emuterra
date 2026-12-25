# emuterra shell integration — bash
#
# The script emits the four `OSC 133` marks the terminal reads:
#
#   A          before the prompt
#   B          after the prompt (the shell is ready for a command)
#   C          before the command runs
#   D;<exit>  after the command, with its exit code
#
# The letters are FinalTerm's, which is the protocol every terminal that
# implements `OSC 133` follows: `A` = prompt start, `B` = command start (the
# end of the prompt), `C` = command executed (the output starts) and
# `D[;exit]` = command finished.
#
# **The script does nothing** when the shell is not interactive, when `TERM`
# is `dumb`, or when it has already been sourced. The last one is a guard
# variable, so a person who installs the script in `~/.bashrc` *and* starts
# bash with `--rcfile` gets one set of marks and not two.
#
# It edits **no file** of the person who runs it: it only prints bytes.

# --- the guard -------------------------------------------------------------
# `return` when the file was sourced, `exit` when it was executed: the same
# file is both "a snippet a person's `.bashrc` sources" and "a file bash
# reads as an rc file".
if [ -n "${__EMUTERRA_SHELL_INTEGRATION:-}" ]; then
    return 0 2>/dev/null || exit 0
fi
__EMUTERRA_SHELL_INTEGRATION=1
export __EMUTERRA_SHELL_INTEGRATION

# A shell that is not interactive has no prompt to mark.
case "$-" in
    *i*) ;;
    *) return 0 2>/dev/null || exit 0 ;;
esac

# A dumb terminal has no prompt worth marking.
if [ "${TERM:-}" = "dumb" ]; then
    return 0 2>/dev/null || exit 0
fi

# --- the marks -------------------------------------------------------------
__emuterra_osc() {
    printf '\033]133;%s\007' "$1"
}

# The `B` mark belongs **after** the prompt text, and the prompt text is
# `PS1` — so the mark rides on `PS1` rather than on `PROMPT_COMMAND`, which
# runs *before* the prompt is printed. The check keeps it from being
# appended twice, and it also repairs a `PS1` that something else replaced
# after this script ran (a prompt that sets its own `PS1` per directory, for
# instance).
__EMUTERRA_B_MARK=$(printf '\033]133;B\007')

__emuterra_prompt() {
    local status=$?
    if [ "$__EMUTERRA_HISTORY_BASELINE" = "0" ]; then
        # The history number of the **first prompt**: everything the file
        # `~/.bash_history` was read from is older than this session, and a
        # number that is not larger than this one is not a command of this
        # session.
        __EMUTERRA_HISTORY=$(__emuterra_history_number) || __EMUTERRA_HISTORY=0
        __EMUTERRA_HISTORY_BASELINE=1
    fi
    if [ -n "${__EMUTERRA_COMMAND_RAN:-}" ]; then
        unset __EMUTERRA_COMMAND_RAN
        __emuterra_osc "D;$status"
    fi
    __emuterra_osc A
    case "$PS1" in
        *"${__EMUTERRA_B_MARK}") ;;
        *) PS1="${PS1}${__EMUTERRA_B_MARK}" ;;
    esac
    return $status
}

# The `C` mark belongs **before the command runs**, and bash has no hook for
# that: `PS0` is expanded only when the command came from a terminal (not
# from a pipe), so it cannot be the only answer. The `DEBUG` trap is the
# hook that works everywhere, and the **history number** is what says which
# command line the trap is looking at: the number changes when a new line is
# read and stays the same for every command inside that line, so the mark is
# emitted once per command and not once per simple command.

# The number of the last history entry, or nothing when there is none.
__emuterra_history_number() {
    local line number
    line=$(history 1 2>/dev/null)
    [ -n "$line" ] || return 1
    read -r number _ <<<"$line"
    case "$number" in
        '' | *[!0-9]*) return 1 ;;
    esac
    printf '%s' "$number"
}

# The last history entry **before the first command of this session**. The
# trap below fires before the commands of `PROMPT_COMMAND` too, and at the
# first prompt the last entry is the one `~/.bash_history` was read from;
# without this baseline that entry would look like a command of this session
# and the `C` mark would be emitted for it. The baseline is taken at the
# **first prompt** (in `__emuterra_prompt` above) and not at the first firing
# of the trap, because the trap also fires for the commands that follow the
# installation of it — the `unset` at the end of the rc file, for instance.
__EMUTERRA_HISTORY=0
__EMUTERRA_HISTORY_BASELINE=0

__emuterra_debug() {
    local number
    # Before the first prompt there is no baseline and so no command of this
    # session to mark.
    [ "$__EMUTERRA_HISTORY_BASELINE" = "1" ] || return 0
    number=$(__emuterra_history_number) || return 0
    if [ "$number" -le "$__EMUTERRA_HISTORY" ]; then
        return 0
    fi
    __EMUTERRA_HISTORY=$number
    __EMUTERRA_COMMAND_RAN=1
    __emuterra_osc C
    # Somebody else's `DEBUG` trap (bash-preexec and friends) is chained
    # after ours, so installing the integration does not silently switch
    # their hook off.
    if [ -n "${__EMUTERRA_PREVIOUS_DEBUG:-}" ]; then
        eval "$__EMUTERRA_PREVIOUS_DEBUG" >/dev/null 2>&1 || true
    fi
}

# Read the trap that is in place now, so it can be chained. `trap -p` prints
# `trap -- 'the command' DEBUG`; the command is the part between the quotes.
__EMUTERRA_PREVIOUS_DEBUG=
__EMUTERRA_TRAP_LINE=$(trap -p DEBUG 2>/dev/null || true)
if [ -n "$__EMUTERRA_TRAP_LINE" ]; then
    __EMUTERRA_TRAP_LINE=${__EMUTERRA_TRAP_LINE#*-- }
    __EMUTERRA_TRAP_LINE=${__EMUTERRA_TRAP_LINE% DEBUG}
    # `eval` and not a cut: the command may hold a quote of its own.
    eval "__EMUTERRA_PREVIOUS_DEBUG=$__EMUTERRA_TRAP_LINE" 2>/dev/null || __EMUTERRA_PREVIOUS_DEBUG=
fi

# --- the prompt hook -------------------------------------------------------
# `PROMPT_COMMAND` may be a string (bash 4 and earlier) or an array (bash
# 5.1 and later); both are kept as they are.
if declare -p PROMPT_COMMAND 2>/dev/null | grep -q 'declare -a'; then
    PROMPT_COMMAND=(__emuterra_prompt "${PROMPT_COMMAND[@]}")
elif [ -n "${PROMPT_COMMAND:-}" ]; then
    PROMPT_COMMAND="__emuterra_prompt;${PROMPT_COMMAND}"
else
    PROMPT_COMMAND="__emuterra_prompt"
fi

# The trap is installed **last**, so that the commands the script itself
# runs — the ones above — are not seen by it at all.
trap '__emuterra_debug' DEBUG
