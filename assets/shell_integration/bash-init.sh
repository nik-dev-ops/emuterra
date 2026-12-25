# emuterra shell integration — bash's rc file
#
# bash is started with `--rcfile <this file>`, so this file is what bash
# reads instead of `~/.bashrc`. It therefore reads the person's own
# `~/.bashrc` **first** — a shell that loses the person's aliases, prompt and
# history is a shell nobody wants — and only then the integration, which
# lives next to this file.
#
# **No file of the person is written.** The integration is *sourced*, and the
# only thing it does is print `OSC 133` marks.

# The directory this file is in: the integration script is beside it.
__emuterra_init_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]:-$0}")" 2>/dev/null && pwd)

# The person's own rc file, first.
if [ -f "$HOME/.bashrc" ]; then
    . "$HOME/.bashrc"
fi

# The integration, last.
if [ -f "$__emuterra_init_dir/bash.sh" ]; then
    . "$__emuterra_init_dir/bash.sh"
fi

unset __emuterra_init_dir
