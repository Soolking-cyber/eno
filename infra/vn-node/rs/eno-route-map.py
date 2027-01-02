#!/usr/bin/env python3
"""Reads rust/routes.toml for eno-route.sh. Changes nothing.

  eno-route-map.py map --port 3003 --on health,geo   the nginx file with these groups on (none by default)
  eno-route-map.py probes <group>                    one line per request that proves the switch: METHOD PATH STATUS, and `probe_has` if there is one
  eno-route-map.py may <group>                       refuses if the file says `on = false`; an address under /api/rs/ needs no flag
  eno-route-map.py list                              one line per group: NAME on|off OWNER

Exit 1, with the reason, when the file breaks a rule in its own header.
"""
import argparse
import functools
import os
import re
import sys
import tomllib
from pathlib import Path

HOST = "eno.vn"
NEXT = "127.0.0.1:3001"
READS = {"GET", "HEAD"}
METHODS = READS | {"POST", "PUT", "PATCH", "DELETE", "OPTIONS"}
# The guard (rust/crates/eno-guard) answers for these; everything else is a page or a file of Next's.
ROOTS = ("/api/", "/.well-known/", "/feeds/", "/sitemaps/")
# And the single files outside them that a Rust route answers, each by its whole address: never a prefix.
FILES = frozenset("/robots.txt /ads.txt /app-ads.txt /openapi.json /schemamap.xml /app /auth.md /md/auth /pricing.md /md/pricing "
                  "/feed.xml /schema-feed.jsonl /llms.txt /hcmc-teacher-cost-pay-index.csv /ask /webmcp.js "
                  "/sitemap.xml /listing-images "
                  "/agents.md /md/agents /index.md /md/index /llms-full.txt /md/llms-full /guides/llms.txt /md/llms-guides "
                  "/teach-in-vietnam/llms.txt /md/llms-teach /md/home /md/privacy /md/terms /md/not-found /md/twin".split())
# The way back of a sign-in, by its whole address too. Such a GET spends a code that is good once, so its group says `once`.
SIGN_IN = frozenset("/auth/callback /auth/confirm /auth/google/start /auth/google/callback "
                    "/auth/facebook/connect/start /auth/facebook/connect/callback".split())
SEGMENT = r"[A-Za-z0-9_~-][A-Za-z0-9._~-]*"
KEYS = {"name", "owner", "on", "methods", "paths", "once", "probe", "probe_status", "probe_has"}


REPO = Path(__file__).resolve().parents[3]


class Refused(Exception):
    pass


def segments(path):
    return path[1:].split("/")


def around(segment):
    """What stands before and after the `{…}` of a segment, as in `listings-{k}.xml` (before it a `-`) or `{file}`. None for a plain one."""
    found = re.fullmatch(r"([A-Za-z0-9_~][A-Za-z0-9._~-]*-)\{[a-z_]+\}([A-Za-z0-9._~-]*)|\{[a-z_]*\}", segment)
    return found and (found[1] or "", found[2] or "")


def expression(segment):
    sides = around(segment)
    if sides is None:
        return re.escape(segment)
    return SEGMENT if sides == ("", "") else f"{re.escape(sides[0])}[A-Za-z0-9._~-]+{re.escape(sides[1])}"


def pattern(path):
    return "/" + "/".join(expression(s) for s in segments(path))


def overlap(a, b):
    """Could one address match both?"""
    def fits(x, y):
        p, q = around(x), around(y)
        if p and q:
            return all(m.startswith(n) or n.startswith(m) for m, n in ((p[0], q[0]), (p[1][::-1], q[1][::-1])))
        return re.fullmatch(expression(x), y) if p else re.fullmatch(expression(y), x)
    a, b = segments(a), segments(b)
    return len(a) == len(b) and all(fits(x, y) for x, y in zip(a, b))


def own(address, paths):
    return address.startswith("/") and any(overlap(address, p) for p in paths)

