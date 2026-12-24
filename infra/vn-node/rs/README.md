# The Rust service on the server

| File | Does |
|---|---|
| `eno-rs-deploy.sh` | puts the image CI built into the idle container (slot a = 3003, b = 3013), checks it, tells nginx, keeps the old one for `--rollback` |
| `eno-route.sh` | sends a group of addresses to Rust, or back to Next |
| `../../../rust/routes.toml` | the groups. Everything is off |
| `eno-route-map.py` | `routes.toml` → the nginx map (needs Python 3.11 or newer) |
| `eno-rs-map.off.conf` | the map with nothing on; `all-off` installs it as it is |
| `eno-rs-route.conf` | what one line inside `location /` includes |

    bash infra/vn-node/rs/eno-route.sh status
    bash infra/vn-node/rs/eno-route.sh on health
    bash infra/vn-node/rs/eno-route.sh off health
    bash infra/vn-node/rs/eno-route.sh all-off        # works without Python, routes.toml, the secret or a running Rust server

Only the host `eno.vn` is mapped, only the plain spelling of an address, and only the methods a group names. When Rust is down a GET or
HEAD goes to Next. A write gets a 502 and is never sent twice.

After a reload the script waits up to 120 seconds for the nginx workers from before it, then purges the addresses of the old and the
new map (at once too, if one is still busy after 5 seconds). Exit code 3 (also from `eno-rs-deploy.sh`) means: switched, but a purge is still owed, because it failed or an old worker was
still answering. Run `eno-route.sh purge` a few minutes later; `status` shows whether one is owed.

`on` and `slot` first ask the container itself, with the method `PROBE`, for every path the map sends it. So a route's 405 must keep axum's
`Allow` header, at least for a method nobody uses; without it the group cannot be switched on.
A rollback to a release that lacks a route of a group that is on is refused for the same reason: switch the group off first.

Tests: `bash eno-rs-deploy.test.sh`, and `python3 -B test_route.py` (a real nginx with `../nginx/eno.conf`, stub servers, no root).

## First installation, by a person, once

The server's `eno.conf` is not the same as `../nginx/eno.conf`. ⛔ Never copy the repo's file over it. One line is added to it by hand.

Look first, and stop if an answer differs:

1. `diff /etc/nginx/sites-enabled/eno.conf <checkout>/infra/vn-node/nginx/eno.conf`: know every line. Both `location / {` blocks (server
   `eno.vn www.eno.vn` and server `*.eno.vn`) must have `proxy_pass http://127.0.0.1:3001;` and no `if` or `set` of their own. If a live
   line is not in the repo, bring it to the repo first, so that `test_route.py` runs with it.
2. `nginx -T 2>/dev/null | grep -nE 'conf.d/|sites-enabled/|eno_rs|X-Eno-Served'`: `conf.d/*.conf` is included at http level, and no `eno_rs` exists yet.
3. `nginx -T 2>/dev/null | grep -n 8181`: the plain listener `127.0.0.1:8181` is on the server for `eno.vn www.eno.vn` and on the one for `*.eno.vn`. The probes use it.
4. `curl -sI -H 'Host: eno.vn' http://127.0.0.1:8181/api/geo`: answers with Next's 403. If it redirects or goes elsewhere, the probes cannot work.
5. `grep -rn 'real_ip_header\|set_real_ip_from 127' /etc/nginx/`: a request from this machine without `CF-Connecting-IP` must keep the address 127.0.0.1.
6. `ss -ltnp | grep -E ':(3003|3013) '`: free, or our own containers.
7. `nginx -v` (tested with 1.31 on a Mac; CI runs Ubuntu's), `python3 --version` (3.11 or newer), `command -v flock curl gh pgrep lsof`, and `/run/nginx.pid`
   names the nginx master. Without `lsof` an old worker counts as busy until it is gone, and Realtime's websockets keep it for hours.
8. `/opt/eno/secrets/eno-rs.env`, mode 600, holds these lines with exactly the values the Next container runs with, no quotes:
   `EDGE_SECRET=…` and `NEXT_PUBLIC_APP_REVIEW_GATES=…` (nothing after `=` when Next was built with none). ⚠️ The second one is a build value
   of Next: read it from the build's env, not from the running container. Without both lines the container does not start. After a change of either: deploy `--again`.
9. `/opt/eno/secrets/cf-token` may purge the zone eno.vn (the nightly purge uses it), by prefix too: step 5 below shows it.

Then:

1. Deploy a Rust release (`eno-rs-deploy.sh --expect=<commit>`). It says that nginx has no route map yet.
2. `cp -a /etc/nginx/sites-enabled/eno.conf /root/eno.conf.before-rs`, then
   `install -m 644 eno-rs-map.off.conf /etc/nginx/conf.d/eno-rs-map.conf` and `install -m 644 eno-rs-route.conf /etc/nginx/snippets/eno-rs-route.conf`.
3. In both `location / {` blocks add as the last line: `include /etc/nginx/snippets/eno-rs-route.conf;`
4. `nginx -t`, then `systemctl reload nginx`. Compare the headers of a page and of `/api/geo` with those from before.
   Undo: put `/root/eno.conf.before-rs` back, remove the file from `conf.d`, `nginx -t`, reload.
5. `eno-route.sh on health`, `eno-route.sh off health`. Both must end with code 0 and `edge purged`.
6. `bash infra/vn-node/nginx/check-static-boundary.sh /etc/nginx/sites-enabled/eno.conf`, and copy the two new lines into `../nginx/eno.conf` in the repo.
