# The guide, offline

The main pages of the user guide are built into the program, so you can read them without a network.

## The guide, offline — `emt docs`

```bash
emt docs            # one line per page: slug and title
emt docs cli        # the page's Markdown
emt docs index      # the guide's front page
emt --json docs     # [{"slug": "...", "title": "..."}]
```

An unknown topic exits with `2`, says `no such topic` and suggests the closest slugs. If nothing is close, it tells you to run `emt docs` for the list.

## See also

- [The command line](../cli.md)
