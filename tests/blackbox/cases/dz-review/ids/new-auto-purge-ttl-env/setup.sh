printf '# T\n\nfirst {>> a <<}\n\nsecond {>> b <<}\n' > doc.md
$CMD_DZ_REVIEW list doc.md >/dev/null
printf '# T\n\nfirst {>> a <<}\n' > doc.md
# second is orphaned one day after its creation.
CRITIQUE_NOW=1767312000 $CMD_DZ_REVIEW list doc.md >/dev/null
# A new item: the next command writes the map, which runs the purge.
printf '# T\n\nfirst {>> a <<}\n\nOther paragraph.\n\nthird {>> c <<}\n' > doc.md