def check(group):
    name = group.get("name")
    if not isinstance(name, str) or not re.fullmatch(r"[a-z][a-z0-9-]*", name):
        raise Refused(f"a group is called {name!r}: lower-case letters, digits and - only")
    unknown = group.keys() ^ KEYS
    if unknown - {"probe", "probe_status", "probe_has", "except", "once"}:
        raise Refused(f"{name}: missing or unknown keys: {', '.join(sorted(unknown))}")
    if not isinstance(group["on"], bool) or not re.fullmatch(r"[a-z][a-z0-9-]*", str(group["owner"])):
        raise Refused(f"{name}: `on` is true or false, `owner` one word")
    methods, paths = group["methods"], group["paths"]
    if not methods or len(set(methods)) != len(methods) or not METHODS.issuperset(methods):
        raise Refused(f"{name}: methods {methods}")
    if not paths:
        raise Refused(f"{name}: no paths")
    for path in paths:
        fine = (path.startswith(ROOTS) or path in FILES or path in SIGN_IN) and all(
            re.fullmatch(SEGMENT, s) or ("{}" not in s and around(s)) or (i == 0 and s == ".well-known") for i, s in enumerate(segments(path))
        )
        if not fine:
            raise Refused(f"{name}: {path!r} is not a path this map can hold")
    left_out = group.get("except", [])
    if not isinstance(left_out, list) or not all(isinstance(a, str) and "{" not in a and a not in paths and own(a, [p for p in paths if "{" in p]) for a in left_out):
        raise Refused(f"{name}: `except` lists plain addresses that a pattern of the group would take")
    once = group.get("once", False)
    if not isinstance(once, bool) or (not once and SIGN_IN.intersection(paths)):
        raise Refused(f"{name}: `once` is true or false, and true for {', '.join(sorted(SIGN_IN.intersection(paths))) or 'what spends a code'}")
    # Next answers a HEAD by running its GET. Left there, the HEAD of a mail program would spend the code.
    if once and not READS.issubset(methods):
        raise Refused(f"{name}: a group with `once` names GET and HEAD, both")
    probe = group.get("probe")
    if ("GET" in methods) != (probe is not None):
        raise Refused(f"{name}: a probe is needed with GET, and only then")
    if probe is not None:
        if not re.fullmatch(r"[A-Za-z0-9/._~?&=%-]+", probe) or not any(re.fullmatch(pattern(p), probe.split("?")[0]) for p in paths) or probe.split("?")[0] in left_out:
            raise Refused(f"{name}: the probe {probe!r} is not one of its own addresses")
    if (has := group.get("probe_has")) is not None:
        if probe is None or not isinstance(has, str) or not has.strip() or not has.isprintable():
            raise Refused(f"{name}: `probe_has` is one line of text, and only beside a probe")
        try:
            re.compile(has)
        except re.error as error:
            raise Refused(f"{name}: `probe_has` {has!r} is no expression: {error}")
    if "probe_status" in group and (group["probe_status"] not in (302, 307, 400, 401, 405) or probe is None or has is None):
        raise Refused(f"{name}: `probe_status` is 401, the refusal of a guest, 400, of a GET that names nothing or nobody, 405, of a GET, 307, the way on from a sign-in without its code, or 302, the way of a button to another site, beside a probe and the words of `probe_has`; without it 200")
    if not probes(group):
        raise Refused(f"{name}: no request could prove that a switch worked")


def answers(file):
    """The methods a route file of Next's answers. One written in a way this does not read answers all of them."""
    text = file.read_text(encoding="utf-8")
    if re.search(r"^export\s*[{*]", text, re.M):
        return METHODS
    found = set(re.findall(r"^export\s+(?:const|let|(?:async\s+)?function)\s+([A-Z]+)\b", text, re.M)) & METHODS
    return (found | READS if "GET" in found else found) or METHODS


