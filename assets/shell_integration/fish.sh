# emuterra shell integration — fish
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
if set -q __EMUTERRA_SHELL_INTEGRATION
    return 0
end
set -g __EMUTERRA_SHELL_INTEGRATION 1

# A shell that is not interactive has no prompt to mark.
if not status is-interactive
    return 0
end

# A dumb terminal has no prompt worth marking.
if test "$TERM" = dumb
    return 0
end

# --- the marks -------------------------------------------------------------
function __emuterra_osc --description "emit one OSC 133 mark"
    printf '\033]133;%s\007' $argv[1]
end

set -g __EMUTERRA_COMMAND_RAN 0
set -g __EMUTERRA_EXIT_STATUS 0

function __emuterra_preexec --on-event fish_preexec --description "the C mark"
    set -g __EMUTERRA_COMMAND_RAN 1
    __emuterra_osc C
end

function __emuterra_postexec --on-event fish_postexec --description "the exit status"
    set -g __EMUTERRA_EXIT_STATUS $status
end

# `fish_prompt` is the function fish calls to draw the prompt, so the `A`
# mark goes before it and the `B` mark after it. The original is copied
# first, so the person's own prompt is still the prompt.
if functions -q fish_prompt
    functions -c fish_prompt __emuterra_original_fish_prompt
    function fish_prompt --description "the prompt, with the A and B marks"
        if test "$__EMUTERRA_COMMAND_RAN" = 1
            __emuterra_osc "D;$__EMUTERRA_EXIT_STATUS"
            set -g __EMUTERRA_COMMAND_RAN 0
        end
        __emuterra_osc A
        __emuterra_original_fish_prompt
        __emuterra_osc B
    end
end
