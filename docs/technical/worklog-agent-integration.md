# Agent Integration: Claude / Codex / Auto-detect

The worklog CLI supports launching AI agents with task context injected. Three agents are supported: **Claude Code** (Anthropic), **Codex** (OpenAI), and an **auto-detect** mode that picks the right one at runtime.

---

## Environment detection

Each agent sets distinctive environment variables when spawning subprocesses:

| Agent       | Environment variable  | Value                     |
| ----------- | --------------------- | ------------------------- |
| Claude Code | `CLAUDECODE`          | `1`                       |
| Claude Code | `AI_AGENT`            | `claude-code_<ver>_agent` |
| Codex       | `AGENT`               | `codex`                   |
| Terminal    | _(none of the above)_ | —                         |

Detection logic (`detect_agent_type` in `crates/worklog-core/src/agent.rs`):

```
CLAUDECODE truthy  → "claude"
AGENT = "codex"    → "codex"
otherwise          → null (plain terminal)
```

`CLAUDECODE` is checked first, so if both are somehow set, Claude wins.

---

## CLI surface

### Interactive commands

Launch an interactive agent session with task context:

```bash
wl claude [taskId] [args...]    # Always use Claude Code
wl codex  [taskId] [args...]    # Always use Codex
wl agent  [taskId] [args...]    # Auto-detect from env (error if plain terminal)
```

`--model <model>` is a `wl` option passed to the agent as `--model <model>`, and so is `--advisor <model>` on `wl claude`: they can come before or after the task id. Other options are passed to the agent as given; the task id must come before them (a leading `--` passes every argument to the agent).

### Flags on create / checkpoint / done

```bash
wl create --claude "task name"   # Create task, then launch Claude
wl create --codex  "task name"   # Create task, then launch Codex
wl create --agent  "task name"   # Create task, then auto-detect

wl checkpoint --claude           # Claude synthesizes checkpoint
wl checkpoint --codex            # Codex synthesizes checkpoint
wl checkpoint --agent            # Auto-detect synthesizes checkpoint

wl done --claude                 # Claude synthesizes final checkpoint
wl done --codex                  # Codex synthesizes final checkpoint
wl done --agent                  # Auto-detect synthesizes final checkpoint
```

Flags are mutually exclusive — only one of `--claude`, `--codex`, `--agent` can be specified per command.

---

## How each agent is invoked

`interactive_cmd` and `synthesis_cmd` build the command line of each agent.

### Interactive mode

| Agent  | Command built                                                  |
| ------ | -------------------------------------------------------------- |
| Claude | `claude --append-system-prompt <ctx> [...extraArgs]`           |
| Codex  | `codex [...extraArgs] -c developer_instructions=<ctx as TOML>` |

- **Claude** supports `--append-system-prompt` for injecting context as a system prompt (invisible to the user, shapes agent behavior). `wl claude agents` (a Claude subcommand) gets no system prompt.
- **Codex** gets the context as developer instructions, after the ones it already has: a `-c developer_instructions=...` among the extra arguments, else the `developer_instructions` of `$CODEX_HOME/config.toml` (default `~/.codex`), or of `<profile>.config.toml` with `-p`/`--profile`.

### Synthesis mode (one-shot, used by `--agent` on checkpoint/done)

| Agent  | Command built                                                             |
| ------ | ------------------------------------------------------------------------- |
| Claude | `claude --append-system-prompt <ctx> -p <synthesisPrompt>`                |
| Codex  | `codex exec --dangerously-bypass-approvals-and-sandbox <synthesisPrompt>` |

- **Claude** gets both system context and the synthesis prompt (`-p`).
- **Codex** uses `codex exec` (non-interactive mode). The synthesis prompt already contains all needed context (task name, traces, guidelines), so the system prompt is not injected.

Both modes set `WORKLOG_TASK_ID` in the child process environment.

---

## Architecture

```
crates/worklog-core/src/agent.rs          AgentType, detection, command lines, prompts (pure)
crates/worklog-cli/src/commands/agent.rs  launching, Codex config lookup, agent flags
crates/worklog-cli/src/cli.rs             wl claude / codex / agent, --claude/--codex/--agent
```

`detect_agent_type` takes an environment lookup instead of reading the process environment, so tests pass their own.

---

## Adding a new agent

1. Add a variant to `AgentType` (`crates/worklog-core/src/agent.rs`)
2. Add its environment detection to `detect_agent_type`
3. Add its arms to `interactive_cmd` and `synthesis_cmd`
4. In `crates/worklog-cli`: add a `wl <name>` command and `--<name>` flags to create/checkpoint/done (`cli.rs`), and wire them in `commands/agent.rs`
