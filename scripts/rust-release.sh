#!/usr/bin/env bash
set -euo pipefail

# Publish one Rust CLI as a GitHub release from the local `task rust:dist`
# output: no GitHub Actions involved.
#
# Usage: scripts/rust-release.sh <tool> <version> [--dry-run]
#   tool: worklog | markdown-surgeon | recap | critique
#   DIST=<dir> overrides the dist dir (default: <cargo target dir>/dist)
#
# Creates the tag <tool>-v<version> on HEAD, pushes it, then creates the
# release with <tool>-<platform>[.exe] and SHA256SUMS (critique: also the
# VS Code extension). --dry-run runs every check and stages the assets, but
# creates no tag and no release.

usage() {
  echo "Usage: $0 <tool> <version> [--dry-run]" >&2
  echo "  tool: worklog | markdown-surgeon | recap | critique" >&2
  exit 2
}

TOOL="${1:-}"
VERSION="${2:-}"
DRY_RUN=0
case "${3:-}" in
  "") ;;
  --dry-run) DRY_RUN=1 ;;
  *) usage ;;
esac
[[ -n "$TOOL" && -n "$VERSION" ]] || usage

case "$TOOL" in
  worklog) CRATE=worklog-cli ;;
  markdown-surgeon) CRATE=markdown-surgeon-cli ;;
  recap) CRATE=recap-cli ;;
  critique) CRATE=critique-cli ;;
  *) echo "Error: unknown tool '$TOOL'" >&2; usage ;;
esac
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Error: version must be X.Y.Z, got '$VERSION'" >&2
  exit 2
fi

TAG="$TOOL-v$VERSION"
PLATFORMS=(darwin-arm64 linux-x86_64 linux-arm64 windows-x86_64)
REPO_ROOT=$(git rev-parse --show-toplevel)
cd "$REPO_ROOT"

TARGET_DIR=$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)
DIST="${DIST:-$TARGET_DIR/dist}"

# Every check runs, so one run lists every reason to refuse.
errors=()
refuse() { errors+=("$1"); }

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

cargo_version=$(cargo metadata --format-version 1 --no-deps |
  jq -r --arg c "$CRATE" '.packages[] | select(.name == $c) | .version')
[[ "$cargo_version" == "$VERSION" ]] ||
  refuse "crates/$CRATE/Cargo.toml has version $cargo_version, not $VERSION"

notes=$(awk -v tag="${TAG//./\\.}" '
  /^## / { if (found) exit; if ($0 ~ (tag "([^0-9.]|$)")) { found = 1; next } }
  found { print }
' packages/tools/CHANGELOG.md)
[[ -n "${notes//[[:space:]]/}" ]] ||
  refuse "no CHANGELOG section whose heading names $TAG"

if [[ ! -d "$DIST" ]]; then
  refuse "no dist dir at $DIST (run: task rust:dist)"
else
  dist_commit=$(cat "$DIST/COMMIT" 2>/dev/null || true)
  [[ "$dist_commit" == "$(git rev-parse --short HEAD)" ]] ||
    refuse "dist was built from '${dist_commit:-?}', not HEAD (run: task rust:dist)"
  (cd "$DIST" && sha256sum --quiet -c SHA256SUMS >/dev/null 2>&1) ||
    refuse "dist files do not match $DIST/SHA256SUMS"
  for p in "${PLATFORMS[@]}"; do
    ext=""; [[ "$p" == windows-* ]] && ext=".exe"
    [[ -f "$DIST/$p/$TOOL$ext" ]] || refuse "missing $DIST/$p/$TOOL$ext"
  done

  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) host=linux-x86_64 ;;
    Linux-aarch64 | Linux-arm64) host=linux-arm64 ;;
    Darwin-arm64) host=darwin-arm64 ;;
    *) host="" ;;
  esac
  if [[ -z "$host" ]]; then
    refuse "no dist binary runs on this host: cannot check --version"
  elif [[ -x "$DIST/$host/$TOOL" ]]; then
    # markdown-surgeon prints "md X.Y.Z": compare the last field only.
    bin_version=$("$DIST/$host/$TOOL" --version 2>/dev/null | awk '{print $NF}')
    [[ "$bin_version" == "$VERSION" ]] ||
      refuse "$host/$TOOL --version gives '${bin_version:-?}', not $VERSION"
  fi
fi

if [[ "$TOOL" == critique ]]; then
  vsix=("$DIST"/*.vsix)
  [[ ${#vsix[@]} -eq 1 && -f "${vsix[0]}" ]] ||
    refuse "expected exactly one .vsix in $DIST"
fi

if [[ ${#errors[@]} -gt 0 ]]; then
  echo "Refusing to release $TAG:" >&2
  printf '  - %s\n' "${errors[@]}" >&2
  exit 1
fi

STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
for p in "${PLATFORMS[@]}"; do
  ext=""; [[ "$p" == windows-* ]] && ext=".exe"
  cp "$DIST/$p/$TOOL$ext" "$STAGE/$TOOL-$p$ext"
done
[[ "$TOOL" == critique ]] && cp "${vsix[0]}" "$STAGE/"
(cd "$STAGE" && sha256sum -- * >SHA256SUMS)
printf '%s\n' "$notes" >"$STAGE.notes"
trap 'rm -rf "$STAGE" "$STAGE.notes"' EXIT

echo "Release $TAG from $(git rev-parse --short HEAD), assets:"
(cd "$STAGE" && cat SHA256SUMS)

if [[ $DRY_RUN -eq 1 ]]; then
  echo "Dry run: would run"
  echo "  git tag $TAG && git push origin $TAG"
  echo "  gh release create $TAG --verify-tag --title '$TOOL $VERSION' --notes-file <CHANGELOG section> <assets>"
  exit 0
fi

git tag "$TAG"
git push origin "$TAG"
gh release create "$TAG" --verify-tag --title "$TOOL $VERSION" \
  --notes-file "$STAGE.notes" "$STAGE"/*
echo "Released $TAG. Next: task update-tap TOOL=$TOOL VERSION=$VERSION"
