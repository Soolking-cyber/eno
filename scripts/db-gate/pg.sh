#!/usr/bin/env bash
# A throwaway Postgres 17 for the Rust database tests: port 5517, loopback only, data in memory, gone when it stops.
# With ENO_DB_GATE_NATIVE=1 the server runs already (a CI service) and `start` only sets it up.
#   scripts/db-gate/pg.sh start | stop | psql [database] [args…]
set -euo pipefail
. "$(dirname "$0")/lib.sh"

case "${1:-}" in
  start)
    if [ "${ENO_DB_GATE_NATIVE:-}" != 1 ] && [ -z "$(docker ps -q -f "name=^$CONTAINER\$")" ]; then
      # No passwords: loopback only, synthetic rows only, and the role tests switch logins.
      # The settings are production's as far as they change a plan or a value.
      docker run -d --rm --pull never --name "$CONTAINER" --memory 2g --shm-size 512m --tmpfs /var/lib/postgresql/data:rw,size=1500m \
        -p "127.0.0.1:$GATE_PORT:5432" -e POSTGRES_HOST_AUTH_METHOD=trust --log-opt max-size=10m postgres:17 \
        -c timezone=UTC -c extra_float_digits=0 -c max_connections=100 -c random_page_cost=1.1 -c jit=off \
        -c shared_buffers=384MB -c effective_cache_size=1GB -c maintenance_work_mem=128MB -c wal_level=minimal -c max_wal_senders=0 \
        -c max_wal_size=192MB -c min_wal_size=64MB -c shared_preload_libraries=pg_stat_statements -c pg_stat_statements.track_planning=on \
        -c logging_collector=on -c log_directory=log -c log_filename=gate.log >/dev/null
    fi
    for _ in $(seq 60); do psql_quick postgres -c 'select 1' >/dev/null 2>&1 && up=$((${up:-0} + 1)); [ "${up:-0}" -ge 3 ] && break; sleep 1; done
    if [ "${ENO_DB_GATE_NATIVE:-}" = 1 ]; then
      # Production's settings that change a value or a plan. A service container takes no arguments.
      for set in 'extra_float_digits = 0' "timezone = 'UTC'" 'random_page_cost = 1.1' 'jit = off'; do psql_quick postgres -c "alter system set $set"; done
      psql_quick postgres -Atc 'select pg_reload_conf()' >/dev/null
    fi
    psql_quick postgres -Atc 'select version()'
    ;;
  stop) [ "${ENO_DB_GATE_NATIVE:-}" = 1 ] || docker stop "$CONTAINER" ;;
  psql) shift; db="${1:-postgres}"; shift || true; psql_gate "$db" "$@" ;;
  *) echo "usage: $0 start|stop|psql [database] [args…]" >&2; exit 2 ;;
esac
