# emuterra shell integration — PowerShell 5.1 and PowerShell 7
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
# The script is **read** by the shell, not **written** into a profile of the
# person: the plan starts PowerShell with `-Command ". <this file>"`, so the
# person's own profile is read **first** (PowerShell reads the profiles
# before it runs the command) and their own `prompt` is the one that is
# wrapped, not replaced.
#
# It edits **no file** of the person who runs it: it only prints bytes.

# --- the guard -------------------------------------------------------------
# The script may be read twice — once by the plan and once by a person who
# installed it in their profile — and the marks must be emitted once.
if ($global:__EMUTERRA_SHELL_INTEGRATION) {
    return
}
$global:__EMUTERRA_SHELL_INTEGRATION = 1

# A dumb terminal has no prompt worth marking.
if ($env:TERM -eq 'dumb') {
    return
}

# --- the marks -------------------------------------------------------------
# The escape and the bell, as the characters they are: the marks are bytes
# on the wire, and a PowerShell string is the only way to write them.
$global:__EMUTERRA_ESC = [char]27
$global:__EMUTERRA_BEL = [char]7

# Whether a command has run since the last prompt.
$global:__EMUTERRA_COMMAND_RAN = 0

# The `$LASTEXITCODE` of the last prompt: a **native** program leaves its
# status there, and a cmdlet does not — so a status that did not change
# since the last prompt belongs to an older command and says nothing about
# this one.
$global:__EMUTERRA_LAST_NATIVE = $null

# The person's own prompt, kept: the script **wraps** it and does not
# replace it. A person whose profile defines `prompt` keeps their prompt.
$global:__EMUTERRA_ORIGINAL_PROMPT = $function:prompt

# The `Enter` handler of `PSReadLine`: it is the hook that runs **before**
# a command, which is where the `C` mark belongs.
#
# `PSReadLine` is not necessarily loaded when this file is read — the plan
# reads it with `-Command`, and the console host loads `PSReadLine` when it
# reads the first line — so the handler is installed from the prompt
# function as well, and the prompt is drawn after the module is there.
$global:__EMUTERRA_KEY_HANDLER = $false

function global:__emuterra_install_key_handler {
    if ($global:__EMUTERRA_KEY_HANDLER) {
        return
    }
    if (-not (Get-Module -Name PSReadLine)) {
        try {
            Import-Module -Name PSReadLine -ErrorAction Stop
        } catch {
            # A shell without `PSReadLine` has no `Enter` hook: the prompt
            # marks are still emitted, and the command marks are not.
            return
        }
    }
    try {
        Set-PSReadLineKeyHandler -Key Enter -ScriptBlock {
            $esc = [char]27
            $bel = [char]7
            # The `C` mark: the command is about to run.
            [Console]::Out.Write("$esc]133;C$bel")
            $global:__EMUTERRA_COMMAND_RAN = 1
            # The default `Enter` handler, which runs the line.
            #
            # The **status** of the command is not read here: the line runs
            # in a scope of its own, and the status it leaves is not visible
            # from this one. The prompt reads it instead, where the status
            # of the command that ran is the one of the session.
            [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()
        }
        $global:__EMUTERRA_KEY_HANDLER = $true
    } catch {
        # A shell whose `PSReadLine` refuses the handler keeps its own
        # `Enter`: the prompt marks are still emitted.
    }
}

# The prompt, with the marks around the person's own prompt.
#
# The marks are **one string**: the console host writes what the prompt
# function returns, and a mark written to the host directly would arrive
# **before** the prompt text — the `B` mark has to come after it.
function global:prompt {
    # The success of the command that ran — read **first**, because every
    # other statement of this function would set it to true again.
    $ok = $?
    $esc = $global:__EMUTERRA_ESC
    $bel = $global:__EMUTERRA_BEL
    $out = ''
    # The `D` mark belongs to the command that ran **before** this prompt,
    # so it comes first: the terminal reads the marks of a row in the order
    # the protocol says, and a row that carries both a `D` and an `A` gives
    # the `D` to the command that was running.
    if ($global:__EMUTERRA_COMMAND_RAN -eq 1) {
        $global:__EMUTERRA_COMMAND_RAN = 0
        # The status of the command: a **native** program leaves it in
        # `$LASTEXITCODE`, and a status that did not change since the last
        # prompt belongs to an older command — so a cmdlet's status is the
        # success of the command and nothing else.
        $code = 0
        if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne $global:__EMUTERRA_LAST_NATIVE) {
            $code = [int]$LASTEXITCODE
        } elseif (-not $ok) {
            $code = 1
        }
        $global:__EMUTERRA_LAST_NATIVE = $LASTEXITCODE
        $out += "$esc]133;D;$code$bel"
    }
    # The `A` mark: the prompt starts.
    $out += "$esc]133;A$bel"
    # The working directory (OSC 7), with the path of the current
    # directory: a Windows path is written with forward slashes, because a
    # URL is written with forward slashes.
    $cwd = (Get-Location).Path -replace '\\', '/'
    $out += "$esc]7;file:///$cwd$bel"
    # The person's own prompt, or PowerShell's own default.
    if ($global:__EMUTERRA_ORIGINAL_PROMPT) {
        $text = [string](& $global:__EMUTERRA_ORIGINAL_PROMPT)
    } else {
        $text = "PS $($ExecutionContext.SessionState.Path.CurrentLocation)$('>' * ($NestedPromptLevel + 1)) "
    }
    $out += $text
    # The `B` mark: the prompt is ready for a command.
    $out += "$esc]133;B$bel"
    # The `Enter` handler is installed from here as well, because the
    # console host loads `PSReadLine` after the first prompt is drawn.
    __emuterra_install_key_handler
    return $out
}

# Install the handler right away when the module is already there.
__emuterra_install_key_handler
