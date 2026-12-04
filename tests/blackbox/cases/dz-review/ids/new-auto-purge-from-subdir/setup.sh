git init -q .
mkdir sub
printf '# A\n\nfirst {>> a <<}\n\nsecond {>> b <<}\n' > sub/a.md
printf '{>> c <<}\n' > sub/b.md
$CMD_DZ_REVIEW list sub/a.md sub/b.md >/dev/null
# A new item in a.md: the next command writes the map, which runs the upkeep.
printf '# A\n\nfirst {>> a <<}\n\nsecond {>> b <<}\n\nthird {>> d <<}\n' > sub/a.md
