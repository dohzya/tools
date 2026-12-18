# Guidelines for AI Agents

## Development Workflow

Use a subagent for code changes when the agent environment supports it and the change is substantial enough to benefit from delegation. All application-code changes MUST follow the TDD loop below. Scripts, Taskfile tasks, docs, and configuration files do not require TDD.

### Main agent

1a. Create a worktask if none exists:

```bash
wl create "short name"
```

OR 1b. update an existing task:

```bash
wl update <id> "More context..."
```

Then launch a subagent when available and appropriate. For application code, steps 2–6 run inside that subagent; otherwise follow the same TDD loop in the current session.

### Subagent — TDD loop (MANDATORY for application code)

**Scope:** source code of `crates/` and `packages/vscode/`. Does NOT apply to scripts, `Taskfile.yml`, docs, or config files — those can be edited directly without TDD.

```bash
wl trace <id> -k action "Writing test for X"   # 2. Trace BEFORE writing test
# → Write failing test
wl trace <id> -k state "Test fails as expected: Y" # 3. Trace confirmed failure
# → Implement minimum code to make it pass
wl trace <id> -k state "Implemented X — tests green" # 4. Trace after green
task validate                                   # 5. Validate (MANDATORY)
```

**Steps in detail:**

1. `wl trace` — before touching any code, describe what you're about to test
2. **Write failing test** — add test; run and confirm it fails for the right reason
3. `wl trace` — record the observed failure message
4. **Implement** — minimum code to make the test pass
5. **Verify** — run `task validate`; confirm green
6. `wl trace` — record that tests pass
7. **Refactor if needed** — re-run `task validate` after

**CRITICAL:** NEVER say "done" without running `task validate`.

---

## Worklog (MANDATORY)

Create a worktask at the start. Trace every significant event with a kind: `action`, `info`, `state`, `hypothesis`, `finding`, or `learning`. Complete after commit.

Action traces are evidence. State/finding/learning traces are synthesis anchors. If an action produces a notable result, add a second `state`, `finding`, or `learning` trace.

Before checkpoint/done synthesis, run `wl traces <id> --kind finding,learning` as a cheap high-signal check for likely `learnings` candidates.

When creating a task, tag the main tool or skill used for the work, for example `--tag wl`, `--tag homebrew`, or `--tag docs-maintainer`. Reference tags: `wl`, `md`, `recap`, `homebrew`, `release`, `docs`, `tests`, `agentmd`, `codex`, `claude`, `worklog`, `markdown-surgeon`, `docs-maintainer`, `obsidian-journal`, `rex-session`, `agent-context-writing`.

**Good traces = causes + next steps:**

- ✅ `"Tried X - failed (cause: Y), next: Z"`
- ❌ `"Tried X"` / `"Doesn't work"`

**Commands:**

```bash
wl create --tag <tag> "..." # Create, tagged by main tool/skill
wl trace <id> -k <kind> "..." # Trace
wl show <id>               # Context since checkpoint
wl traces <id>             # All traces
wl traces update <id> <trace-id> --kind finding # Fix trace kind
wl done <id> "..." "..."   # Complete (after commit)
```

**Spawning a new agent CLI session?** Use `wl agent <taskid>` to auto-detect the current agent, or `wl claude <taskid>` / `wl codex <taskid>` explicitly. These commands set `WORKLOG_TASK_ID` and inject task context (recent traces, TODOs, description) into the system prompt. The built-in Agent tool ("subagent") doesn't need this — it stays in-process and inherits the environment.

`.worklog/` is local, never committed.

---

## Development

### Testing locally

**The installed `wl`, `md`, `recap` and `critique` are release builds, not this checkout.** Run the checkout's code with cargo:

```bash
cargo run -q -p worklog-cli -- <command>
cargo run -q -p markdown-surgeon-cli -- <command>
cargo run -q -p recap-cli -- <command>
cargo run -q -p critique-cli -- <command>
```

### Tests

```bash
task rust:test          # cargo test of the workspace
task rust:validate      # fmt check + clippy + tests + wasm build
task validate           # everything CI runs, plus the claude plugin check
task fmt                # cargo fmt + dprint (Markdown, JSON, TypeScript, YAML)

# Black-box spec of the CLIs (see tests/blackbox/README.md)
cargo build --locked --workspace && tests/blackbox/run.sh --ref rust --tool md

# VS Code extension
task vscode:dz-review:test
task vscode:dz-review:parity   # extension core vs critique CLI
```

After editing any `.md`, `.json`, `.ts`, `.js` or `.yml` file, run `dprint fmt`: `task validate` checks it.

**Writing tests:** create files under a `tempfile::TempDir`, never in a fixed path such as `/tmp/test-vault`.

**CLI test environment:**

- Unset `NO_COLOR` when tests assert ANSI-colored output.
- Unset `WORKLOG_TASK_ID` when running worklog tests so agent context does not change CLI defaults.

### Comments

**Rule: Provide info NOT obvious from code.**

❌ Paraphrase: `// Check if external` ✓ Explain: `// Workaround git bug < 2.35: missing 'bare' field`

**When to comment:** Workarounds, non-obvious decisions, TODOs/FIXMEs, complex algorithms, trade-offs.

---

## TypeScript (VS Code extension)

Applies to the VS Code extension (`packages/vscode/dz-review`).

**NEVER `as Type` or `<Type>value`.** Narrow with type guards or validate instead. `as const` is allowed.

**Use Zod 4 Mini:**

```typescript
import { z } from "zod/mini";
const schema = z.object({ id: z.string(), status: z.enum(["active", "done"]) });
const validated = schema.parse(data);
```

For external data (files, APIs, user input). Let validation errors bubble up.

---
## Skills

**Skills source code lives in `./plugins/tools/skills/`.** Never modify installed copies under `~/.claude/`, `~/.codex/`, or other agent home directories — those are managed by plugin systems.
---

## Architecture

→ See [ARCHI.md](ARCHI.md) for the crate layout and dependency rules.

---

## Releases & CHANGELOG

→ See [RELEASE.md](RELEASE.md). The CHANGELOG is [CHANGELOG.md](CHANGELOG.md).
