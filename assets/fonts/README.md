# Fonts

The fonts that Emuterra embeds or tests with. Every font keeps its licence in this
directory, and the licence texts ship with the program in
`THIRD-PARTY-NOTICES.txt`.

## Files

| File | Used for | SHA-256 |
|---|---|---|
| `JetBrainsMono-Regular.ttf` | Terminal text, embedded | `a0bf60ef0f83c5ed4d7a75d45838548b1f6873372dfac88f71804491898d138f` |
| `JetBrainsMono-Bold.ttf` | Bold terminal text, embedded | `5590990c82e097397517f275f430af4546e1c45cff408bde4255dad142479dcb` |
| `Inter-Regular.ttf` | Window text, embedded | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` |
| `Inter-SemiBold.ttf` | Window headings, embedded | `78a843fade9d4612a5567302fb595b56976eb5fcebf4fea5a5912d638bafcde3` |
| `DejaVuSansMono.ttf` | Tests | `b4a6c3e4faab8773f4ff761d56451646409f29abedd68f05d38c2df667d3c582` |
| `DejaVuSansMono-Bold.ttf` | Tests | `bce60f1b4421acd9ea51ba6623d7024ecbe6817a953e3654df62a5e6bdf8f769` |
| `CascadiaMono-Regular.ttf` | Tests | `06520d032ec274fa5040b22c6f4a1d829081b24ba40b2da56dae89bf10c7b481` |
| `CascadiaMono-Bold.ttf` | Tests | `b22cb603ed23cac36e8444846e1841caca21719a5e852780a8d37ae7a49b0a36` |
| `mono-test.ttf` | Glyph atlas tests | `d18235f1e874771f4eaec3ddd6ddb4db849d334bdc6930c5c2185d9344834e62` |

Terminal fonts that are not embedded can still be selected when they are installed
on the computer.

## Sources

| Family | Version | Source | Licence |
|---|---|---|---|
| JetBrains Mono | 2.304 | [JetBrains/JetBrainsMono](https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304) | [SIL OFL 1.1](JetBrainsMono-LICENSE.txt) |
| Inter | 4.1 | [rsms/inter](https://github.com/rsms/inter/releases/tag/v4.1) | [SIL OFL 1.1](Inter-LICENSE.txt) |
| DejaVu Sans Mono | 2.37 | [dejavu-fonts/dejavu-fonts](https://github.com/dejavu-fonts/dejavu-fonts/releases/tag/version_2_37) | [Bitstream Vera and DejaVu licence](DejaVuSansMono-LICENSE.txt) |
| Cascadia Mono | 2407.24 | [microsoft/cascadia-code](https://github.com/microsoft/cascadia-code/releases/tag/v2407.24) | [SIL OFL 1.1](CascadiaCode-LICENSE.txt) |
| Liberation Mono (`mono-test.ttf`) | Debian package | `fonts-liberation` | [SIL OFL 1.1](LiberationMono-LICENSE.txt) |

The files are unmodified copies of the static fonts in those releases.
