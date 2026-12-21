# Architecture Rules

A Cargo workspace (`crates/`) plus the VS Code extension (`packages/vscode/dz-review`). Pure cores, thin CLIs: dependencies point from the CLIs to the cores, never back.

---

## Crates

| Crate                  | Kind             | Role                                                                                    |
| ---------------------- | ---------------- | --------------------------------------------------------------------------------------- |
| `dz-encodings`         | core             | Text codecs without domain knowledge (Hangul, base62)                                   |
| `md-manipulator`       | core             | Markdown section tree, section ids, frontmatter, MRFI references                        |
| `worklog-core`         | core             | Worklog model, formats, prompts and agent command lines                                 |
| `critique-core`        | core             | Review syntax scanner, item ids, reference map, timestamps, agent states                |
| `critique-wasm`        | facade           | wasm-bindgen API over `critique-core` for the VS Code extension (UTF-16 positions here) |
| `dz-cli-support`       | CLI support      | Pager, agent instructions, completions, colors, JSON output                             |
| `markdown-surgeon-cli` | CLI (`md`)       | Commands over `md-manipulator`                                                          |
| `worklog-cli`          | CLI (`wl`)       | Commands, git scopes, agent launchers over `worklog-core`                               |
| `recap-cli`            | CLI (`recap`)    | Context snapshot                                                                        |
| `critique-cli`         | CLI (`critique`) | Session state, git access, commands over `critique-core`                                |

Dependencies: `md-manipulator` → `dz-encodings`; `worklog-core` → `md-manipulator`; `critique-core` → `md-manipulator`, `dz-encodings`; each CLI → its core (`recap-cli` has none) and `dz-cli-support`; `critique-cli` also uses `md-manipulator`.

---

## Rules

- ❌ **No I/O in a core crate** (`*-core`, `md-manipulator`, `dz-encodings`): no file system, process, clock or environment access. Pass data, clocks and environment lookups in as arguments. The cores build for `wasm32-unknown-unknown` (`task rust:wasm` checks it).
- ✅ The CLIs own the I/O, behind traits their tests can fake: `worklog-cli` (`ports.rs`, implemented in `adapters/`), `recap-cli` (`domain/ports.rs`, `adapters/`), `critique-cli` (`host.rs`).
- ❌ The VS Code extension parses no review syntax itself: everything comes from `critique-core` through `critique-wasm` (`test/review-syntax-guard.test.js` enforces it).
- ❌ No CLI crate depends on another CLI crate. Shared CLI helpers go to `dz-cli-support`, shared Markdown logic to `md-manipulator`.

---

## Reference

Behaviour of each tool: `docs/specs/` (pinned by the black-box suite `tests/blackbox`). User docs: `docs/functional/`.