@functools.cache
def of_next():
    """Each route file of Next's with its address, `{}` for a part that varies. Read once: with many groups the walk was most of the time."""
    app = REPO / "src/app"
    return [(file, "/" + "/".join("{}" if s.startswith("[") else s for s in file.parent.relative_to(app).parts if not s.startswith("(")))
            for file in app.glob("**/route.ts*")]


def beside(paths, methods):
    """Next's own routes that a `{…}` of these paths would take with it, for a method they answer. Rust would answer 404 for them, and nginx
    does not go on to Next after a 404."""
    # `listings-{k}.xml` is a part of Next's `[file]`.
    plain = {"/" + "/".join("{}" if around(s) else s for s in segments(path)) for path in paths}
    found = set()
    for file, route in of_next():
        if route not in plain and any(overlap(route, path) for path in paths if "{" in path) and answers(file).intersection(methods):
            found.add(route)
    return sorted(found)


def load(file):
    groups = tomllib.loads(file.read_text(encoding="utf-8")).get("group", [])
    taken = []
    for group in groups:
        check(group)
        left_out = set(group.get("except", []))
        if missed := [route for route in beside(group["paths"], group["methods"]) if route not in left_out]:
            raise Refused(f"{group['name']}: its patterns also take {', '.join(missed)}: port and list them in this group, name them under `except`, or leave the pattern out")
        for method in group["methods"]:
            for path in group["paths"]:
                for other, m, p, theirs in taken:
                    # A pattern does not take what its group leaves out.
                    if p in left_out or path in theirs:
                        continue
                    # Inside one group it does no harm: both go to the same place.
                    if m == method and overlap(p, path) and (other != group["name"] or p == path):
                        raise Refused(f"{method} {path} is in {group['name']} and, as {p}, in {other}")
                taken.append((group["name"], method, path, left_out))
    names = [g["name"] for g in groups]
    if len(set(names)) != len(names):
        raise Refused("two groups have one name")
    return {g["name"]: g for g in groups}


def pick(groups, names):
    missing = [n for n in names if n not in groups]
    if missing:
        raise Refused(f"no such group in routes.toml: {', '.join(missing)}")
    return [groups[n] for n in names]


def example(path):
    return re.sub(r"{[a-z_]+}", "probe", path)


