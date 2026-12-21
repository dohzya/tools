#!/usr/bin/env bash
set -euo pipefail

# Publish the mise bundle (dohzya/mise-tools) as a GitHub release from the
# local `task rust:dist` output: no GitHub Actions involved.
#
# Usage: scripts/rust-release-bundle.sh <version> [--dry-run]
#   DIST=<dir> overrides the dist dir (default: <cargo target dir>/dist)
#
# Creates the tag v<version> on HEAD, pushes it, then creates the release
# "Bundle v<version>" with <tool>-<platform>[.exe] for the four CLIs and
# SHA256SUMS. Each tool's version comes from its binary and must already be
# released as <tool>-v<version>. --dry-run runs every check and stages the
# assets, but creates no tag and no release.

usage() {
  echo "Usage: $0 <version> [--dry-run]" >&2
  exit 2
}

VERSION="${1:-}"
DRY_RUN=0
case "${2:-}" in
  "") ;;
  --dry-run) DRY_RUN=1 ;;
  *) usage ;;
esac
[[ -n "$VERSION" ]] || usage
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Error: version must be X.Y.Z, got '$VERSION'" >&2
  exit 2
fi

TAG="v$VERSION"
TOOLS=(worklog markdown-surgeon recap critique)
PLATFORMS=(darwin-arm64 linux-x86_64 linux-arm64 windows-x86_64)
REPO_ROOT=$(git rev-parse --show-toplevel)
cd "$REPO_ROOT"

TARGET_DIR=$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)
DIST="${DIST:-$TARGET_DIR/dist}"

# Sources a tool's binary is built from: the workspace crates its CLI crate
# depends on (shared ones included) and Cargo.lock.
tool_paths() {
  cargo tree --locked -p "$1-cli" -e normal,build --prefix none |
    grep -o "($REPO_ROOT/[^)]*)" | sed "s|($REPO_ROOT/||; s|)\$||" | sort -u |
    tr '\n' ' '
  echo Cargo.lock
}

# Every check runs, so one run lists every reason to refuse.
errors=()
warnings=()
refuse() { errors+=("$1"); }
warn() { warnings+=("$1"); }

branch=$(git rev-parse --abbrev-ref HEAD)
[[ "$branch" == main ]] || refuse "not on main (on '$branch')"

[[ -z "$(git status --porcelain)" ]] || refuse "working tree is not clean"

head=$(git rev-parse HEAD)
if git fetch --quiet origin main; then
  [[ "$head" == "$(git rev-parse FETCH_HEAD)" ]] ||
    refuse "HEAD is not origin/main (push first, or pull)"
else
  refuse "cannot fetch origin/main"
fi

if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
  refuse "tag $TAG already exists locally"
fi
if [[ -n "$(git ls-remote --tags origin "refs/tags/$TAG")" ]]; then
  refuse "tag $TAG already exists on origin"
fi

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) host=linux-x86_64 ;;
  Linux-aarch64 | Linux-arm64) host=linux-arm64 ;;
  Darwin-arm64) host=darwin-arm64 ;;
  *) host="" ;;
esac

versions=()
if [[ ! -d "$DIST" ]]; then
  refuse "no dist dir at $DIST (run: task rust:dist)"
