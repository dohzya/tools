printf '{>> a <<}\n' > doc.md
printf '{>> gone <<}\n' > other.md
$CMD_DZ_REVIEW list doc.md other.md >/dev/null
rm other.md
printf '{>> a <<}\n\n{>> b <<}\n' > doc.md
