# emuterra shell integration — bash's rc file for a **login** shell
#
# A login shell reads its **profile** and not its `~/.bashrc`: bash looks for
# `~/.bash_profile`, then `~/.bash_login`, then `~/.profile`, and reads the
# first one that is there. This file is what bash is started with
# (`--rcfile`), so it does what bash itself would do — and then the
# integration.
#
# **Why this file exists and not a `-l` on the command line**
#
# Because bash **ignores `--rcfile` for a login shell**: a `bash -l` reads the
# profile and nothing else, so the integration would never be loaded. The
# profile is read here instead, and the integration follows it.
#
# **No file of the person is written.** The integration is *sourced*, and the
# only thing it does is print `OSC 133` marks.

# The directory this file is in: the integration script is beside it.
__emuterra_init_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]:-$0}")" 2>/dev/null && pwd)

# The profile, the way bash would read it: the first of the three that is
# there.
__emuterra_profile=
for __emuterra_candidate in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
    if [ -f "$__emuterra_candidate" ]; then
        __emuterra_profile="$__emuterra_candidate"
        break
    fi
done
if [ -n "$__emuterra_profile" ]; then
    . "$__emuterra_profile"
fi

# The person's own `~/.bashrc` — **only when there is no profile at all**.
#
# A login shell reads the profile and not the rc file, and a profile that
# sources `~/.bashrc` (the usual one) has already done so by now. A machine
# with no profile at all would otherwise lose the person's aliases and prompt
# entirely, and a shell that loses those is a shell nobody wants.
if [ -z "$__emuterra_profile" ] && [ -f "$HOME/.bashrc" ]; then
    . "$HOME/.bashrc"
fi

unset __emuterra_profile __emuterra_candidate

# The integration, last.
if [ -f "$__emuterra_init_dir/bash.sh" ]; then
    . "$__emuterra_init_dir/bash.sh"
fi

unset __emuterra_init_dir