def nginx_map(groups, port, on):
    lines = []
    for group in pick(groups, on):
        # For eno-route.sh: what it asks a container for before it sends it this map, and what it purges at the edge. Not OPTIONS: the
        # guard answers that, not a route.
        asked = " ".join(m for m in group["methods"] if m != "OPTIONS")
        lines += [f"  # route {group['name']} {path} {asked}" for path in group["paths"]]
        paths = "|".join(pattern(p) for p in group["paths"])
        # What a pattern would take and the group leaves out: it goes where the line of its own group sends it, or to Next.
        left_out = "".join(rf"(?!{re.escape(a)}(?:\?|$))" for a in group.get("except", []))
        reads = "eno_rs_once" if group.get("once") else "eno_rs_read"
        for upstream, methods in ((reads, READS.intersection(group["methods"])), ("eno_rs_write", set(group["methods"]) - READS)):
            if methods:
                lines.append(f'  "~^{re.escape(HOST)} (?:{"|".join(sorted(methods))}) {left_out}(?:{paths})(?:\\?|$)" {upstream};   # {group["name"]}')
    rows = "\n".join(lines) or "  # every group is off: all of it goes to Next"
    return f"""# GENERATED by infra/vn-node/rs/eno-route.sh from rust/routes.toml. Do not edit: the script reads the next line back.
# eno-route port={port} on={",".join(on)}

# Rust down or silent for too long (eno-rs-location.conf): a GET or HEAD goes to Next. Anything else goes there only when no connection
# was made, and else gets nginx's 502 or 504, because the first server may already have done the work. A read that spends something is
# treated like a write.
upstream eno_rs_read {{
  server 127.0.0.1:{port} max_fails=0;
  server {NEXT} backup max_fails=0;
}}
upstream eno_rs_write {{
  server 127.0.0.1:{port} max_fails=0;
}}
upstream eno_rs_once {{
  server 127.0.0.1:{port} max_fails=0;
}}

# The raw request line, so that only the plain spelling of an address leaves Next. Empty = Next.
map "$host $request_method $request_uri" $eno_rs {{
  default "";
{rows}
}}

# Which server answered, told only to a probe from this machine: whatever comes through Cloudflare carries CF-Ray.
map "$remote_addr|$http_cf_ray|$http_x_eno_probe" $eno_rs_probe {{
  default "";
  "127.0.0.1||1" $upstream_addr;
}}

# The last word of a log line of eno-rs-location.conf, for eno-deploy-watch.py: whose answer it was. `stand-in` is Next's, after Rust failed:
# as the second server of a read, or after a write for which there was no connection. What Rust handed on had one, and is Next's.
map "$upstream_addr|$upstream_bytes_sent" $eno_rs_by {{
  default next;
  "~:(3003|3013)\\|" rust;
  "~:(3003|3013), " stand-in;
  "~:(3003|3013) : [^|]*\\|0 : " stand-in;
}}
# The format `eno` of eno.conf (what an access log keeps is decided there), and that word.
log_format eno_rs '$remote_addr - $remote_user [$time_local] "$request_method $eno_log_path$eno_log_q$eno_log_rsc$eno_log_page$eno_log_category$eno_log_subcategory$eno_log_lang$eno_log_sort$eno_log_limit$eno_log_offset$eno_log_w$eno_log_list$eno_log_utm_source$eno_log_utm_medium$eno_log_utm_campaign $server_protocol" $status $body_bytes_sent "$eno_log_ref" "$http_user_agent" eno-rs=$eno_rs_by';
"""


def may(group):
    """`on = true` is what makes CI and the deploy gate hold Next to Rust's rules. An address of Rust's own has no counterpart to differ from."""
    if not group["on"] and not all(path.startswith("/api/rs/") for path in group["paths"]):
        raise Refused(f"{group['name']} has `on = false`")


def probes(group):
    out = [f"GET {group['probe']} {group.get('probe_status', 200)} {group.get('probe_has', '')}".rstrip()] if "probe" in group else []
    if group.get("once"):
        # With words, so that the container is asked before any visitor is sent there.
        out += [f"HEAD {example(path)} 405 ^HTTP/[0-9.]+ 405" for path in group["paths"]]
    # A write is only proved to arrive; whether the route is there, eno-route.sh asks the container. It sends the write with a foreign
    # Origin and without the edge secret, so the guard of either server refuses it before any route runs.
    for method in group["methods"]:
        if method not in READS and method != "OPTIONS":
            out += [f"{method} {example(path)} 403" for path in group["paths"] if path.startswith("/api/")]
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("what", choices=["map", "probes", "list", "may"])
    parser.add_argument("group", nargs="?")
    parser.add_argument("--port", type=int, choices=[3003, 3013], default=3003)
    parser.add_argument("--on", default="")
    args = parser.parse_args()
    groups = load(Path(os.environ.get("ENO_ROUTES", REPO / "rust/routes.toml")))
    if args.what == "map":
        text = nginx_map(groups, args.port, [n for n in args.on.split(",") if n])
    elif args.what == "list":
        text = "".join(f"{g['name']} {'on' if g['on'] else 'off'} {g['owner']}\n" for g in groups.values())
    elif args.what == "may":
        may(*pick(groups, [args.group]))
        text = ""
    else:
        [group] = pick(groups, [args.group])
        text = "".join(p + "\n" for p in probes(group))
    sys.stdout.write(text)


try:
    main()
except (Refused, OSError, tomllib.TOMLDecodeError) as error:
    sys.exit(f"routes.toml: {error}")
