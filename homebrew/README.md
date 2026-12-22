# Homebrew Formulas

Source of the formulas of the `dohzya/tools` tap ([dohzya/homebrew-tools](https://github.com/dohzya/homebrew-tools)).

| Formula            | Installs                        | Status                              |
| ------------------ | ------------------------------- | ----------------------------------- |
| `worklog`          | `worklog`, `wl` (link)          | Rust build                          |
| `markdown-surgeon` | `markdown-surgeon`, `md` (link) | Rust build                          |
| `recap`            | `recap`                         | Rust build                          |
| `critique`         | `critique`                      | Rust build                          |
| `wl`, `md`         | `wl`, `md`                      | Deno build, deprecated              |
| `dz-review`        | `dz-review`                     | Deno build, deprecated (`critique`) |

The Rust formulas download the release binaries for macOS arm64 and Linux x86_64/arm64; on an Intel Mac `depends_on arch: :arm64` stops the install with an explicit message. `worklog` and `markdown-surgeon` conflict with the deprecated formula they replace (`wl`, `md`: same commands); `critique` can be installed next to `dz-review`.

## Usage

```bash
brew tap dohzya/tools
brew install worklog markdown-surgeon recap critique
```

Migrating from `wl`, `md` and `dz-review`: see [HOMEBREW_SETUP.md](../HOMEBREW_SETUP.md#migrating-from-wl-md-and-dz-review).

## Updating After a Release

```bash
task update-tap TOOL=worklog VERSION=0.22.0
```

`scripts/update-homebrew-tap.sh` downloads the release binaries, checks them against the release `SHA256SUMS`, rewrites `version`, the URLs and the `sha256` lines (found by their `# <platform>` comment) of `Formula/<tool>.rb`, then copies it, with the deprecated formula it replaces, to the tap checkout (`~/bin/share/homebrew-tools`, or `TAP_DIR`), commits and pushes there. `-- --no-tap` only updates this directory. The formulas hold placeholder checksums until their first release. See [RELEASE.md](../RELEASE.md).

## Checking a Formula

```bash
brew style homebrew/Formula/worklog.rb
```
