git init -q .
mkdir sub
printf '# A\n\nfirst {>> a <<}\n\nsecond {>> b <<}\n' > sub/a.md
$CMD_DZ_REVIEW list sub/a.md >/dev/null