else
  dist_commit=$(cat "$DIST/COMMIT" 2>/dev/null || true)
  [[ "$dist_commit" == "$(git rev-parse --short HEAD)" ]] ||
    refuse "dist was built from '${dist_commit:-?}', not HEAD (run: task rust:dist)"
  (cd "$DIST" && sha256sum --quiet -c SHA256SUMS >/dev/null 2>&1) ||
    refuse "dist files do not match $DIST/SHA256SUMS"
  for tool in "${TOOLS[@]}"; do
    for p in "${PLATFORMS[@]}"; do
      ext=""; [[ "$p" == windows-* ]] && ext=".exe"
      [[ -f "$DIST/$p/$tool$ext" ]] || refuse "missing $DIST/$p/$tool$ext"
    done
  done

  if [[ -z "$host" ]]; then
    refuse "no dist binary runs on this host: cannot read the tool versions"
  else
    for tool in "${TOOLS[@]}"; do
      v=""
      if [[ -x "$DIST/$host/$tool" ]]; then
        # markdown-surgeon prints "md X.Y.Z": keep the last field only.
        v=$("$DIST/$host/$tool" --version 2>/dev/null | awk '{print $NF}')
      fi
      if [[ ! "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
        refuse "$host/$tool --version gives no version ('${v:-?}')"
        versions+=("")
        continue
      fi
      versions+=("$v")
      # The bundle only ships released versions, so that its notes can point
      # to each tool's release and CHANGELOG section.
      if [[ -z "$(git ls-remote --tags origin "refs/tags/$tool-v$v")" ]]; then
        refuse "$tool $v is not released (no tag $tool-v$v on origin; run: task rust:release TOOL=$tool VERSION=$v)"
      elif git rev-parse -q --verify "refs/tags/$tool-v$v" >/dev/null; then
        # dist is built from HEAD: a tool not released this round may carry
        # changes made since its tag under the same version number.
        paths=$(tool_paths "$tool")
        # shellcheck disable=SC2086
        git diff --quiet "$tool-v$v" HEAD -- $paths ||
          warn "$tool has changes since $tool-v$v in $(git diff --name-only "$tool-v$v" HEAD -- $paths | cut -d/ -f1-2 | sort -u | tr '\n' ' ')(the bundle ships them as $v)"
      else
        warn "tag $tool-v$v is on origin but not local (git fetch --tags): unreleased changes not checked"
      fi
    done
  fi
fi

if [[ ${#errors[@]} -gt 0 ]]; then
  echo "Refusing to release bundle $TAG:" >&2
  printf '  - %s\n' "${errors[@]}" >&2
  [[ ${#warnings[@]} -gt 0 ]] && printf '  ! %s\n' "${warnings[@]}" >&2
  exit 1
fi

STAGE=$(mktemp -d)
NOTES="$STAGE.notes"
trap 'rm -rf "$STAGE" "$NOTES"' EXIT
for tool in "${TOOLS[@]}"; do
  for p in "${PLATFORMS[@]}"; do
    ext=""; [[ "$p" == windows-* ]] && ext=".exe"
    cp "$DIST/$p/$tool$ext" "$STAGE/$tool-$p$ext"
  done
done
(cd "$STAGE" && sha256sum -- * >SHA256SUMS)

{
  echo "# Tools Bundle $VERSION"
  echo
  echo "This bundle holds the binaries of these releases:"
  echo
  for i in "${!TOOLS[@]}"; do
    tool=${TOOLS[$i]}
    echo "- **$tool** [\`${versions[$i]}\`](https://github.com/dohzya/tools/releases/tag/$tool-v${versions[$i]})"
  done
  echo
  echo "Platforms: ${PLATFORMS[*]} (no Intel Mac build: use bundle 0.10.0, the last Deno one)."
  echo
  echo "## Installation"
  echo
  echo "### mise (see [MISE_SETUP.md](https://github.com/dohzya/tools/blob/main/MISE_SETUP.md))"
  echo
  echo '```bash'
  echo "mise plugins install mise-tools https://github.com/dohzya/mise-tools.git"
  echo "mise use mise-tools@$VERSION"
  echo '```'
  echo
  echo "It installs \`worklog\`, \`markdown-surgeon\`, \`recap\`, \`critique\`, and the \`wl\` and \`md\` links."
  echo
  echo "### Homebrew (individual tools)"
  echo
  echo '```bash'
  echo "brew tap dohzya/tools"
  echo "brew install ${TOOLS[*]}"
  echo '```'
} >"$NOTES"

echo "Bundle $TAG from $(git rev-parse --short HEAD):"
for i in "${!TOOLS[@]}"; do
  echo "  ${TOOLS[$i]} ${versions[$i]}"
done
[[ ${#warnings[@]} -gt 0 ]] && printf 'Warning: %s\n' "${warnings[@]}" >&2
echo "Assets:"
(cd "$STAGE" && cat SHA256SUMS)

if [[ $DRY_RUN -eq 1 ]]; then
  echo "Release notes:"
  sed 's/^/  | /' "$NOTES"
  echo "Dry run: would run"
  echo "  git tag $TAG && git push origin $TAG"
  echo "  gh release create $TAG --verify-tag --title 'Bundle $TAG' --notes-file <notes> <assets>"
  exit 0
fi

git tag "$TAG"
git push origin "$TAG"
gh release create "$TAG" --verify-tag --title "Bundle $TAG" \
  --notes-file "$NOTES" "$STAGE"/*
echo "Released bundle $TAG."
