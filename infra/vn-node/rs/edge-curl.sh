# shellcheck shell=bash
# Sourced by eno-rs-deploy.sh and eno-route.sh. curl with the edge secret of the Rust container, which goes in on stdin: never in
# the process list, never printed.
edge_curl(){
  local secret
  secret=$(sed -n 's/^EDGE_SECRET=//p' "$ENO_RS_ENV_FILE" | tail -1)
  if [ -z "$secret" ]; then echo "  [XX] EDGE_SECRET is not set in $ENO_RS_ENV_FILE" >&2; return 1; fi
  # As Next's own env file writes it: no quotes. A quoted or escaped one would not match in the container either.
  case $secret in *[\"\'\\\ ]*) echo "  [XX] EDGE_SECRET in $ENO_RS_ENV_FILE holds a quote, a space or a backslash" >&2; return 1;; esac
  printf 'header = "x-eno-edge: %s"\n' "$secret" | curl --config - "$@"
}
