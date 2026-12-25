# The `known_hosts` fixtures

Three files, one purpose: `crates/emuterra-core/tests/known_hosts.rs` reads them and
`emuterra-core::known_hosts` has to behave as `ssh-keygen` and OpenSSH behave, not as
the test wishes.

| File | What it is |
|---|---|
| `every_line_kind` | One line of every kind the parser keeps: comments, a blank line, a whitespace-only line, a plain host, a comma list, a `[host]:port` entry, a negated pattern next to a positive one, `*` and `?` wildcards with a negation, `@revoked`, `@cert-authority`, a marker nobody implements whose remainder is not a key (`@unheard-of`), and a line that is not an entry at all. LF endings. |
| `hashed` | **Produced by OpenSSH's own `ssh-keygen -H`**, not by this repository's code. Two entries: `hashed.example.com` (port 22) and `[alt.example.com]:2222` (a port). |
| `crlf_known_hosts.crlf` | The same idea with **CRLF** endings — three comments, a blank line, one entry with a comment of its own, and a whitespace-only line. Marked `binary` in `.gitattributes`: `* text=auto eol=lf` strips every CR on the way into the index, and this file's CRs are the thing under test. |

## The line numbers the test asks about

They are assertions, not conveniences: "line 5" is what `emt show`-style diagnostics
and §5.5's "replace this line" talk in, so a change of line order is a change of
behaviour somebody can notice.

| File | Line | What the test asks |
|---|---|---|
| `every_line_kind` | 1–3 | comments |
| | 4 | the blank line |
| | 5 | `host.example.com,alias.example.com` — Match, and the comma list |
| | 6 | `changed.example.com` — Changed, with key A's fingerprint |
| | 7 | `[alt.example.com]:2222` — the port label |
| | 8 | `!denied.example.com,allowed.example.com` — negation wins |
| | 9 | `*.wild.example.com,!secret.wild.example.com` — `*` |
| | 10 | `q?.question.example.com` — `?` |
| | 11 | `@revoked revoked.example.com` — Revoked |
| | 12 | `@cert-authority ca.example.com` — reported, and never matched as a **plain** host key (the CA's own key is not the host's) |
| | 13 | `@unheard-of mystery.example.com not-a-public-key` — a marker line |
| | 14 | `this line is not an entry at all` — `LineKind::Unknown` |
| | 15 | `   ` — a whitespace-only line, `LineKind::Blank` |
| `hashed` | 2 | `hashed.example.com`, hashed by `ssh-keygen` |
| | 3 | `[alt.example.com]:2222`, hashed by `ssh-keygen` |
| `crlf_known_hosts.crlf` | 5 | `crlf.example.com … windows-editor` |

Lines 10 and 15 use separate domains: with `q?.wild.example.com` next to
`*.wild.example.com`, every name the second matched the first would match too,
and the test would prove nothing about `?`. Two domains, two answers.

## The keys

Every public key in these files was made by `ssh-keygen`, in a throwaway directory, and
the **private halves were never kept**:

```sh
mkdir -p /tmp/kh && cd /tmp/kh
for n in A B C D; do
  ssh-keygen -t ed25519 -N "" -C "fixture-$n@example.com" -f "key_$n" -q
done
```

| Name | Fingerprint (`ssh-keygen -lf key_A.pub`) |
|---|---|
| `A` | `SHA256:ra7uyXtQX77k2bZGVo9dNjrdaFtyu7R5TcaWwZuL2Mw` |
| `B` | `SHA256:bIrhg+mGlGLNRRJz+cq4Q36ke0XS8u48wG+vft867ho` |
| `C` | `SHA256:ppMbLjtyGMNpg4fqwPBBS3bMAfXpJ7VgUwzclZ/KuxE` |
| `D` | `SHA256:rZFkoe1wJUXy8AA5wmilbTgz2ADJ2kDV372vgrZ4+k8` |

`A`'s MD5 form, which `fingerprint_md5` has to produce byte for byte, is
`ed:1b:89:85:c7:38:2d:60:57:03:cb:f1:d8:fe:c9:a0` (`ssh-keygen -l -E md5 -f key_A.pub`).

## The hashed file

```sh
cd /tmp/kh
cat > hashed <<'EOF'
# hashed fixture source, before `ssh-keygen -H`
hashed.example.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFdAQWWMqKSDWQzdvJgnmNMsMntDyYLXKHT2uiV2PYxS
[alt.example.com]:2222 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFdAQWWMqKSDWQzdvJgnmNMsMntDyYLXKHT2uiV2PYxS
EOF
ssh-keygen -H -f hashed
```

`ssh-keygen -H` printed `hashed updated.` and kept the pre-image as `hashed.old`, which
was **deleted** — it holds the host names in the clear.

**The salt is random, so the two `|1|…` lines are not reproducible**; re-running the
command gives different digests for the same host names. That is the point of the format,
and it is why the test asks "does this file's hashed entry match this host" instead of
comparing a digest with a constant. What the format does fix, and what the test relies on,
is **which string is hashed**: the bare host name for port 22, and `[host]:port`
otherwise — which is the same rule this crate writes with `append`.

The salt in both lines decodes to **20 bytes** — the digest's own length for SHA-1 — and
two further samples generated while writing the crate agree. That measurement is what
`known_hosts.rs::SALT_BYTES` holds, and
`an_appended_entry_is_hashed_with_the_salt_length_ssh_keygen_writes` compares this file
against what this crate writes, so the constant cannot drift away from OpenSSH again. It
was **16** first, on the belief that OpenSSH used `EVP_MAX_IV_SIZE`; HMAC accepts a salt
of any length, so nothing failed and the test that "proved" it was asserting the same
literal the constant held — a crate agreeing with itself.