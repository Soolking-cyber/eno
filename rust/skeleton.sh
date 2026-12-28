#!/bin/sh
# What is left of the skeleton, per crate: `todo!()`, empty types, tables only named, and the lint exceptions.
# With --done it fails while anything is left; without, it only counts.
set -eu
cd "$(dirname "$0")/crates"
left=0
for crate in *; do
  files=$(find "$crate" -name '*.rs')
  bodies=$(cat $files | grep -v '^ *//' | grep -c 'todo!()' || true)
  # Types without their fields (a marked one counts twice), fields without a known type, and tables that so far are only named.
  empty=$(cat $files | grep -cE '^ */// Its [a-z]+ belong to the unit|^//! Others also import|^ */// The note gives no type for|^pub trait [A-Za-z0-9]+(: [A-Za-z +]+)? [{][}]$|^pub (struct|enum) [A-Za-z0-9]+ ?([(][)])?([{][}]|;)$' || true)
  # Files that so far have only their first line.
  for file in $files; do grep -qvE '^ *(//.*)?$' "$file" || empty=$((empty + 1)); done
  allowed=$(cat $files | grep -c '^#!\[allow(.*clippy::todo' || true)
  [ "$bodies$empty$allowed" = 000 ] && continue
  echo "$crate: $bodies bodies, $empty empty types and lists, $allowed exceptions"
  left=$((left + bodies + empty + allowed))
done
echo "left: $left"
[ "${1:-}" != --done ] || [ "$left" = 0 ]
