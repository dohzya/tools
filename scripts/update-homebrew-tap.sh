#!/usr/bin/env bash
set -euo pipefail

# Update a Homebrew formula from a published GitHub release, then copy it to
# the tap and commit it there.
#
# Usage: scripts/update-homebrew-tap.sh <tool> <version> [--no-tap]
#   tool: worklog | markdown-surgeon | recap | critique
#   --no-tap: only update homebrew/Formula/<tool>.rb in this repo
#   TAP_DIR=<dir> overrides the tap checkout (default ~/bin/share/homebrew-tools)
#   RELEASE_BASE_URL overrides https://github.com/dohzya/tools/releases/download
#
# Checksums come from the binaries downloaded from the release (never from
# local builds) and must match the release's SHA256SUMS.

TOOL="${1:-}"
VERSION="${2:-}"
NO_TAP=0
case "${3:-}" in
  "") ;;
  --no-tap) NO_TAP=1 ;;
  *) echo "Usage: $0 <tool> <version> [--no-tap]" >&2; exit 2 ;;
esac

if [[ -z "$TOOL" || -z "$VERSION" ]]; then
  echo "Usage: $0 <tool> <version> [--no-tap]" >&2
  echo "Example: $0 worklog 0.22.0" >&2
  exit 2
fi

# The Deno formula each Rust formula replaces: copied to the tap with it, so
# the tap gets their deprecation together with the new formula.
case "$TOOL" in
  worklog) LEGACY=wl ;;
  markdown-surgeon) LEGACY=md ;;
  critique) LEGACY=dz-review ;;
  recap) LEGACY="" ;;
  *) echo "Error: tool must be worklog, markdown-surgeon, recap or critique" >&2; exit 2 ;;
esac
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Error: version must be X.Y.Z, got '$VERSION'" >&2
  exit 2
fi

REPO_ROOT=$(git rev-parse --show-toplevel)
cd "$REPO_ROOT"
FORMULA="homebrew/Formula/$TOOL.rb"
TAG="$TOOL-v$VERSION"
BASE_URL="${RELEASE_BASE_URL:-https://github.com/dohzya/tools/releases/download}/$TAG"
TAP_DIR="${TAP_DIR:-$HOME/bin/share/homebrew-tools}"
PLATFORMS=(darwin-arm64 linux-arm64 linux-x86_64)

if [[ $NO_TAP -eq 0 && ! -d "$TAP_DIR/.git" ]]; then
  echo "Error: no Homebrew tap checkout at $TAP_DIR (set TAP_DIR)" >&2
  echo "Clone it: git clone https://github.com/dohzya/homebrew-tools.git $TAP_DIR" >&2
  exit 1
fi

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi |
    awk '{print $1}'
}

TEMP_DIR=$(mktemp -d)
trap 'rm -rf "$TEMP_DIR"' EXIT

echo "Downloading $TAG assets..."
curl -fsSL "$BASE_URL/SHA256SUMS" -o "$TEMP_DIR/SHA256SUMS"
for p in "${PLATFORMS[@]}"; do
  asset="$TOOL-$p"
  curl -fsSL "$BASE_URL/$asset" -o "$TEMP_DIR/$asset"
  sum=$(sha256 "$TEMP_DIR/$asset")
  listed=$(awk -v a="$asset" '$2 == a {print $1}' "$TEMP_DIR/SHA256SUMS")
  if [[ "$sum" != "$listed" ]]; then
    echo "Error: $asset checksum $sum differs from SHA256SUMS (${listed:-missing})" >&2
    exit 1
  fi
  echo "  $asset $sum"
  # Plain variables: macOS ships bash 3.2, without associative arrays.
  printf -v "SUM_${p//-/_}" %s "$sum"
done

# Every sha256 line carries a "# <platform>" comment: the script finds the
# lines through it.
sed -E -i.bak \
  -e "s/^(  version )\"[^\"]*\"/\1\"$VERSION\"/" \
  -e "s#/download/$TOOL-v[0-9.]+/#/download/$TAG/#" \
  -e "s/sha256 \"[0-9a-f]{64}\" # darwin-arm64$/sha256 \"$SUM_darwin_arm64\" # darwin-arm64/" \
  -e "s/sha256 \"[0-9a-f]{64}\" # linux-arm64$/sha256 \"$SUM_linux_arm64\" # linux-arm64/" \
  -e "s/sha256 \"[0-9a-f]{64}\" # linux-x86_64$/sha256 \"$SUM_linux_x86_64\" # linux-x86_64/" \
  "$FORMULA"
rm -f "$FORMULA.bak"

for p in "${PLATFORMS[@]}"; do
  var="SUM_${p//-/_}"
  grep -q "sha256 \"${!var}\" # $p\$" "$FORMULA" ||
    { echo "Error: $FORMULA: no sha256 line for $p updated" >&2; exit 1; }
done
[[ $(grep -c "/download/$TAG/" "$FORMULA") -eq ${#PLATFORMS[@]} ]] ||
  { echo "Error: $FORMULA: expected ${#PLATFORMS[@]} URLs on $TAG" >&2; exit 1; }
echo "Updated $FORMULA"

if [[ $NO_TAP -eq 1 ]]; then
  exit 0
fi

files=("Formula/$TOOL.rb")
cp "$FORMULA" "$TAP_DIR/Formula/$TOOL.rb"
if [[ -n "$LEGACY" ]]; then
  cp "homebrew/Formula/$LEGACY.rb" "$TAP_DIR/Formula/$LEGACY.rb"
  files+=("Formula/$LEGACY.rb")
fi

cd "$TAP_DIR"
git add "${files[@]}"
if git diff --cached --quiet; then
  echo "Tap already up to date"
  exit 0
fi
git commit -m "chore($TOOL): bump to v$VERSION"
git push origin main

echo ""
echo "Tap updated. Install or upgrade with:"
echo "  brew update && brew upgrade $TOOL || brew install $TOOL"
