#!/bin/sh
# Runs record.ts in the live image's own Bun (the digest is read from the Dockerfile's runner stage), offline.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
image=$(sed -n 's/^FROM \(oven\/bun:[^ ]*\) AS runner$/\1/p' "$root/Dockerfile")
[ -n "$image" ] || { echo "no bun runner image in the Dockerfile" >&2; exit 1; }
out="$root/rust/crates/js-compat/fixtures"
mode=rw
case "${1:-}" in
  --full) out="$root/rust/target/js-compat-full"; mkdir -p "$out" ;;
  --check) mode=ro ;;
  '') mkdir -p "$out" ;;
  *) echo "usage: record.sh [--full | --check]" >&2; exit 2 ;;
esac
exec docker run --rm --network none -e TZ=UTC -v "$root/scripts/fixtures/js-compat:/rec:ro" -v "$out:/out:$mode" \
  "$image" bun /rec/record.ts /out ${1:+"$1"}
