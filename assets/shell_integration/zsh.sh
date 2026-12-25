# emuterra shell integration — zsh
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
# is `dumb`, or when it has already been sourced.
#
# It edits **no file** of the person who runs it: it only prints bytes.

# --- the guard -------------------------------------------------------------
if [[ -n ${__EMUTERRA_SHELL_INTEGRATION-} ]]; then
    return 0 2>/dev/null || exit 0
fi
export __EMUTERRA_SHELL_INTEGRATION=1

# A shell that is not interactive has no prompt to mark.
if ! [[ -o interactive ]]; then
    return 0 2>/dev/null || exit 0
fi

# A dumb terminal has no prompt worth marking.
if [[ ${TERM-} == dumb ]]; then
    return 0 2>/dev/null || exit 0
fi

# --- the marks -------------------------------------------------------------
__emuterra_osc() {
    printf '\033]133;%s\007' "$1"
}

typeset -g __EMUTERRA_COMMAND_RAN=0
typeset -g __EMUTERRA_B_MARK=$'\033]133;B\007'

# `precmd` runs before the prompt is printed and `$?` holds the exit status
# of the command that just ran; `preexec` runs after the command line has
# been read and before the command runs. Together they are the four marks.
__emuterra_precmd() {
    local status=$?
    if (( __EMUTERRA_COMMAND_RAN )); then
        __EMUTERRA_COMMAND_RAN=0
        __emuterra_osc "D;$status"
    fi
    __emuterra_osc A
    # The `B` mark belongs **after** the prompt text, and the prompt text is
    # `PROMPT` — so the mark rides on `PROMPT`. The check keeps it from
    # being appended twice; the mark is quoted, so it is a literal and not a
    # pattern.
    if [[ ${PROMPT} != *"${__EMUTERRA_B_MARK}" ]]; then
        PROMPT="${PROMPT}${__EMUTERRA_B_MARK}"
    fi
    return $status
}

__emuterra_preexec() {
    __EMUTERRA_COMMAND_RAN=1
    __emuterra_osc C
}

autoload -Uz add-zsh-hook
add-zsh-hook precmd __emuterra_precmd
add-zsh-hook preexec __emuterra_preexec
