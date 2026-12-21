# tools

A collection of CLI tools and AI agent skills for markdown manipulation and productivity.

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

**Quick Links:** [Claude Code Setup](CLAUDE_SETUP.md) · [Codex Setup](CODEX_SETUP.md) · [CLI Tools Setup](CLI_SETUP.md)

## What's in this repo?

This repository provides:

1. **AI Agent Skills** - AI-powered workflows in Claude Code and Codex
2. **CLI Tools** - Standalone command-line tools (`worklog`/`wl`, `markdown-surgeon`/`md`, `recap`, `critique`), written in Rust
3. **VS Code extension** - Review syntax highlighting and a review panel for `critique` (`packages/vscode/dz-review`)

## Installation

Choose your preferred method:

| Method          | Command                                                                         | Best For              |
| --------------- | ------------------------------------------------------------------------------- | --------------------- |
| **Claude Code** | See [CLAUDE_SETUP.md](CLAUDE_SETUP.md)                                          | AI-assisted workflows |
| **Codex**       | See [CODEX_SETUP.md](CODEX_SETUP.md)                                            | AI-assisted workflows |
| **Homebrew**    | `brew tap dohzya/tools && brew install worklog markdown-surgeon recap critique` | macOS/Linux users     |
| **mise**        | `mise-tools = "X.Y.Z"` in `mise.toml`, see [MISE_SETUP.md](MISE_SETUP.md)       | Pinning in a project  |

See [CLI_SETUP.md](CLI_SETUP.md) for detailed CLI installation options (Windows: download from the [releases](https://github.com/dohzya/tools/releases)). Coming from the `wl`, `md` and `dz-review` formulas: see [Migrating](HOMEBREW_SETUP.md#migrating-from-wl-md-and-dz-review).

## Available Tools & Skills

| Name                 | Description                                                              | Available As             |
| -------------------- | ------------------------------------------------------------------------ | ------------------------ |
| **markdown-surgeon** | Surgically edit Markdown files by section without loading entire content | Skill · CLI (`md`)       |
| **worklog**          | Track work progress with append-only logs and on-demand checkpoints      | Skill · CLI (`wl`)       |
| **recap**            | Build compact project context snapshots                                  | CLI (`recap`)            |
| **critique**         | Inspect and maintain Markdown review conversations (formerly dz-review)  | Skill · CLI (`critique`) |
| **obsidian-journal** | Create journal entries in Obsidian for later reference                   | Skill only               |
| **rex-session**      | Generate structured REX (Post-Mortem) from technical conversations       | Skill only               |
| **docs-maintainer**  | Maintain and review source-verified project documentation                | Skill only               |

### markdown-surgeon

Manipulate large Markdown files efficiently:

```bash
# CLI
md outline document.md                      # sections and their ids
md read document.md "## Section Title"      # a heading selector or a section id
md write document.md "## Section" "Content"
```

**Use cases:**

- Editing large .md files (READMEs, documentation)
- Updating specific sections without full file rewrites
- Using Markdown as a lightweight database

**Commands:** `outline`, `read`, `write`, `append`, `empty`, `remove`, `search`, `ref`, `resolve`, `compare`, `rank`, `concat`, `meta`, `create`

### worklog

Track your work progress with structured logging:

```bash
# CLI
wl init
wl create --started "Implement feature X"     # prints the task id
wl trace <id> "Parser implemented"
wl checkpoint <id> "Parser done" "Fixtures need a TempDir"
wl show <id>
wl done <id> "Feature X shipped" "No new learning"
```

**Use cases:**

- Logging work progress during development
- Creating checkpoints at milestones
- Generating summaries for reports or PRs

**Commands:** `init`, `create`, `start`, `trace`, `traces`, `show`, `checkpoint`, `done`, `list`, `status`, `summary`, `todo`, `scopes`

**Activates automatically** in supported agents when `.worklog/` exists or user says "track this".

### obsidian-journal

AI agent skill for creating timestamped journal entries in Obsidian.

**Use when:** storing, saving, or recording information for later reference.

### rex-session

AI agent skill for generating structured REX (Retour d'EXpérience / Post-Mortem) documents from technical conversations.

**Use when:** documenting incidents, project retrospectives, or technical decisions.

### docs-maintainer

AI agent skill for maintaining and reviewing project documentation under `docs/`.

**Use when:** creating, updating, organizing, or reviewing durable project documentation.

## Development

**First-time setup:**

```bash
bash setup.sh  # Installs mise, then the toolchain of mise.toml (Rust, Node, dprint, task...)
```

**Commands:**

```bash
task rust:test # Run the Rust tests
task fmt       # Format code
task validate  # Run all checks (what CI runs, plus the claude plugin check)
```

**Testing local changes:**

⚠️ Installed CLI tools (`wl`, `md`...) are release builds. To run this checkout:

```bash
cargo run -q -p worklog-cli -- <command>
cargo run -q -p markdown-surgeon-cli -- <command>
```

CLI test environment notes:

- Unset `NO_COLOR` when running tests that assert ANSI-colored output.
- Unset `WORKLOG_TASK_ID` when running worklog tests so agent context does not change CLI defaults.

See [AGENTS.md](AGENTS.md) for AI agent guidelines when contributing.

## Documentation

- [CLAUDE_SETUP.md](CLAUDE_SETUP.md) - Claude Code plugin installation
- [CODEX_SETUP.md](CODEX_SETUP.md) - Codex plugin installation
- [CLI_SETUP.md](CLI_SETUP.md) - CLI tools installation (Homebrew, mise, manual)
- [HOMEBREW_SETUP.md](HOMEBREW_SETUP.md) - Detailed Homebrew usage
- [MISE_SETUP.md](MISE_SETUP.md) - mise bundle installation
- [RELEASE.md](RELEASE.md) - Release process for maintainers
- [docs/functional/](docs/functional/) - Tool user docs; [docs/specs/](docs/specs/) - behaviour specs

## License

MIT
