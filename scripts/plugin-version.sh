#!/usr/bin/env bash
# Usage: plugin-version.sh            check that the plugin manifests agree
#        plugin-version.sh X.Y.Z      set the version in all of them
# Claude and Codex only update an installed plugin when its version changes.
set -euo pipefail
cd "$(dirname "$0")/.."

# file<TAB>jq path of each version field
FIELDS=(
  $'plugins/tools/.claude-plugin/plugin.json\t.version'
  $'plugins/tools/.codex-plugin/plugin.json\t.version'
  $'.claude-plugin/marketplace.json\t.metadata.version'
  $'.claude-plugin/marketplace.json\t(.plugins[] | select(.name == "tools") | .version)'
)

if [[ $# -gt 1 ]] || [[ $# -eq 1 && ! "$1" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "usage: $0 [X.Y.Z]" >&2
  exit 2
fi

if [[ $# -eq 1 ]]; then
  for f in "${FIELDS[@]}"; do
    file=${f%%$'\t'*} path=${f#*$'\t'}
    tmp=$(jq --arg v "$1" "$path = \$v" "$file")
    printf '%s\n' "$tmp" >|"$file"
  done
fi

versions=()
status=0
for f in "${FIELDS[@]}"; do
  file=${f%%$'\t'*} path=${f#*$'\t'}
  v=$(jq -r "$path // \"missing\"" "$file")
  [[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || {
    echo "$file $path is not X.Y.Z: $v" >&2
    status=1
  }
  versions+=("$v")
done
if [[ $(printf '%s\n' "${versions[@]}" | sort -u | wc -l) -ne 1 ]]; then
  echo "plugin versions differ:" >&2
  for i in "${!FIELDS[@]}"; do
    echo "- ${FIELDS[$i]/$'\t'/ } = ${versions[$i]}" >&2
  done
  status=1
fi
[[ $status -eq 0 ]] && echo "Plugin metadata versions are consistent (${versions[0]})"
exit $status
