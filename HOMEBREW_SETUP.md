# Installing CLI tools via Homebrew

This guide explains how to install the `worklog`, `markdown-surgeon`, `recap`, and `critique` CLI tools using Homebrew.

## Prerequisites

- Homebrew installed ([brew.sh](https://brew.sh))
- macOS on Apple Silicon, or Linux (x86_64 or arm64). There is no Intel Mac build: on an Intel Mac the formulas stop with "The arm64 architecture is required for this software."

## Installation

```bash
# Add the tap
brew tap dohzya/tools

# Install all tools
brew install worklog markdown-surgeon recap critique
```

| Formula            | Commands                        |
| ------------------ | ------------------------------- |
| `worklog`          | `worklog`, `wl` (link)          |
| `markdown-surgeon` | `markdown-surgeon`, `md` (link) |
| `recap`            | `recap`                         |
| `critique`         | `critique`                      |

The formulas also install the bash, zsh and fish completions of these commands, the `wl` and `md` links included.

## Migrating from `wl`, `md` and `dz-review`

The former formulas `wl`, `md` and `dz-review` installed the Deno builds. They are deprecated. `wl` and `md` conflict with their replacements, which install the same commands; `dz-review` can stay next to `critique` until you no longer need it:

```bash
brew uninstall wl md dz-review
brew update
brew install worklog markdown-surgeon critique
brew upgrade recap   # same name, now the Rust build
```

`wl` and `md` keep working: the new formulas link them to `worklog` and `markdown-surgeon`.

`critique` is `dz-review` renamed, and reads nothing named after `dz-review`. Rename the project state by hand; the formats are identical, so review ids are kept:

```bash
mv .dz-review .critique
mv .dz-review-ignore .critique-ignore    # if present
```

Rename the environment variables too: `DZ_REVIEW_STATE_DIR` → `CRITIQUE_STATE_DIR`, `DZ_REVIEW_IGNORE_FILE` → `CRITIQUE_IGNORE_FILE`.

## Verification

```bash
worklog --version && wl --version
markdown-surgeon --version && md --version
recap --version
critique --version
```

## Usage

### markdown-surgeon (md)

```bash
md outline README.md
md read README.md "## Installation"
md write README.md "## Installation" "New installation instructions"
```

### worklog (wl)

```bash
wl init
wl create "Implement new feature"
wl list
wl trace <task-id> "Progress update"
wl done <task-id> "Changes" "Learnings"
```

See the [worklog skill documentation](https://github.com/dohzya/tools/tree/main/plugins/tools/skills/worklog) for complete usage.

### recap

```bash
recap
recap -C ../project
```

### critique

```bash
critique status docs/file.md
critique ts -i -I docs/file.md
```

## Updating

```bash
brew update
brew upgrade worklog markdown-surgeon recap critique
```

## Uninstalling

```bash
brew uninstall worklog markdown-surgeon recap critique

# Optionally, remove the tap
brew untap dohzya/tools
```

## Troubleshooting

### Command not found after installation

Make sure Homebrew's bin directory is in your PATH:

```bash
export PATH="/opt/homebrew/bin:$PATH"                # macOS
export PATH="/home/linuxbrew/.linuxbrew/bin:$PATH"   # Linux
```

### `Cannot install worklog because conflicting formulae are installed`

The deprecated formula is still installed: `brew uninstall wl` (or `md`), then install again.

### SHA256 checksum mismatch

```bash
brew cleanup worklog
brew reinstall worklog
```

## Alternative Installation Methods

Windows, or no Homebrew: download the binary for your platform from [GitHub Releases](https://github.com/dohzya/tools/releases) (see [CLI_SETUP.md](CLI_SETUP.md#manual-installation)).

## Getting Help

- Report issues: <https://github.com/dohzya/tools/issues>
- View source: <https://github.com/dohzya/tools>
