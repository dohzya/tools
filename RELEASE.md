# Release Process

The CLIs are Rust binaries built on the maintainer's machine and published with `gh release create`: no GitHub Actions step (CI minutes are scarce).

| Tool             | Crate                         | Binary             | Homebrew formula   | Also installs | Tag                           |
| ---------------- | ----------------------------- | ------------------ | ------------------ | ------------- | ----------------------------- |
| worklog          | `crates/worklog-cli`          | `worklog`          | `worklog`          | `wl` (link)   | `worklog-vX.Y.Z`              |
| markdown-surgeon | `crates/markdown-surgeon-cli` | `markdown-surgeon` | `markdown-surgeon` | `md` (link)   | `markdown-surgeon-vX.Y.Z`     |
| recap            | `crates/recap-cli`            | `recap`            | `recap`            |               | `recap-vX.Y.Z`                |
| critique         | `crates/critique-cli`         | `critique`         | `critique`         |               | `critique-vX.Y.Z` (+ `.vsix`) |

Platforms: `darwin-arm64`, `linux-x86_64`, `linux-arm64`, `windows-x86_64` (no Intel Mac build). Linux binaries are linked against glibc 2.28.

Each release round ends with a **mise bundle**: a `vX.Y.Z` release holding the binaries of the four tools, which the [`dohzya/mise-tools`](https://github.com/dohzya/mise-tools) plugin installs (see [MISE_SETUP.md](MISE_SETUP.md)). Bundle versions have their own sequence: the next one is one minor above the last `v*` tag (`v0.10.0` is the last Deno bundle).

**The Deno implementation was removed.** `packages/tools` (the `@dohzya/tools` JSR package, last version 0.11.1, and the `wl`/`md`/`recap`/`dz-review` Deno CLIs) and its release workflows (`release.yml`, `publish.yml`, `release-bundle.yml`) are in the git history only. The `wl`, `md` and `dz-review` formulas are deprecated in favour of `worklog`, `markdown-surgeon` and `critique`. Old tags (`wl-v*`, `md-v*`, `dz-review-v*`) are the Deno releases.

## Pre-flight Checklist

- [ ] On `main`, up to date with `origin`, `git status` clean
- [ ] Release scope audited (below): every changed tool is released now or explicitly left in `Unreleased`
- [ ] Each released tool has its new version in its `Cargo.toml`
- [ ] `CHANGELOG.md` has a section naming each tag released
- [ ] All checks green (step 0)

## Versions

Each tool's version is the `version` of its CLI crate (`crates/<tool>-cli/Cargo.toml`); `--version` prints it. The library crates share the workspace version, which is not released. After a bump:

```bash
cargo update -w                      # refresh Cargo.lock
cargo build --locked --workspace
git grep -n '<old version>'          # docs or tests pinning it
```

The Claude/Codex plugin (`plugins/tools`) has its own version, in four manifest fields that `task validate` keeps equal. Installed plugins only update when it changes: when the skills changed, bump it with `bash scripts/plugin-version.sh X.Y.Z`.

## Release Scope Audit

For each tool, list what changed since its previous tag (for the first Rust release, the previous tag is the Deno one: `wl-v0.21.1`, `md-v0.10.1`, `recap-v0.5.0`, `dz-review-v0.4.2`):

```bash
git log --oneline worklog-vX.Y.Z..HEAD -- crates/worklog-cli crates/worklog-core
git log --oneline markdown-surgeon-vX.Y.Z..HEAD -- crates/markdown-surgeon-cli crates/md-manipulator
git log --oneline recap-vX.Y.Z..HEAD -- crates/recap-cli
git log --oneline critique-vX.Y.Z..HEAD -- crates/critique-cli crates/critique-core packages/vscode
```

Shared crates (`dz-cli-support`, `dz-encodings`, `md-manipulator`) reach several tools. Show the maintainer the detected scope (tool, evidence, proposed action) before bumping; only the maintainer defers a changed tool.

## CHANGELOG

`CHANGELOG.md`, one section per tool release, its heading naming the tag and the date; entries not released yet wait under `## Unreleased`:

```markdown
## [worklog-v0.22.0] — 2026-12-21
```

Entries name the tool they are about (`- **worklog:** ...`). `task rust:release` uses the section whose heading names the tag as the GitHub release notes, and refuses to run without one. Sections before the Rust port (`## [wl-v0.21.1 / dz-review-v0.4.2] — 2026-10-16`) named every tag released on one date. Write entries from the actual diffs (`git show <hash>`), never from commit subjects alone.

## Steps

```bash
# 0. Checks (all green; task validate includes rust:validate)
task validate
cargo build --locked --workspace && tests/blackbox/run.sh --ref rust

# 1. Bump, CHANGELOG, commit, push
#    edit crates/<tool>-cli/Cargo.toml, then cargo update -w
git commit -am "chore(release): worklog 0.22.0, recap 0.6.0"
git push origin main

# 2. Build every platform from that commit (<cargo target dir>/dist)
task rust:dist

# 3. Publish EVERY tool of the release first: update-tap dirties the tree
#    and the formula commit moves HEAD away from dist/COMMIT, and
#    rust:release refuses both. Dry run, then for real.
task rust:release TOOL=worklog VERSION=0.22.0 -- --dry-run
task rust:release TOOL=worklog VERSION=0.22.0
task rust:release TOOL=recap VERSION=0.6.0

#    Then the mise bundle, from the same dist, before update-tap for the
#    same reason. Every tool version in dist must be released already.
task rust:release-bundle VERSION=0.11.0 -- --dry-run
task rust:release-bundle VERSION=0.11.0

# 4. Then update each formula from its release, copy it to the tap, commit
#    and push the tap (~/bin/share/homebrew-tools, or TAP_DIR=<dir>)
task update-tap TOOL=worklog VERSION=0.22.0
task update-tap TOOL=recap VERSION=0.6.0

# 5. One commit for the updated formulas in this repo
git commit -am "chore(homebrew): worklog 0.22.0, recap 0.6.0"
git push origin main

# 6. Verify the installed binaries
brew update && brew upgrade worklog recap
worklog --version && wl --version && recap --version
```

What the steps check:

- **`task rust:dist`** cross-compiles the four CLIs with `cargo zigbuild` (zig and cargo-zigbuild pinned in `mise.toml`) and builds the VS Code extension. Output: `<platform>/<binary>`, the `.vsix`, `COMMIT` (the commit built) and `SHA256SUMS`.
- **`task rust:release`** (`scripts/rust-release.sh`) refuses, listing every reason, when: not on `main`, the tree is dirty, `HEAD` is not `origin/main`, the tag exists (locally or on `origin`), the crate version differs from `VERSION`, no CHANGELOG section names the tag, `dist/COMMIT` is not `HEAD`, the dist files do not match their `SHA256SUMS`, a platform binary is missing, or the binary for this machine prints another `--version`. Then it tags `HEAD`, pushes the tag and creates the release with `<tool>-<platform>` (`.exe` on Windows), a per-tool `SHA256SUMS` and, for `critique`, the `.vsix`. `--dry-run` runs the checks and lists the assets without tagging.
- **`task rust:release-bundle`** (`scripts/rust-release-bundle.sh`) has the same refusals about the branch, the tree, `origin/main`, the `v<VERSION>` tag and the dist, and reads each tool's version from its binary for this machine: it refuses when a version has no `<tool>-v<version>` tag on `origin`, and warns when the workspace crates its binary is built from (shared ones included, from `cargo tree`) or `Cargo.lock` changed since that tag (dist is built from `HEAD`, so a tool not released this round may ship changes under its old version). Then it tags `HEAD` `v<VERSION>`, pushes the tag and creates the release `Bundle v<VERSION>` with `<tool>-<platform>` for the four tools, a `SHA256SUMS` and notes listing each tool's version with the install lines. `--dry-run` prints the assets and the notes without tagging.
- **`task update-tap`** (`scripts/update-homebrew-tap.sh`) downloads the release binaries, checks them against the release `SHA256SUMS`, rewrites `version`, URLs and `sha256` in `homebrew/Formula/<tool>.rb` (each `sha256` line carries a `# <platform>` comment the script relies on), copies it to the tap with the deprecated Deno formula it replaces (`wl`, `md`, `dz-review`), commits and pushes the tap. `-- --no-tap` only updates this repo's formula.

Checksums always come from the downloaded release assets, never from a local build.

### Verifying on each platform

- **macOS arm64, Linux x86_64/arm64:** `brew upgrade <tool>` (or `brew install`), then `<tool> --version`; `wl --version` and `md --version` for the links.
- **mise:** in a scratch project, `mise use mise-tools@0.11.0`, then `wl --version`, `md --version`, `recap --version`, `critique --version`.
- **Windows:** download `<tool>-windows-x86_64.exe` from the GitHub release, rename it `<tool>.exe` and put it in a directory of the `PATH`; check `<tool> --version`.
- **VS Code extension:** download the `.vsix` from the `critique` release and run `code --install-extension <file>.vsix`.

## First Rust Release (one-time)

- Release `worklog`, `markdown-surgeon`, `recap` and `critique` as above. `task update-tap` copies `worklog.rb` + `wl.rb`, `markdown-surgeon.rb` + `md.rb`, `critique.rb` + `dz-review.rb` (and `recap.rb`) to the tap, so the deprecations land with their replacements.
- Users migrate as described in [HOMEBREW_SETUP.md](HOMEBREW_SETUP.md#migrating-from-wl-md-and-dz-review) (uninstall the old formulas, rename `.dz-review/` state).
- Publish the first Rust bundle (`task rust:release-bundle VERSION=0.11.0`) once `dohzya/mise-tools` installs the new names (`worklog`, `markdown-surgeon`, `recap`, `critique` and the `wl`/`md` links) for bundles after 0.10.0. Its former workflow (`release-bundle.yml`) was removed with the Deno builds.

## Redoing a Release

```bash
gh release delete worklog-v0.22.0 --cleanup-tag -y   # removes the remote tag too
git tag -d worklog-v0.22.0
# same for a bundle: gh release delete v0.11.0 --cleanup-tag -y && git tag -d v0.11.0
# fix, push, task rust:dist, task rust:release again
```

## Common Pitfalls

| Problem                                         | Cause                                    | Fix                                                     |
| ----------------------------------------------- | ---------------------------------------- | ------------------------------------------------------- |
| `dist was built from '…', not HEAD`             | `rust:dist` ran before the last commit   | `task rust:dist` again                                  |
| `HEAD is not origin/main`                       | Release commit not pushed (or behind)    | `git push origin main` / `git pull`                     |
| `--version gives 'X', not Y`                    | Crate not bumped, or stale dist          | Bump `Cargo.toml`, `cargo update -w`, `task rust:dist`  |
| `no CHANGELOG section whose heading names …`    | Section missing or tag misspelled        | Add `## [<tool>-vX.Y.Z] — YYYY-MM-DD`                   |
| Bundle: `<tool> X is not released`              | Bundle before that tool's release        | `task rust:release TOOL=<tool> VERSION=X` first         |
| Homebrew checksum mismatch                      | Release assets replaced after tap update | `task update-tap` again                                 |
| `brew upgrade` shows the old version            | Tap not updated                          | `task update-tap`                                       |
| Intel Mac: "The arm64 architecture is required" | No Intel Mac build                       | Expected; the deprecated Deno formulas stay installable |

## Agent Rules

1. Trace the release in the worklog task (`wl trace <id>`).
2. Show the scope audit to the maintainer before bumping.
3. Run every step 0 check before any release commit.
4. Write CHANGELOG entries from the diffs.
5. Never tag or create a release by hand: `task rust:release` and `task rust:release-bundle` do both after their checks.

## Lessons Learned (REX-04vcuw)

From the Deno era, still valid: validation was skipped (now step 0), tags were created before checks passed (now `rust:release` checks first), CHANGELOG entries were written from commit subjects (read the diffs).
