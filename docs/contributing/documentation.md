# Writing documentation

## Before you write

- The behaviour, checked in the code or the running program. Never document from
  memory or from another page.
- The reader and what they want to do, in one sentence.

## Steps

1. **Pick one page type** ([Diátaxis](https://diataxis.fr/)). A page that needs
   two types is two pages that link to each other.

   | The reader wants to | Type | Shape | Home |
   |---|---|---|---|
   | learn by doing | Tutorial | one path that always works | `docs/guide/getting-started.md` |
   | finish a task | How-to | goal, prerequisites, numbered steps, result | `docs/guide/` |
   | look something up | Reference | complete tables, same order everywhere | `docs/guide/cli/`, `settings-reference.md`, `docs/reference/` |
   | understand why | Explanation | prose, no steps | `docs/architecture/` |

2. **Write the page in this order:** an H1 that names the task or the thing; one
   or two sentences that say what the page gives; prerequisites if there are any;
   the content; *See also* with at most five links.
3. **Follow the style rules:**
   - Second person, present tense, active voice. Sentences under about 25 words.
   - Headings in sentence case. Tasks start with a verb: "Import hosts".
   - Interface labels in **bold**, exactly as the English catalogue spells them.
     Keys, files, commands and values in `code`.
   - Commands in fenced blocks with a language, without a prompt, ready to copy.
   - Fictional names and RFC 5737 addresses (`192.0.2.10`, `web-1`).
   - Windows and Linux both, in that order, when they differ.
   - Limits are stated plainly where they matter: "Not supported on Linux."
4. **Keep internal material out.** A product page has no commit hashes, task or
   milestone numbers, issue IDs, test names, build dates or "verified on" notes.
   That material belongs in the commit message or the pull request. A date
   appears only when the reader needs it.
5. **Name other products only when the reader needs the name** to do the task
   (importing from PuTTY). Never describe a feature by comparing it with
   another product.
6. **README:** what it is, one picture, why, features, install, quick start,
   documentation links, status, contributing, security, licence. Under 200 lines.
   Detail belongs on the page it links to.
7. **CHANGELOG.md** follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/):
   one section per release, newest first, `Unreleased` on top, grouped as Added,
   Changed, Fixed, Removed, Security. One line per change, written for the user.
8. **Release notes**: two sentences on the release,
   highlights, the downloads table by platform, how to verify, known limits,
   and a link to the changelog section. Breaking changes come first.
9. **Screenshots** use a demo profile with fictional hosts, show the current look, and have alt text.
10. **Check** before the commit:

    ```sh
    python ci/check-docs.py
    python ci/check-links.py
    python ci/check-named-keys.py
    ```

    `check-docs.py` enforces steps 2 and 4: one H1, no skipped heading level,
    no internal material on a product page.

## Done when

A new reader can do the task from the page alone, every command on it was run or
checked against `--help`, the page is linked from `docs/README.md` or
`docs/guide/README.md`, and the three checks pass.

## Never

- Never document a feature that is not in the release, or leave out a limit.
- Never edit a generated page by hand (`settings-reference.md`).
- Never add an exception to `check-docs.py` to get a page through.

## Sources

[Diátaxis](https://diataxis.fr/) ·
[GitHub community profiles](https://docs.github.com/en/communities/setting-up-your-project-for-healthy-contributions/about-community-profiles-for-public-repositories) ·
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
