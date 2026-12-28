# Sourced by the db-gate scripts. Every connection goes to this machine on the gate's own port, or into the gate's own
# container: the scripts take no host, so none of them can reach another server by mistake.
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
GATE_HOME="${ENO_DB_GATE_HOME:-$HOME/.eno-db-gate}"
GATE_PORT="${ENO_DB_GATE_PORT:-5517}"
CONTAINER="${ENO_DB_GATE_CONTAINER:-eno-rust-db}" # another name and port for a second worktree
case "$GATE_PORT" in 5432 | 5433) echo "port $GATE_PORT belongs to another server" >&2; exit 1 ;; esac
case "$GATE_HOME/" in "$REPO"/*) echo "ENO_DB_GATE_HOME must be outside the repo" >&2; exit 1 ;; esac
mkdir -p "$GATE_HOME"

# A PG* variable of the shell must not redirect a connection.
unset PGHOST PGHOSTADDR PGPORT PGSERVICE PGUSER PGDATABASE PGPASSWORD PGOPTIONS DATABASE_URL DIRECT_URL

gate_url() { echo "postgresql://${2:-postgres}@127.0.0.1:$GATE_PORT/$1"; }

# psql_gate <database> [psql arguments]; a file comes in on stdin. The container's own psql matches the server; where the
# server is not our container (a CI service), ENO_DB_GATE_NATIVE=1 uses the machine's.
psql_gate() {
  local db="$1"; shift
  if [ "${ENO_DB_GATE_NATIVE:-}" = 1 ]; then
    psql -X -q -v ON_ERROR_STOP=1 "$(gate_url "$db")" "$@"
  else
    docker exec -i "$CONTAINER" psql -X -q -v ON_ERROR_STOP=1 -U postgres -d "$db" "$@"
  fi
}
psql_quick() { psql_gate "$@" </dev/null; }

# Builds $1 under a temporary name with the function $2, then freezes it as a template in place of the old one.
build_template() {
  local name="$1" build="$2" tmp="${1}_building"
  psql_quick postgres -c "drop database if exists $tmp" -c "create database $tmp template template0"
  "$build" "$tmp"
  psql_quick postgres -c "update pg_database set datistemplate = false where datname = '$name'"
  psql_quick postgres -c "drop database if exists $name" -c "alter database $tmp rename to $name" -c "alter database $name is_template true"
  psql_quick "$name" -Atc "select '$name: ' || count(*) || ' tables, ' || count(*) filter (where relrowsecurity) || ' with row security'
    from pg_class where relnamespace = 'public'::regnamespace and relkind = 'r'"
}
