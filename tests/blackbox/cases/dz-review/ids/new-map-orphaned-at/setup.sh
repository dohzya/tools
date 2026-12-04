printf '# T\n\nfirst {>> a <<}\n\nsecond {>> b <<}\n' > doc.md
$CMD_DZ_REVIEW list doc.md >/dev/null
printf '# T\n\nfirst {>> a <<}\n' > doc.md
