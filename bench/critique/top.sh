#!/bin/sh
# Self time per function of a .cpuprofile: top.sh file.cpuprofile [N]
jq -r '. as $p | ($p.timeDeltas | add) as $total
  | [$p.nodes[] | {name: .callFrame.functionName, hits: (.hitCount // 0)}]
  | group_by(.name) | map({name: .[0].name, hits: (map(.hits) | add)})
  | (map(.hits) | add) as $all
  | sort_by(-.hits) | .[:'"${2:-25}"'][] | "\(.hits * 100 / $all | floor)%\t\(.name)"' "$1"
