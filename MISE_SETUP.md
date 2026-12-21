# mise Installation Guide

The [`dohzya/mise-tools`](https://github.com/dohzya/mise-tools) plugin installs `worklog`, `markdown-surgeon`, `recap` and `critique` together, at the versions of a bundle release (`vX.Y.Z`). Use it to pin the tools in a project's `mise.toml` when its scripts call them.

## Installation

```bash
mise plugins install mise-tools https://github.com/dohzya/mise-tools.git
mise use mise-tools@X.Y.Z
```

In a project's `mise.toml` (or `~/.config/mise/config.toml`):

```toml
[tools]
mise-tools = "X.Y.Z"
```

Then run `mise install`. `"latest"` also works, but listing the bundles needs `gh` and `jq`.

## What a Bundle Installs

A bundle `vX.Y.Z` holds one released version of each tool; its release notes list them (see [releases](https://github.com/dohzya/tools/releases)). mise puts in the `PATH`:

- `worklog`, and the link `wl`
- `markdown-surgeon`, and the link `md`
- `recap`
- `critique`

Platforms: macOS arm64, Linux x86_64 and arm64. The plugin checks each binary against the bundle `SHA256SUMS`.

- **Intel Mac:** no build, so `latest` fails there. Bundle `0.10.0` is the last one with Intel Mac binaries: pin `mise-tools = "0.10.0"`.
- **Windows:** not covered, the plugin scripts are bash. Download `<tool>-windows-x86_64.exe` from the bundle release (or the tool's own release) as described in [CLI_SETUP.md](CLI_SETUP.md#manual-installation-windows-or-without-homebrew).

Bundles up to `0.10.0` hold the former Deno builds `wl`, `md`, `recap` and `dz-review`; they still install.

## Coming from Bundle 0.10.0 or Older

mise does not update plugins on its own, and the old plugin only knows the Deno names: update it before installing a newer bundle.

```bash
mise plugins update mise-tools
```

`dz-review` becomes `critique`: rename the `.dz-review/` state as described in [Migrating](HOMEBREW_SETUP.md#migrating-from-wl-md-and-dz-review).

## Updating

```bash
mise upgrade mise-tools
```

Or change the version in `mise.toml` and run `mise install`.

## Checking the Versions

```bash
mise current mise-tools
worklog --version
markdown-surgeon --version
recap --version
critique --version
```

## Different Versions of the Tools

A bundle installs fixed versions. To pick each tool's version, use Homebrew (see [HOMEBREW_SETUP.md](HOMEBREW_SETUP.md)) or download the tool's release.

## Uninstalling

```bash
mise uninstall mise-tools
mise plugins uninstall mise-tools
```
