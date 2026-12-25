Emuterra — what this copy is, and where your files are
=====================================================

Emuterra is an SSH terminal emulator: a window with bookmarks, a `~/.ssh/config`
parser, an embedded terminal, saved passwords, SFTP, tunnels and parallel
execution.

Where your files are
---------------------

The program's own files — the settings (`settings.toml`), the bookmarks
(`bookmarks.toml`), the session presets (`presets.toml`) and the encrypted
vault (`vault.dat`) — live in **one** directory:

  * an **installed** copy: the platform's configuration directory
    (`%APPDATA%\emuterra` on Windows, `~/.config/emuterra` on Linux);
  * a **portable** copy (this one, when a file named `portable.flag` sits
    beside the program): **`<the program's own directory>/data/`**, and
    nothing else.

A portable copy never writes into the operating system's credential store: the
passwords it remembers are kept in the vault beside the program, in the file
`data/config/vault.dat`.

`~/.ssh/config` and `~/.ssh/known_hosts` are **yours**: the program reads the
first and may **append** a host key to the second when you ask it to remember
one. Uninstalling the program never removes either.

Uninstalling
------------

On Windows, `uninstall.exe` removes the program and leaves your settings,
bookmarks and vault where they are. `uninstall.exe /PURGE` removes the data
directory as well — that is the only way any of your own files is deleted.

On Linux, remove the directory you unpacked this into. A portable copy keeps
everything inside it, so removing the directory removes the program **and**
its data; an installed copy keeps its data in the configuration directory,
which is not removed with the program.

Licence
-------

Emuterra is free software under the GNU General Public License, version 3 or (at
your option) any later version. It comes with no warranty. The text is in
`LICENSE.txt` (`/usr/share/common-licenses/GPL-3` for the Debian package), and the
source code is at https://github.com/nik-dev-ops/emuterra

Third-party licences
--------------------

`THIRD-PARTY-NOTICES.txt` is the itemised list of the libraries this program
is built from, with their licences. It is installed beside the program and it
travels with the portable copy.
