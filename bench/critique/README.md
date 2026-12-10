# critique benchmarks

Timings of `critique-core` and `critique-wasm` on synthetic review documents, to rerun after a change of the scanner, the reference map or the wasm facade. Not part of the workspace, the tests or CI: nothing here runs unless started by hand.

A document of size `N` holds `N` paragraphs with one CriticMarkup annotation each and `N` review conversations (multi-line HTML comments, inline and block `{?? ??}`, one-line comments), a heading every 10 paragraphs: `2N` items, about 90 KB at `N = 500`. Timings are the best of a few runs (one run for the slow paths).

## Native

Run from this directory, so that the repository's `rust-toolchain.toml` and `mise.toml` pick the pinned toolchain (`task bench:critique` does it):

```bash
cargo run --release --bin critique-bench -- --write docs 50 500 2000
```

prints, per size, the scan, id, `layout`, `decorations`, `check` (diagnostics) and `reviewItems` timings in ms (`items_nomap`: first open, no reference map; `items_map`: up-to-date map; `items_shifted`: one line inserted at the top, previous map), and with `--write DIR` writes `doc-N.md`, `doc-N-shifted.md` and `map-N.json` (the map of `doc-N.md`) for the other tools. `ONLY=layout` skips `reviewItems`, `ONLY=noshift` the shifted case.

With the files written to `docs/` (ignored by Git):

| Binary                                                 | Measures                                                                                                           |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| `cargo run --release --bin steady -- 500 docs`         | an up-to-date `reviewItems` split into map parsing, item collection, id assignment, display ids and item views     |
| `cargo run --release --bin edited -- 500 docs edit`    | one item edited on its lines: first refresh, the same text again with the map it returned, then a second keystroke |
| `cargo run --release --bin edited -- 500 docs shifted` | one line inserted at the top: first refresh, then the same text again                                              |
| `cargo run --release --bin parts -- 500 docs`          | MRFI `generate`, `resolve` (same and shifted document) and `rank` on the locators of every item                    |

## Node (wasm and the extension wrapper)

Build the glue and the bundle first (`npm run compile` in `packages/vscode/dz-review`), then from this directory:

```bash
G=../../packages/vscode/dz-review/wasm
X=../../packages/vscode/dz-review/out/extension.js
node bench.mjs $G $X docs 50 500          # layout and reviewItems: raw wasm, JSON.parse, wrapper
node cmp.mjs $G -- docs 50 500            # reviewItems on edited variants (top, mid-document, moved, in place)
node cmp.mjs old/wasm $G -- docs 50       # the same against another build: same JSON or DIFF
EDITED=1 node req.cjs $X docs/doc-500.md  # wrapper loaded with require, as the extension host does (decorations per keystroke, diagnostics and an editText resolve included)
node --cpu-prof --cpu-prof-dir=prof prof.mjs $G docs 500 shifted && ./top.sh prof/*.cpuprofile
```

To compare with an earlier build, copy its `wasm/` directory aside (`old/wasm` above) before rebuilding. `cmp.mjs` exits 1 when the outputs differ; `DIFF_DIR=dir` writes both outputs of each differing variant. Variants `shift1`, `shift2` and `mid` take minutes per call on builds before the same-text pass of the reference map (2026-12-08): use `ONLY=steady,edited,moved` there, or small sizes.
