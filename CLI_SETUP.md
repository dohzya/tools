# CLI Tools Installation

The `worklog` (`wl`), `markdown-surgeon` (`md`), `recap`, and `critique` tools are standalone Rust binaries. Builds exist for macOS on Apple Silicon, Linux x86_64 and arm64, and Windows x86_64 (no Intel Mac build).

## Installation Methods

### Via Homebrew (macOS/Linux) - Recommended

```bash
brew tap dohzya/tools
brew install worklog markdown-surgeon recap critique
```

`worklog` also installs `wl`, `markdown-surgeon` also installs `md`. Coming from the former `wl`, `md` and `dz-review` formulas (Deno builds, deprecated): see [Migrating](HOMEBREW_SETUP.md#migrating-from-wl-md-and-dz-review), which also covers renaming the `.dz-review/` state to `.critique/`.

See [HOMEBREW_SETUP.md](HOMEBREW_SETUP.md) for detailed Homebrew usage.

### Via mise (macOS/Linux)

The `dohzya/mise-tools` plugin installs the four tools (and the `wl` and `md` links) at the versions of a bundle release, to pin them in a project's `mise.toml`:

```toml
[tools]
mise-tools = "X.Y.Z"
```

See [MISE_SETUP.md](MISE_SETUP.md) for the plugin installation and the bundles.

### Manual Installation (Windows, or without Homebrew)

Download the binary from [GitHub Releases](https://github.com/dohzya/tools/releases):

1. Open the latest release of your tool (`worklog-v*`, `markdown-surgeon-v*`, `recap-v*`, or `critique-v*`)
2. Download the binary for your platform: `<tool>-darwin-arm64`, `<tool>-linux-x86_64`, `<tool>-linux-arm64`, or `<tool>-windows-x86_64.exe`
3. Check it against the release `SHA256SUMS`
4. Rename it and put it in your PATH, e.g. `chmod +x worklog-linux-x86_64 && mv worklog-linux-x86_64 ~/.local/bin/worklog` (Windows: rename to `worklog.exe` in a directory of the `PATH`)
5. Optionally add the short names: `ln -s worklog ~/.local/bin/wl`, `ln -s markdown-surgeon ~/.local/bin/md`

The `critique` release also carries the VS Code extension (`.vsix`): `code --install-extension <file>.vsix`.

### Former builds

The `wl`, `md` and `dz-review` formulas, the `@dohzya/tools` JSR package and the mise bundles up to `0.10.0` install the former Deno builds. They get no new releases: switch to the Rust CLIs above.

## Available Tools

### md (markdown-surgeon)

Manipulate Markdown files surgically by section.

```bash
# Show document outline
md outline document.md

# Read a specific section (heading selector or section id)
md read document.md "## Section Title"

# Write to a section
md write document.md "## Section Title" "New content"

# Search a file
md search document.md "pattern"
```

See the [markdown-surgeon skill](plugins/tools/skills/markdown-surgeon/SKILL.md) for complete command reference.

### wl (worklog)

Track work progress with append-only logs and checkpoints.

```bash
# Initialize worklog
wl init

# Create and start a task (prints its id)
wl create --started "Working on feature X"

# Add a trace
wl trace <id> "Parser implemented"

# Create a checkpoint
wl checkpoint <id> "Changes" "Learnings"

# View the task
wl show <id>
```

See the [worklog skill](plugins/tools/skills/worklog/SKILL.md) for complete command reference.

### recap

Build compact project context snapshots for humans and agents.

```bash
# Snapshot the current directory
recap

# Snapshot another directory
recap -C ../project

# Show selected configured sections
recap show status
```

### critique

Inspect and maintain Markdown review conversations and annotations (formerly `dz-review`).

```bash
# Inspect review state
critique status docs/file.md

# Normalize timestamps for reading
critique ts -i -I docs/file.md

# Restore compact timestamps before handing back
critique ts -i -S docs/file.md
```

See the [markdown review workflow skill](plugins/tools/skills/markdown-review-workflow/SKILL.md) for agent workflow guidance.

## Shell Completions

The CLI tools support tab completion for bash, zsh, fish, elvish and PowerShell (`<tool> completions <shell>`); the `worklog` and `markdown-surgeon` scripts also complete their `wl` and `md` links. The Homebrew formulas install the bash, zsh and fish ones: the lines below are for the other installs.

### Fish

```fish
worklog completions fish | source
markdown-surgeon completions fish | source
recap completions fish | source
critique completions fish | source
```

### Bash

```bash
eval "$(worklog completions bash)"
eval "$(markdown-surgeon completions bash)"
eval "$(recap completions bash)"
eval "$(critique completions bash)"
```

### Zsh

```zsh
eval "$(worklog completions zsh)"
eval "$(markdown-surgeon completions zsh)"
eval "$(recap completions zsh)"
eval "$(critique completions zsh)"
```

## Updating

```bash
brew update
brew upgrade worklog markdown-surgeon recap critique
```

mise: `mise upgrade mise-tools`, or change the bundle version in `mise.toml`. Manual installs: download the new release binary and replace the old one.

## Uninstalling

```bash
brew uninstall worklog markdown-surgeon recap critique
brew untap dohzya/tools
```
