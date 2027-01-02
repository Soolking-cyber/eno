#!/usr/bin/env python3
"""eno-route.sh against a real nginx with this repo's eno.conf, in front of stub servers on ports 4xxxx.

  python3 -B infra/vn-node/rs/test_route.py      needs nginx (or its path in ENO_TEST_NGINX) and curl; touches nothing outside a temporary folder
"""
import fcntl
import importlib.util
import json
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from http.client import HTTPConnection
from pathlib import Path

HERE = Path(__file__).resolve().parent
NGINX_DIR = HERE.parent / "nginx"
SECRET = "s3cret"
# The ports of the server, moved out of the way of anything that runs here. The scripts are tested as copies with these ports.
PORTS = {"3001": "43001", "3003": "43003", "3013": "43013", "3011": "43011", "8000": "48000", "4321": "44321", "8181": "48181"}
ENTRY = 48181
NEXT_GEOCODE = '"/api/geocode/{what}", "/api/geocode/search", "/api/geocode/suggest"'
INCLUDE = "    include /etc/nginx/snippets/eno-rs-route.conf;\n"
INCLUDE_LOCATION = "  include /etc/nginx/snippets/eno-rs-location.conf;\n"
NGINX = os.environ.get("ENO_TEST_NGINX") or shutil.which("nginx")

ROUTES = """
[[group]]
name = "demo"
owner = "test"
on = true
methods = ["GET", "HEAD", "OPTIONS"]
paths = ["/api/demo", "/api/demo/{id}/x", "/.well-known/demo"]
probe = "/api/demo?probe=1"

[[group]]
name = "demo-write"
owner = "test"
on = true
methods = ["POST", "DELETE"]
paths = ["/api/demo", "/api/hang"]

[[group]]
name = "hang"
owner = "test"
on = true
methods = ["GET"]
paths = ["/api/hang"]
probe = "/api/hang?fine"

[[group]]
name = "picky"
owner = "test"
on = true
methods = ["GET"]
paths = ["/api/picky"]
probe = "/api/picky"
probe_has = 'x-count: [1-9]|"good": *true|\\$\\(touch [a-z]+\\) \\*'

[[group]]
name = "partner"
owner = "test"
on = true
methods = ["GET"]
paths = ["/api/v1/shop"]
probe = "/api/v1/shop"
probe_status = 401
probe_has = "Invalid or revoked"

[[group]]
name = "chat"
owner = "test"
on = true
methods = ["POST"]
paths = ["/api/conversations/{id}/messages"]

[[group]]
name = "thread"
owner = "test"
on = true
methods = ["GET", "HEAD"]
paths = ["/api/conversations/{id}"]
except = ["/api/conversations/unread"]
probe = "/api/conversations/probe"

[[group]]
name = "begin"
owner = "test"
on = true
methods = ["POST"]
paths = ["/api/conversations"]

[[group]]
name = "everyday"
owner = "test"
on = true
methods = ["POST"]
paths = ["/api/push/subscribe"]

[[group]]
name = "cases"
owner = "test"
on = true
methods = ["POST"]
paths = ["/api/disputes/{id}/messages"]

[[group]]
name = "person"
owner = "test"
on = true
methods = ["PATCH"]
paths = ["/api/profile"]

[[group]]
name = "shop"
owner = "test"
on = true
methods = ["PATCH"]
paths = ["/api/seller"]

[[group]]
name = "guide"
owner = "test"
on = true
methods = ["GET", "HEAD"]
paths = ["/api/concierge/config"]
probe = "/api/concierge/config"

[[group]]
name = "staff"
owner = "test"
on = true
methods = ["GET", "HEAD"]
paths = ["/api/listings/{id}/goplus-link"]
probe = "/api/listings/probe/goplus-link"

[[group]]
name = "question"
owner = "test"
on = true
methods = ["GET", "HEAD"]
paths = ["/api/conversations/{id}/sale-question"]
probe = "/api/conversations/probe/sale-question"

[[group]]
name = "button"
owner = "test"
on = true
methods = ["GET", "HEAD"]
paths = ["/api/buy/{id}"]
probe = "/api/buy/probe"

[[group]]
name = "address"
owner = "test"
on = true
methods = ["POST"]
paths = ["/api/handle"]

[[group]]
name = "down"
owner = "test"
on = true
methods = ["DELETE"]
paths = ["/api/listings/{id}"]

[[group]]
name = "sold"
owner = "test"
on = true
methods = ["POST"]
paths = ["/api/listings/{id}/sold"]

[[group]]
name = "hidden"
owner = "test"
on = true
methods = ["GET", "HEAD"]
paths = ["/api/blocks"]
probe = "/api/blocks?only=ids"

[[group]]
name = "review"
owner = "test"
on = true
methods = ["DELETE"]
paths = ["/api/schools/{id}/review"]

[[group]]
name = "callback"
owner = "test"
on = true
once = true
methods = ["GET", "HEAD"]
paths = ["/auth/callback", "/auth/confirm"]
probe = "/auth/callback"
probe_status = 307
probe_has = "^location: .*auth_error="
"""

# Next or Rust: the same answer but for `x-stub`. Every request is written down as it arrived.
STUB = r'''
import socketserver, sys, json, os, time
name, port, log = sys.argv[1], int(sys.argv[2]), sys.argv[3]
class H(socketserver.StreamRequestHandler):
    def handle(self):
        line = self.rfile.readline().decode("latin-1").rstrip("\r\n")
        if not line: return
        method, path, _ = line.split(" ", 2)
        headers = {}
        while (h := self.rfile.readline().decode("latin-1").rstrip("\r\n")):
            k, v = h.split(":", 1); headers[k.lower()] = v.strip()
        body = self.rfile.read(int(headers.get("content-length", 0)))
        with open(log, "a") as f: f.write(json.dumps([name, method, path, headers, len(body)]) + "\n")
        if method == "PROBE":
            # As axum does for a path it has.
            allow = {"/api/demo": "GET,HEAD,POST,DELETE", "/api/demo/probe/x": "GET,HEAD", "/.well-known/demo": "GET,HEAD", "/api/hang": "GET,HEAD,POST,DELETE", "/api/old": "GET,HEAD", "/api/picky": "GET,HEAD", "/api/v1/shop": "GET,HEAD", "/api/conversations/probe/messages": "POST", "/auth/callback": "GET,HEAD", "/auth/confirm": "GET,HEAD"}.get(path)
            if os.path.exists(log + "." + name + ".read-only"): allow = "GET,HEAD"
            if os.path.exists(log + "." + name + ".no-x") and path.endswith("/x"): allow = None
            if headers.get("x-eno-edge") != "''' + SECRET + r'''" or not allow: self.wfile.write(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
            else: self.wfile.write(("HTTP/1.1 405 Method Not Allowed\r\nallow: %s\r\ncontent-length: 0\r\n\r\n" % allow).encode())
            return
        while path.endswith("?slow") and os.path.exists(log + ".hold"): time.sleep(0.02)
        # The two apps in trouble, one kind at a time: a status, or silence (after the headers with `late`).
        trouble = open(log + "." + name + ".trouble").read() if os.path.exists(log + "." + name + ".trouble") else ""
        if trouble == "silent" or (trouble == "silent reads" and method in ("GET", "HEAD")): time.sleep(60); return
        if trouble == "slow": time.sleep(2.5)
        if name != "next" and "x-hand-on" in headers:
            self.wfile.write(b"HTTP/1.1 200 OK\r\nx-accel-redirect: @eno_rs_to_next\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            return
        api = path.startswith("/api")
        status = "200 OK"
        if headers.get("origin", "https://eno.vn") != "https://eno.vn" or (api and headers.get("x-eno-edge") != "''' + SECRET + r'''"): status = "403 Forbidden"
        elif path == "/api/hang" and name != "next": return
        elif os.path.exists(log + "." + name + ".404"): status = "404 Not Found"
        if path == "/api/v1/shop" and status == "200 OK": status = "401 Unauthorized"
        if trouble[:1].isdigit() and status == "200 OK": status = trouble + " Trouble"
        text = name
        if path == "/api/v1/shop": text = "Invalid or revoked API key." if headers.get("authorization", "") == "Bearer eno_live_" + "0" * 32 else "Missing API key."
        if path == "/api/picky" and "x-real-ip" in headers and os.path.exists(log + "." + name + ".picky-nginx"): text = open(log + "." + name + ".picky-nginx").read()
        elif path == "/api/picky" and os.path.exists(log + "." + name + ".picky"): text = open(log + "." + name + ".picky").read()
        spends = open(log + ".head-spends").read() if os.path.exists(log + ".head-spends") else ""
        if path.startswith("/auth/") and method == "HEAD" and name != "next" and path.split("?")[0] != spends: status, text = "405 Method Not Allowed", ""
        if path.startswith("/auth/") and status == "200 OK": status, text = "307 Temporary Redirect", "Location: https://eno.vn/?auth_error=x|" + name
        extra = text.partition("|")[0] + "\\r\\n" if "|" in text else ""
        text = text.partition("|")[2] if "|" in text else text
        out = b"" if method == "HEAD" else text.encode()
        self.wfile.write(("HTTP/1.1 %s\r\nx-stub: %s\r\ncontent-type: text/html\r\ncontent-security-policy: %s\r\nset-cookie: a=1\r\nset-cookie: b=2\r\n"
            "x-nextjs-cache: HIT\r\ncache-control: public, max-age=5\r\n%scontent-length: %d\r\nconnection: close\r\n\r\n" % (status, name, "x" * 20000, extra, len(text))).encode() + out)
class S(socketserver.ThreadingTCPServer):
    allow_reuse_address = True; daemon_threads = True
S(("127.0.0.1", port), H).serve_forever()
'''

CURL = """#!/bin/bash
case "$*" in *api.cloudflare.com*) ;; *) exec {curl} "$@";; esac
while [ $# -gt 0 ]; do [ "$1" = --data ] && echo "$2" >> {dir}/purges; shift; done
grep -q 'Bearer test-token' || exit 9
if [ -e {dir}/purge-fails ]; then echo '{{"success": false}}'; else rm -f {dir}/edge/*; echo '{{"success": true}}'; fi
"""
# Stopping the containers: the stub servers in their place.
DOCKER = """#!/bin/bash
echo "$*" >> {dir}/docker
[ ! -e {dir}/docker-fails ] || exit 1
if [ "$1" = run ] && [ -e {dir}/docker-slow ]; then rm {dir}/docker-slow; sleep 25; fi
case "$*" in
  "inspect -f "*" eno-vn-app") echo sha256:serving; exit;;
  run*sha256:serving*listing-notes*) exit "$(cat {dir}/docker-serving 2>/dev/null || echo 0)";;
  run*eno-vn:prev*listing-notes*) exit "$(cat {dir}/docker-prev 2>/dev/null || echo 0)";;
esac
[ "$1" = stop ] && for name in "$@"; do case $name in eno-rs-*) kill -9 "$(cat {dir}/rust-${{name#eno-rs-}}.pid)";; esac; done
"""
FLOCK = """#!/usr/bin/env perl
use Fcntl ':flock';
my ($how, $end) = (LOCK_EX, 1e12);
while (($_ = shift) =~ /^-(.)/) { if ($1 eq 'n') { $end = 0 } elsif ($1 eq 's') { $how = LOCK_SH } elsif ($1 eq 'u') { $how = LOCK_UN } elsif ($1 eq 'w') { $end = time + shift } }
open(my $fd, '>&=', $_) or exit 1;
until (flock($fd, $how | LOCK_NB)) { exit 1 if time >= $end; select(undef, undef, undef, 0.05) }
"""


def moved(text):
    return re.sub(r"\b(" + "|".join(PORTS) + r")\b", lambda m: PORTS[m[1]], text)


class Route(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = Path(tempfile.mkdtemp(prefix="eno-route-", dir="/tmp"))
        cls.log = cls.dir / "requests"
        cls.stubs = {}
        cls.addClassCleanup(cls.clean_up)
        for name in ("bin", "rs", "snippets", "conf.d", "sites", "state", "run", "logs", "tmp", "edge"):
            (cls.dir / name).mkdir()
        (cls.dir / "stub.py").write_text(STUB)
        cls.script("bin/curl", CURL.format(curl=shutil.which("curl"), dir=cls.dir))
        cls.script("bin/docker", DOCKER.format(dir=cls.dir))
        if not shutil.which("flock"):
            cls.script("bin/flock", FLOCK)
        for file in ("eno-route.sh", "eno-route-map.py", "edge-curl.sh", "eno-rs-map.off.conf", "eno-rs-watchdog.py"):
            (cls.dir / "rs" / file).write_text(moved((HERE / file).read_text()))
        (cls.dir / "cf-token").write_text("test-token\n")
        cls.write_nginx()
        # A checkout: rust/contract changed in the second of three commits.
        (cls.dir / "repo/rust/contract").mkdir(parents=True)
        cls.git("init", "-q")
        cls.commits = []
        (cls.dir / "repo/rust/routes.toml").write_text(ROUTES)
        cls.git("add", "rust/routes.toml")
        for file in ("rust/contract/a.json", "rust/contract/b.json", "page.ts"):
            (cls.dir / "repo" / file).write_text(file)
            cls.git("add", file)
            cls.git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", file)
            cls.commits.append(cls.git("rev-parse", "HEAD"))
        for name, port in (("next", 43001), ("rust-a", 43003), ("rust-b", 43013), ("supabase", 48000)):
            cls.start(name, port)
        started = subprocess.run(cls.nginx(), capture_output=True, text=True)
        assert started.returncode == 0, started.stderr

    @classmethod
    def git(cls, *args):
        env = {"PATH": os.environ["PATH"], "HOME": str(cls.dir), "GIT_CONFIG_NOSYSTEM": "1"}
        return subprocess.run(["git", "-C", str(cls.dir / "repo"), *args], check=True, capture_output=True, text=True, env=env).stdout.strip()

    def rust_release(self, slot, commit):
        (self.dir / "state/state").write_text(f"active {slot} {commit} y\nprevious {'b' if slot == 'a' else 'a'} {commit} y\n")

    @classmethod
    def clean_up(cls):
        # By its pid: `nginx -s stop` does nothing when a test has left a configuration that nginx refuses.
        pid = cls.dir / "nginx.pid"
        if pid.exists():
            os.kill(int(pid.read_text()), signal.SIGTERM)
        for name in list(cls.stubs):
            cls.stop(name)
        for _ in range(100):
            if not pid.exists():
                break
            time.sleep(0.05)
        shutil.rmtree(cls.dir, ignore_errors=True)

    @classmethod
    def script(cls, name, text):
        (cls.dir / name).write_text(text)
        (cls.dir / name).chmod(0o755)

    @classmethod
    def nginx(cls):
        return [NGINX, "-p", str(cls.dir), "-c", str(cls.dir / "nginx.conf")]

    @classmethod
    def write_nginx(cls):
        """The repo's own files, without TLS, Brotli and the paths of the server."""
        def local(text):
            text = re.sub(r"listen \[::\]:\d+[^;]*;", "", moved(text))
            text = text.replace("listen 443 ssl;", "").replace("listen 443 ssl default_server;", "listen 127.0.0.1:48443;")
            text = text.replace("listen 80 default_server;", "listen 127.0.0.1:48080;").replace("/var/log/nginx/", f"{cls.dir}/logs/")
            text = re.sub(r"(?m)^(brotli_static|disable_symlinks) .*$", "", text)
            return text.replace("/etc/nginx/snippets", f"{cls.dir}/snippets").replace("/var/www", str(cls.dir))
        for file, name in (("proxy-params.conf", "eno-proxy.conf"), ("static-common.conf", "eno-static-common.conf"), ("static-marketplace.conf", "eno-static-marketplace.conf")):
            (cls.dir / "snippets" / name).write_text(local((NGINX_DIR / file).read_text()))
        (cls.dir / "snippets/eno-ssl.conf").write_text("")
        # What the tunnel's file and gen-cloudflare-realip.sh give together.
        (cls.dir / "snippets/eno-realip.conf").write_text("set_real_ip_from 127.0.0.1;\nreal_ip_header CF-Connecting-IP;\n")
        (cls.dir / "snippets/eno-rs-route.conf").write_text((HERE / "eno-rs-route.conf").read_text())
        # Longer than a held visitor of these tests; the test of a silent server makes it shorter.
        cls.location = local((HERE / "eno-rs-location.conf").read_text())
        assert cls.location.count("proxy_read_timeout 15s;") == 1
        assert cls.location.count("proxy_read_timeout 240s;") == 5   # writes, what must arrive once at Rust or at Next, the bridge, and what Rust hands on
        cls.write_location("60s")
        site = (NGINX_DIR / "eno.conf").read_text()
        # The two lines of README.md are in it, in the server eno.vn alone.
        assert site.count(INCLUDE) == site.count(INCLUDE_LOCATION) == 1
        assert re.findall(r"server_name ([^;]*);", site[:site.index(INCLUDE_LOCATION)])[-1] == "eno.vn www.eno.vn"
        assert re.search(r"(?ms)^  location / \{\n    proxy_pass http://127\.0\.0\.1:3001;((?!^  \}).)*" + re.escape(INCLUDE) + r"  \}\n", site[site.index(INCLUDE_LOCATION):])
        cls.plain = local(site.replace(INCLUDE, "").replace(INCLUDE_LOCATION, ""))
        cls.with_include = local(site)
        (cls.dir / "sites/eno.conf").write_text(cls.with_include)
        (cls.dir / "conf.d/eno-header-buffers.conf").write_text((NGINX_DIR / "eno-header-buffers.conf").read_text())
        (cls.dir / "conf.d/eno-times.conf").write_text((NGINX_DIR / "eno-times.conf").read_text())
        temp = "".join(f"  {k}_temp_path {cls.dir}/tmp/{k};\n" for k in ("client_body", "proxy", "fastcgi", "uwsgi", "scgi"))
        (cls.dir / "nginx.conf").write_text(
            f"pid {cls.dir}/nginx.pid;\nerror_log {cls.dir}/logs/error.log;\nworker_processes 2;\nevents {{}}\nhttp {{\n{temp}  access_log off;\n"
            f"  include {cls.dir}/conf.d/*.conf;\n  include {cls.dir}/sites/*.conf;\n}}\n")
        cls.map = cls.dir / "conf.d/eno-rs-map.conf"
        cls.off_map = (cls.dir / "rs/eno-rs-map.off.conf").read_text()
        cls.map.write_text(cls.off_map)

    @classmethod
    def write_location(cls, limit, writes="240s", once="240s"):
        before, name, own = cls.location.partition("location @eno_rs_once {")
        location = before + name + own.replace("read_timeout 240s", f"read_timeout {once}", 1)
        reads, write, rest = location.partition("location @eno_rs_write {")
        text = reads.replace("read_timeout 15s", f"read_timeout {limit}") + write + rest.replace("read_timeout 240s", f"read_timeout {writes}", 1)
        (cls.dir / "snippets/eno-rs-location.conf").write_text(text)

    @classmethod
    def start(cls, name, port):
        cls.stubs[name] = subprocess.Popen([sys.executable, str(cls.dir / "stub.py"), name, str(port), str(cls.log)])
        (cls.dir / f"{name}.pid").write_text(str(cls.stubs[name].pid))
        for _ in range(100):
            try:
                socket.create_connection(("127.0.0.1", port), timeout=1).close()
                return
            except OSError:
                time.sleep(0.05)
        raise RuntimeError(f"{name} did not start")

    @classmethod
    def stop(cls, name):
        cls.stubs[name].kill()
        cls.stubs.pop(name).wait()

    def setUp(self):
        (self.dir / "routes.toml").write_text(ROUTES)
        (self.dir / "eno-rs.env").write_text(f"OTHER=1\nEDGE_SECRET={SECRET}\n")
        self.rust_release("a", self.commits[1])
        (self.dir / "deployed").write_text(self.commits[2] + "\n")
        for name in ("map-still-loaded", "edge-purge-owed", "nginx-workers-old"):
            (self.dir / "run" / name).unlink(missing_ok=True)
        for extra in ("docker", "docker-fails", "docker-serving", "docker-prev", "purges", "purge-fails", "conf.d/zz.conf", "requests.rust-a.404", "requests.rust-b.404", "requests.rust-a.read-only", "requests.rust-b.no-x",
                      "requests.hold", "requests.rust-a.trouble", "requests.rust-b.trouble", "requests.next.trouble", "requests.rust-a.picky", "requests.rust-b.picky", "requests.next.picky", "requests.rust-a.picky-nginx", "slow-nginx", "state/edge-purge-owed", "state/nginx-workers-old", "edge/answer"):
            (self.dir / extra).unlink(missing_ok=True)
        self.load(self.off_map)
        self.log.write_text("")

    def load(self, map_text, site=None):
        self.map.write_text(map_text)
        (self.dir / "sites/eno.conf").write_text(site or self.with_include)
        subprocess.run([*self.nginx(), "-t"], check=True, capture_output=True)
        before = self.workers()
        subprocess.run([*self.nginx(), "-s", "reload"], check=True, capture_output=True)
        for _ in range(100):
            if not before & self.workers():
                return
            time.sleep(0.05)
        self.fail("the old nginx workers did not go away")

    def workers(self):
        master = (self.dir / "nginx.pid").read_text().strip()
        return set(subprocess.run(["pgrep", "-P", master], capture_output=True, text=True).stdout.split())

    def run_script(self, *args, **env):
        path = f"{self.dir}/bin:{env.pop('PATH', os.environ['PATH'])}"
        return subprocess.run(["bash", str(self.dir / "rs/eno-route.sh"), *args], capture_output=True, text=True, env=self.script_env(PATH=path, **env))

    def script_env(self, **env):
        return {
            "HOME": str(self.dir), "GIT_CONFIG_NOSYSTEM": "1", "ENO_ROUTE_REPO": str(self.dir / "repo"), "ENO_DEPLOYED": str(self.dir / "deployed"),
            "ENO_ROUTE_RUN_DIR": str(self.dir / "run"),
            "ENO_ROUTES": str(self.dir / "routes.toml"), "ENO_ROUTE_MAP": str(self.map), "ENO_RS_STATE_DIR": str(self.dir / "state"),
            "ENO_DEPLOY_LOCK": str(self.dir / "lock"), "ENO_ROUTE_THROUGH": f"http://127.0.0.1:{ENTRY}", "CF_TOKEN_FILE": str(self.dir / "cf-token"),
            "ENO_RS_ENV_FILE": str(self.dir / "eno-rs.env"), "ENO_ROUTE_NGINX": " ".join(self.nginx()), "ENO_ROUTE_PURGE_WAIT": "0",
            "ENO_ROUTE_NGINX_PID": str(self.dir / "nginx.pid"), **env}

    def switch(self, *args, code=0, **env):
        result = self.run_script(*args, **env)
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)
        self.assertNotIn(SECRET, result.stdout + result.stderr)
        return result.stdout + result.stderr

    def ask(self, method, path, host="eno.vn", body=None, timeout=60, **headers):
        """Status, headers in order, body. The path goes out as it is written."""
        c = HTTPConnection("127.0.0.1", ENTRY, timeout=timeout)
        c.putrequest(method, path, skip_host=True, skip_accept_encoding=True)
        sent = {"Host": host, "x-eno-edge": SECRET, "CF-Ray": "a6f2ee7e9a945167-HKG", "CF-Connecting-IP": "203.0.113.7", **headers}
        if body is not None:
            sent["Content-Length"] = str(len(body))
        for k, v in sent.items():
            c.putheader(k, v)
        c.endheaders(body)
        r = c.getresponse()
        headers = [(k, re.sub(r"dur=\d+", "dur=0", v)) for k, v in r.getheaders() if k != "Date"]
        text = r.read().decode()
        c.close()
        return r.status, headers, text

    def who(self, method, path, **kw):
        return dict(self.ask(method, path, **kw)[1]).get("x-stub")

    def settles(self, server, method, path):
        """An old worker may answer once more where the script did not wait for it."""
        for _ in range(50):
            if self.who(method, path) == server:
                return
            time.sleep(0.1)
        self.fail(f"{method} {path} is not back at {server}")

    def requests(self):
        return [r for r in map(json.loads, self.log.read_text().splitlines()) if r[1] != "PROBE"]

    def purges(self):
        return [next(iter(json.loads(line).values())) for line in (self.dir / "purges").read_text().splitlines()]

    ALL = ["eno-public", "eno-html"]

    def visitor(self, path, host="eno.vn"):
        """A request that its server holds until `requests.hold` is gone. Then the edge keeps the answer: `edge/answer`, which a purge removes."""
        (self.dir / "requests.hold").touch()
        self.log.write_text("")
        def visit():
            self.ask("GET", path + "?slow", host=host)
            (self.dir / "edge/answer").touch()
        thread = threading.Thread(target=visit)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup((self.dir / "requests.hold").unlink, missing_ok=True)
        self.until(lambda: any(r[2].endswith("?slow") for r in self.requests()))
        return thread

    def until(self, done):
        for _ in range(1500):
            if done():
                return
            time.sleep(0.02)
        self.fail("waited 30 s")

    def release(self, when, after=1.5):
        def wait():
            self.until(when)
            time.sleep(after)
            (self.dir / "requests.hold").unlink()
        thread = threading.Thread(target=wait)
        thread.start()
        self.addCleanup(thread.join)

    def edge_keeps_nothing(self, visit):
        visit.join()
        self.assertFalse((self.dir / "edge/answer").exists(), "the edge was filled again after the purge")

    def on(self):
        return re.search(r"port=\d+ on=(.*)", self.map.read_text())[1]

    MATRIX = [("GET", "/"), ("HEAD", "/"), ("POST", "/"), ("GET", "/api/demo"), ("HEAD", "/api/demo"), ("POST", "/api/demo"), ("DELETE", "/api/demo"),
              ("GET", "/api/demo/7/x?a=1"), ("GET", "/.well-known/demo"), ("GET", "/_next/image?url=x"), ("GET", "/_next/static/none.js")]

    def matrix(self):
        out = {}
        for host in ("eno.vn", "www.eno.vn", "apple.eno.vn"):
            for method, path in self.MATRIX:
                status, headers, body = self.ask(method, path, host=host, body=b"x" if method == "POST" else None)
                out[host, method, path] = (status, headers, body)
        return out

    def test_headers_are_the_same_without_the_include_with_it_and_from_rust(self):
        self.load(self.off_map, self.plain)
        self.log.write_text("")
        without = self.matrix()
        sent_without = self.requests()
        self.load(self.off_map)
        self.log.write_text("")
        self.assertEqual(self.matrix(), without)
        self.assertEqual(self.requests(), sent_without)
        self.assertEqual({r[0] for r in sent_without}, {"next"})

        self.switch("on", "demo")
        self.switch("on", "demo-write")
        self.log.write_text("")
        mapped = self.matrix()
        sent = self.requests()
        moved_to_rust = 0
        for key, (status, headers, body) in mapped.items():
            rust = key[0] == "eno.vn" and re.fullmatch(r"/api/demo.*|/\.well-known/demo", key[2])
            moved_to_rust += bool(rust)
            self.assertEqual(dict(headers)["x-stub"], "rust-a" if rust else "next", key)
            plain = [(k, "next") if k == "x-stub" else (k, str(len("next"))) if k == "Content-Length" else (k, v) for k, v in headers]
            self.assertEqual((status, plain), without[key][:2], key)
            self.assertIn(("Cache-Tag", {"/_next/image?url=x": "eno-img", "/_next/static/none.js": "eno-static"}.get(key[2], "eno-public")), headers)
        self.assertEqual(moved_to_rust, 6)
        # And what the servers were sent: line, headers and body.
        self.assertEqual([r[1:] for r in sent], [r[1:] for r in sent_without])
        print(f"\n  {len(mapped)} requests, each the same three times but for who answered; {moved_to_rust} of them by Rust")

    def test_the_address_arrives_as_it_was_sent(self):
        self.switch("on", "demo")
        for path, server in (("/api/demo?a=%2F&b=x+y&&c=%zz&d=\"'<>", "rust-a"), ("/api/demo/a.b~c-_1/x?", "rust-a"), ("/api/demo?/../x", "rust-a"),
                             ("/api/dem%6f", "next"), ("//api/demo", "next"), ("/api//demo", "next"), ("/api/x/../demo", "next"), ("/api/demo/", "next"),
                             ("/api/demo/%2e%2e/x", "next"), ("/api/demo/../x", "next"), ("/api/demo/a/b/x", "next"), ("/api/demo//x", "next"),
                             ("/API/demo", "next"), ("/api/demox", "next"), ("/x/api/demo", "next"), ("/api/demo%3Fa", "next"), ("/api/demo;a", "next")):
            self.log.write_text("")
            self.ask("GET", path)
            self.assertEqual([(r[0], r[2]) for r in self.requests()], [(server, path)])

    def test_only_the_named_methods_and_the_apex_move(self):
        self.switch("on", "demo")
        for method, server in (("GET", "rust-a"), ("HEAD", "rust-a"), ("POST", "next"), ("PUT", "next"), ("DELETE", "next"), ("OPTIONS", "rust-a"), ("PATCH", "next")):
            self.assertEqual(self.who(method, "/api/demo"), server, method)
        for host, server in (("ENO.VN", "rust-a"), ("eno.vn:443", "rust-a"), ("www.eno.vn", "next"), ("apple.eno.vn", "next"), ("sdc_store.eno.vn", "next")):
            self.assertEqual(self.who("GET", "/api/demo", host=host), server, host)

    def test_rust_down_next_answers_and_a_write_it_has_begun_ends(self):
        for group in ("demo", "demo-write", "hang"):
            self.switch("on", group)
        self.log.write_text("")
        # It took the request and died without an answer: the work may be done.
        self.assertEqual(self.who("GET", "/api/hang"), "next")
        self.assertEqual([r[0] for r in self.requests()], ["rust-a", "next"])
        for method in ("POST", "DELETE"):
            self.log.write_text("")
            self.assertEqual(self.ask(method, "/api/hang", body=b"x")[0], 502)
            self.assertEqual([(r[0], r[1]) for r in self.requests()], [("rust-a", method)])
        self.stop("rust-a")
        # A server that takes the connection and dies, before it has read a byte or later.
        for read in (0, 50):
            with socket.create_server(("127.0.0.1", 43003), backlog=9) as dying:
                def die():
                    for _ in range(3):
                        taken = dying.accept()[0]
                        taken.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                        if read:
                            taken.recv(read)
                        taken.close()
                threading.Thread(target=die, daemon=True).start()
                self.log.write_text("")
                for method, size in (("POST", 1), ("POST", 300_000), ("DELETE", 1)):
                    self.assertEqual(self.ask(method, "/api/demo", body=b"x" * size)[0], 502, (read, method, size))
                self.assertEqual(self.requests(), [])
        try:
            self.log.write_text("")
            for method in ("GET", "HEAD"):
                self.assertEqual(self.ask(method, "/api/demo")[0], 200)
                self.assertEqual(self.who(method, "/api/demo"), "next")
            # Nothing was sent to Rust: Next does the work, once, with the body as it came.
            self.log.write_text("")
            for method, size in (("POST", 1), ("DELETE", 1), ("POST", 300_000)):
                self.assertEqual(self.who(method, "/api/demo", body=b"x" * size), "next")
            self.assertEqual([(r[0], r[1], r[4]) for r in self.requests()], [("next", "POST", 1), ("next", "DELETE", 1), ("next", "POST", 300_000)])
            # Back to Next while Rust is down, which is when it matters.
            self.switch("off", "demo-write")
            self.assertEqual(self.who("POST", "/api/demo"), "next")
        finally:
            self.start("rust-a", 43003)
        self.assertEqual(self.who("GET", "/api/demo"), "rust-a")

    def test_what_rust_hands_on_reaches_next_as_it_came(self):
        body = b"x" * 300_000   # more than nginx keeps in memory
        sent = {"X-Hand-On": "1", "Authorization": "Bearer one", "Content-Type": "application/json"}
        asked = [("GET", None), ("POST", b"{}"), ("POST", body), ("DELETE", None)]
        plain = [self.ask(method, "/api/demo?a=%20b", body=what, **sent) for method, what in asked]
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        self.log.write_text("")
        for (method, what), direct in zip(asked, plain):
            with self.subTest(method=method, size=len(what or b"")):
                self.assertEqual(self.ask(method, "/api/demo?a=%20b", body=what, **sent), direct)
                self.assertEqual(dict(direct[1])["x-stub"], "next")
        # Each came to Rust and then to Next, the same but for the connection.
        seen = self.requests()
        self.assertEqual([r[0] for r in seen], ["rust-a", "next"] * len(asked))
        for first, then in zip(seen[::2], seen[1::2]):
            self.assertEqual(first[1:], then[1:])
        self.assertEqual([r[4] for r in seen[1::2]], [len(what or b"") for _, what in asked])
        self.assertEqual({r[3]["cf-connecting-ip"] for r in seen}, {"203.0.113.7"})

    def test_nobody_can_ask_for_the_way_to_next(self):
        self.switch("on", "demo")
        self.assertEqual(self.who("GET", "/api/demo", **{"X-Accel-Redirect": "@eno_rs_to_next"}), "rust-a")
        self.assertEqual(self.who("GET", "/@eno_rs_to_next"), "next")

    def test_next_down_what_rust_hands_on_ends_as_at_next(self):
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        self.log.write_text("")
        self.stop("next")
        try:
            self.assertEqual(self.ask("POST", "/api/demo", body=b"{}", **{"X-Hand-On": "1"})[0], 502)
            self.assertEqual([r[0] for r in self.requests()], ["rust-a"])
        finally:
            self.start("next", 43001)

    def test_a_body_over_the_limit_is_still_refused_by_nginx(self):
        self.switch("on", "demo-write")
        self.assertEqual(self.ask("POST", "/api/demo", body=b"x" * 300_000)[0], 200)
        self.assertEqual(self.requests()[-1][4], 300_000)
        self.log.write_text("")
        c = HTTPConnection("127.0.0.1", ENTRY, timeout=10)
        c.putrequest("POST", "/api/demo", skip_host=True)
        for k, v in (("Host", "eno.vn"), ("Content-Length", str(65 * 1024 * 1024))):
            c.putheader(k, v)
        c.endheaders()
        self.assertEqual(c.getresponse().status, 413)
        c.close()
        self.assertEqual(self.requests(), [])

    def test_on_and_off_purge_the_group_and_remember(self):
        self.assertIn("answered by Rust (127.0.0.1:43003)", self.switch("on", "demo"))
        self.assertEqual(self.on(), "demo")
        self.assertIn("already on", self.switch("on", "demo", code=1))
        self.switch("on", "demo-write")
        self.assertEqual(self.on(), "demo,demo-write")
        self.assertRegex(self.switch("status"), r"demo +here on +routes.toml on")
        self.assertIn("answered by Next", self.switch("off", "demo"))
        self.assertEqual((self.on(), self.who("GET", "/api/demo"), self.who("POST", "/api/demo")), ("demo-write", "next", "rust-a"))
        self.assertIn("is not on", self.switch("off", "demo", code=1))
        # Each time what the old and the new map send to Rust.
        demo, both = ["eno.vn/.well-known/demo", "eno.vn/api/demo"], ["eno.vn/.well-known/demo", "eno.vn/api/demo", "eno.vn/api/hang"]
        self.assertEqual(self.purges(), [demo, both, both])

    def test_a_purge_that_fails_is_told_and_the_switch_stays(self):
        (self.dir / "purge-fails").touch()
        self.assertIn("A PURGE IS STILL OWED", self.switch("on", "demo", code=3))
        self.assertEqual((self.on(), self.who("GET", "/api/demo")), ("demo", "rust-a"))
        self.assertIn("still owed", self.switch("status"))
        self.switch("purge", code=3)
        (self.dir / "purge-fails").unlink()
        # Another switch does not forget it, whatever its own addresses are.
        self.switch("off", "demo")
        self.switch("purge")
        self.assertNotIn("still owed", self.switch("status"))
        self.assertIn("no purge is owed", self.switch("purge"))

    def test_an_address_that_only_the_old_map_has_is_purged(self):
        old, new = (ROUTES.replace('"/api/demo/{id}/x"', path) for path in ('"/api/old"', '"/api/new"'))
        for step in (["slot", "b"], ["off", "demo"]):
            with self.subTest(step[0]):
                (self.dir / "routes.toml").write_text(old)
                self.switch("all-off")
                self.switch("on", "demo")
                (self.dir / "routes.toml").write_text(new)
                self.switch(*step)
                self.assertEqual(self.purges()[-1], ["eno.vn/.well-known/demo", "eno.vn/api/demo", "eno.vn/api/old"])

    def test_a_part_of_a_name_is_purged_with_its_folder(self):
        (self.dir / "routes.toml").write_text(ROUTES.replace('"/api/demo/{id}/x"', '"/sitemaps/listings-{k}.xml"'))
        made = subprocess.run([sys.executable, str(self.dir / "rs/eno-route-map.py"), "map", "--port", "43003", "--on", "demo"], capture_output=True, text=True,
                              env={**os.environ, "ENO_ROUTES": str(self.dir / "routes.toml")})
        self.load(made.stdout)
        self.switch("off", "demo")
        self.assertEqual(self.purges()[-1], ["eno.vn/.well-known/demo", "eno.vn/api/demo", "eno.vn/sitemaps"])

    def test_more_addresses_than_one_purge_takes(self):
        paths = ", ".join(f'"/api/x/a{i}"' for i in range(31))
        (self.dir / "routes.toml").write_text(ROUTES.replace('"/api/demo/{id}/x"', paths))
        # The stub has none of them, so the map goes in by hand; the container is not asked for `off`.
        made = subprocess.run([sys.executable, str(self.dir / "rs/eno-route-map.py"), "map", "--port", "43003", "--on", "demo"], capture_output=True, text=True,
                              env={**os.environ, "ENO_ROUTES": str(self.dir / "routes.toml")})
        self.load(made.stdout)
        self.switch("off", "demo")
        self.assertEqual([len(batch) for batch in self.purges()], [30, 3])

    def test_an_answer_that_an_old_worker_still_holds_is_purged_too(self):
        with self.subTest("on"):
            visit = self.visitor("/api/demo")
            self.release(lambda: self.on() == "demo")
            self.switch("on", "demo")
            self.edge_keeps_nothing(visit)
        with self.subTest("slot"):
            visit = self.visitor("/api/demo/7/x")
            self.release(lambda: "port=43013" in self.map.read_text())
            self.switch("slot", "b")
            self.edge_keeps_nothing(visit)
        with self.subTest("all-off"):
            visit = self.visitor("/api/demo")
            self.release(lambda: self.on() == "")
            self.switch("all-off")
            self.edge_keeps_nothing(visit)
        with self.subTest("a refused switch: asked while the refused map was live"):
            self.switch("slot", "a")
            off = self.map.read_text()
            (self.dir / "requests.rust-a.404").touch()
            visits = []
            def come():
                self.until(lambda: self.on() == "demo")
                self.settles("rust-a", "GET", "/api/demo")
                visits.append(self.visitor("/api/demo"))
                self.release(lambda: self.map.read_text() == off)
            coming = threading.Thread(target=come)
            coming.start()
            self.assertIn("the previous map is back", self.switch("on", "demo", code=1))
            coming.join()
            self.assertEqual([r[0] for r in self.requests() if r[2].endswith("?slow")], ["rust-a"])
            self.edge_keeps_nothing(visits[0])

    def test_the_wait_for_old_workers_has_a_limit(self):
        self.visitor("/api/demo")
        started = time.monotonic()
        said = self.switch("on", "demo", code=3, ENO_ROUTE_DRAIN="2")
        self.assertLess(time.monotonic() - started, 25)
        self.assertIn("still answering after 2 s", said)
        self.assertIn("A PURGE IS STILL OWED", said)
        # Purged all the same, and the switch stands.
        self.assertEqual((len(self.purges()), self.on()), (2, "demo"))
        self.switch("purge", code=3, ENO_ROUTE_DRAIN="1")
        (self.dir / "requests.hold").unlink()
        self.until((self.dir / "edge/answer").exists)
        self.switch("purge")
        self.assertFalse((self.dir / "edge/answer").exists())
        self.assertFalse((self.dir / "state/edge-purge-owed").exists())

    def test_a_wrong_answer_does_not_wait_for_the_old_workers_and_the_wait_can_be_broken_off(self):
        self.switch("on", "demo")
        (self.dir / "purges").unlink()
        self.visitor("/api/demo")
        script = threading.Thread(target=lambda: said.append(self.run_script("all-off")))
        said = []
        script.start()
        self.until((self.dir / "purges").exists)
        # Purged while the old worker is still held, tags and addresses; and the script goes on waiting.
        self.assertTrue(script.is_alive())
        self.assertTrue((self.dir / "requests.hold").exists())
        self.until(lambda: self.purges() == [self.ALL, ["eno.vn/.well-known/demo", "eno.vn/api/demo"]])
        time.sleep(1)
        pid = subprocess.run(["pgrep", "-f", f"{self.dir}/rs/eno-route.sh all-off"], capture_output=True, text=True).stdout.split()[0]
        os.kill(int(pid), signal.SIGTERM)
        script.join(20)
        self.assertEqual((script.is_alive(), said[0].returncode), (False, -signal.SIGTERM))
        self.assertIn("still owed", self.switch("status"))
        (self.dir / "requests.hold").unlink()
        self.until((self.dir / "edge/answer").exists)
        self.switch("purge")
        self.assertFalse((self.dir / "edge/answer").exists())

    def test_a_websocket_like_connection_does_not_hold_a_switch_up(self):
        visit = self.visitor("/realtime", host="sb.eno.vn")
        self.assertEqual(self.requests()[-1][0], "supabase")
        self.switch("on", "demo", ENO_ROUTE_DRAIN="15")
        self.assertTrue(visit.is_alive())

    def test_nginx_workers_that_cannot_be_seen(self):
        gone = str(self.dir / "no.pid")
        self.assertIn("cannot list the nginx workers", self.switch("on", "demo", code=1, ENO_ROUTE_NGINX_PID=gone))
        self.assertEqual(self.map.read_text(), self.off_map)
        # all-off goes on, and says that it could not wait.
        self.assertIn("A PURGE IS STILL OWED", self.switch("all-off", code=3, ENO_ROUTE_NGINX_PID=gone))
        self.switch("purge")

    def test_the_previous_map_comes_back(self):
        self.switch("on", "demo")
        good = self.map.read_text()
        with self.subTest("nginx refuses its configuration"):
            (self.dir / "conf.d/zz.conf").write_text("no_such_directive on;\n")
            self.assertIn("no_such_directive", self.switch("on", "demo-write", code=1))
            self.assertEqual(self.map.read_text(), good)
            (self.dir / "conf.d/zz.conf").unlink()
            self.settles("rust-a", "GET", "/api/demo")
            self.settles("next", "POST", "/api/demo")
        with self.subTest("Rust has the path but not the method: refused before anything moves"):
            (self.dir / "requests.rust-a.read-only").touch()
            self.log.write_text("")
            self.assertIn("does not have POST /api/demo (it said: 405 ,GET,HEAD,)", self.switch("on", "demo-write", code=1))
            self.assertEqual((self.map.read_text(), self.requests()), (good, []))
            (self.dir / "requests.rust-a.read-only").unlink()
        with self.subTest("Rust has the route and answers it wrongly"):
            self.switch("off", "demo")
            off = self.map.read_text()
            (self.dir / "purges").write_text("")
            (self.dir / "requests.rust-a.404").touch()
            self.assertIn("wanted 200 from 127.0.0.1:43003, got: 404", self.switch("on", "demo", code=1))
            self.assertEqual(self.map.read_text(), off)
            self.settles("next", "GET", "/api/demo")
            # Visitors may have had the wrong answer for a moment, and the edge with them.
            self.assertEqual(self.purges(), [["eno.vn/.well-known/demo", "eno.vn/api/demo"]])
            (self.dir / "requests.rust-a.404").unlink()
        with self.subTest("Rust is down"):
            self.stop("rust-a")
            try:
                self.assertIn("does not have GET /api/demo", self.switch("on", "demo", code=1))
                self.assertEqual(self.map.read_text(), off)
            finally:
                self.start("rust-a", 43003)
        with self.subTest("the include is missing"):
            self.load(self.off_map, self.plain)
            self.assertIn("got: 200", self.switch("on", "demo", code=1))
            self.assertEqual(self.map.read_text(), self.off_map)
        with self.subTest("another secret in the container's file"):
            self.load(self.off_map)
            (self.dir / "eno-rs.env").write_text("EDGE_SECRET=other\n")
            self.assertIn("nothing was changed", self.switch("on", "demo", code=1))
            self.assertEqual(self.on(), "")

    def test_routes_toml_changes_under_a_group_that_is_on(self):
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        before = self.map.read_text()
        (self.dir / "routes.toml").write_text(ROUTES.replace('"/api/demo/{id}/x"', '"/api/new"'))
        self.assertIn("off and on first", self.switch("on", "hang", code=1))
        self.assertEqual(self.map.read_text(), before)
        # The other slot is asked for what this map sends: for /x, which the file has dropped, and not for /api/new, which it has gained.
        (self.dir / "requests.rust-b.no-x").touch()
        self.assertIn("does not have GET /api/demo/probe/x", self.switch("slot", "b", code=1))
        (self.dir / "requests.rust-b.no-x").unlink()
        self.switch("slot", "b")
        self.switch("off", "demo-write")
        self.assertEqual((self.who("GET", "/api/demo/7/x"), self.who("GET", "/api/new"), self.who("POST", "/api/demo")), ("rust-b", "next", "next"))
        self.switch("off", "demo")
        (self.dir / "routes.toml").write_text(ROUTES)
        self.switch("on", "demo")
        # The group has another name now.
        (self.dir / "routes.toml").write_text(ROUTES.replace('name = "demo"', 'name = "other"'))
        self.assertIn("demo is answered by Next", self.switch("off", "demo"))
        self.assertEqual((self.on(), self.who("GET", "/api/demo")), ("", "next"))
        self.assertEqual(self.purges()[-1], ["eno.vn/.well-known/demo", "eno.vn/api/demo"])

    def test_no_switch_without_a_copy_to_go_back_to(self):
        (self.dir / "state/eno-rs-map.previous.new").mkdir()
        (self.dir / "state/eno-rs-map.previous.new/eno-rs-map.conf").mkdir()
        try:
            self.assertIn("nothing was changed", self.switch("on", "demo", code=1))
            self.assertEqual((self.map.read_text(), self.who("GET", "/api/demo")), (self.off_map, "next"))
        finally:
            shutil.rmtree(self.dir / "state/eno-rs-map.previous.new")

    def test_all_off_needs_nothing_but_nginx(self):
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        (self.dir / "routes.toml").unlink()
        (self.dir / "eno-rs.env").unlink()
        self.script("bin/python3", "#!/bin/sh\nexit 1\n")
        self.stop("rust-a")
        try:
            self.switch("all-off")
            self.assertEqual(self.map.read_text(), self.off_map)
            self.assertEqual((self.who("GET", "/api/demo"), self.who("POST", "/api/demo")), ("next", "next"))
            self.assertEqual(self.purges()[-2], self.ALL)
            # A damaged record stops on and off, never this.
            self.map.write_text(self.map.read_text().replace("on=", "on=?"))
            self.assertIn("does not say what is on", self.switch("off", "demo", code=1))
            self.switch("all-off")
            # nginx took the signal, but Next is not seen: not a success.
            self.assertIn("was not seen to answer", self.switch("all-off", code=1, ENO_ROUTE_THROUGH="http://127.0.0.1:9"))
            (self.dir / "conf.d/zz.conf").write_text("no_such_directive on;\n")
            self.assertIn("nothing was on, so nothing changes for visitors", self.switch("all-off", code=1))
            self.assertEqual(self.map.read_text(), self.off_map)
        finally:
            (self.dir / "bin/python3").unlink()
            self.start("rust-a", 43003)

    def test_the_other_slot_takes_the_same_groups_or_none(self):
        self.switch("slot", "b")
        self.assertIn("port=43013 on=\n", self.map.read_text())
        self.switch("slot", "a")
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        self.switch("slot", "b")
        self.assertEqual((self.on(), self.who("GET", "/api/demo"), self.who("POST", "/api/demo")), ("demo,demo-write", "rust-b", "rust-b"))
        good = self.map.read_text()
        (self.dir / "requests.rust-a.read-only").touch()
        self.assertIn("slot a cannot take over", self.switch("slot", "a", code=1))
        self.assertEqual(self.map.read_text(), good)
        (self.dir / "requests.rust-a.read-only").unlink()
        self.assertIn("demo,demo-write is not answered by slot a", self.switch("slot", "a", code=1, ENO_ROUTE_THROUGH="http://127.0.0.1:9"))
        self.assertEqual(self.map.read_text(), good)
        self.settles("rust-b", "GET", "/api/demo")
        # The traffic has moved: the caller must not stop the slot because of the edge.
        (self.dir / "purge-fails").touch()
        self.assertIn("eno-route.sh purge", self.switch("slot", "a", code=3))
        self.assertIn("port=43003", self.map.read_text())

    def test_a_rollback_does_not_need_healthy_routes(self):
        """What eno-rs-deploy.sh --rollback calls, while an outside service or the database is away; without python3 and routes.toml."""
        for group in ("demo", "demo-write", "picky"):
            (self.dir / "requests.rust-a.picky").write_text('{"good": true}')
            self.switch("on", group)
        (self.dir / "routes.toml").unlink()
        self.script("bin/python3", "#!/bin/sh\nexit 1\n")
        self.addCleanup((self.dir / "bin/python3").unlink)
        self.with_limit("2s")
        slot, port = {"b": "a", "a": "b"}, {"a": "43003", "b": "43013"}
        now = "a"
        for what in ("502", "429", "503", "500", "404", "silent reads"):   # 503: as the routes that need the database answer without it
            with self.subTest(what):
                now = slot[now]
                self.trouble(f"rust-{now}", what)
                self.log.write_text("")
                said = self.switch("slot", now)
                self.assertEqual("with 500: look at it now" in said, what == "500", said)
                self.assertIn(f"port={port[now]} on=demo,demo-write,picky\n", self.map.read_text())
                # Nothing was asked that a route could pass on, and no write got past the guard.
                self.assertEqual({r[2] for r in self.requests() if "?" in r[2]}, set())
                self.assertEqual({r[3].get("origin") for r in self.requests() if r[1] not in ("GET", "HEAD")}, {"https://probe.invalid"})
                (self.dir / f"requests.rust-{now}.trouble").unlink()

    def test_a_slot_with_older_rules_is_told_and_not_refused(self):
        self.switch("on", "demo")
        (self.dir / "state/state.new").write_text(f"active b {self.commits[0]} y\nprevious a {self.commits[1]} y\n")
        self.addCleanup((self.dir / "state/state.new").unlink)
        self.assertIn(f"{self.commits[0][:9]} lacks {self.commits[1][:9]}", self.switch("slot", "b"))
        (self.dir / "state/state.new").write_text(f"active a {self.commits[1]} y\n")
        self.assertNotIn("lacks", self.switch("slot", "a"))
        # By hand, without a deploy: from the record.
        (self.dir / "state/state.new").write_text("")
        self.assertNotIn("other rules", self.switch("slot", "b"))

    def test_on_uses_the_active_slot_and_needs_one(self):
        self.rust_release("b", self.commits[2])
        self.switch("on", "demo")
        self.assertEqual(self.who("GET", "/api/demo"), "rust-b")
        self.switch("all-off")
        (self.dir / "state/state").unlink()
        self.assertIn("no Rust release is active", self.switch("on", "demo", code=1))

    def held(self, *args, **env):
        """The script, started by a process that holds the deploy's lock, as eno-rs-deploy.sh does."""
        # The exit keeps this shell, the lock's holder, alive: a last command is exec'd in its place.
        script = f'exec 9>"{self.dir}/lock"; PATH="{self.dir}/bin:$PATH"; flock -n 9; "$@"; exit $?'
        route = {"ENO_ROUTE_RUN_DIR": str(self.dir / "run"), "HOME": str(self.dir), "GIT_CONFIG_NOSYSTEM": "1", "ENO_ROUTE_REPO": str(self.dir / "repo"), "ENO_DEPLOYED": str(self.dir / "deployed"), "ENO_ROUTE_MAP": str(self.map), "ENO_DEPLOY_LOCK": str(self.dir / "lock"), "ENO_RS_STATE_DIR": str(self.dir / "state"), "ENO_ROUTES": str(self.dir / "routes.toml"),
                 "ENO_ROUTE_THROUGH": f"http://127.0.0.1:{ENTRY}", "CF_TOKEN_FILE": str(self.dir / "cf-token"), "ENO_ROUTE_PURGE_WAIT": "0",
                 "ENO_ROUTE_NGINX": " ".join(self.nginx()), "ENO_ROUTE_NGINX_PID": str(self.dir / "nginx.pid"), "ENO_RS_ENV_FILE": str(self.dir / "eno-rs.env")}
        return subprocess.run(["bash", "-c", script, "x", "bash", str(self.dir / "rs/eno-route.sh"), *args], capture_output=True, text=True, env={**os.environ, **route, **env})

    def lock(self, name, how=fcntl.LOCK_EX):
        held = open(self.dir / name, "w")
        self.addCleanup(held.close)
        fcntl.flock(held, how | fcntl.LOCK_NB)
        return held

    def in_background(self, *args, **env):
        said = []
        thread = threading.Thread(target=lambda: said.append(self.run_script(*args, **env)))
        thread.start()
        self.addCleanup(thread.join)
        return thread, said

    def test_off_works_while_a_deploy_holds_its_lock_and_on_does_not(self):
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        for args in (["off", "demo"], ["all-off"]):
            done = self.held(*args)
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual((self.on(), self.who("GET", "/api/demo"), self.who("POST", "/api/demo")), ("", "next", "next"))
        for args in (["on", "demo"], ["slot", "b"]):
            refused = self.held(*args)
            self.assertEqual((refused.returncode, self.map.read_text()), (1, self.off_map), refused.stderr)
            self.assertIn("a deploy is running", refused.stderr)
        inherited = self.held("slot", "b", ENO_ROUTE_LOCK_FD="9")
        self.assertEqual(inherited.returncode, 0, inherited.stderr)

    def broken_nginx(self):
        (self.dir / "conf.d/zz.conf").write_text("no_such_directive on;\n")
        self.addCleanup((self.dir / "conf.d/zz.conf").unlink, missing_ok=True)

    def full_disk(self):
        """What a full disk does to a script: it can write neither the map nor its notes, only into memory."""
        for name in ("conf.d", "state"):
            (self.dir / name).chmod(0o555)
            self.addCleanup((self.dir / name).chmod, 0o755)

    def rust_again(self):
        for name, port in (("rust-a", 43003), ("rust-b", 43013)):
            self.stop(name)
            self.start(name, port)

    def gate_says(self):
        spec = importlib.util.spec_from_file_location("gate", HERE.parent / "deploy-gate/eno-deploy-ci.py")
        gate = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gate)
        gate.RUST_MAP, gate.RUST_LOADED = str(self.map), str(self.dir / "run/map-still-loaded")
        return gate.rust_groups()

    def test_all_off_that_nginx_does_not_load_stops_rust(self):
        for what, trouble in (("another file is wrong", self.broken_nginx), ("the disk is full", self.full_disk)):
            with self.subTest(what):
                self.switch("on", "demo")
                self.switch("on", "demo-write")
                trouble()
                said = self.switch("all-off", code=4)
                self.assertIn("Next answers every GET and HEAD. nginx still runs the map of before", said)
                self.assertIn("nothing is saved: POST /api/demo, DELETE /api/demo, POST /api/hang", said)
                self.assertEqual((self.dir / "docker").read_text(), "stop -t 5 eno-rs-a eno-rs-b\n")
                self.assertEqual((self.who("GET", "/api/demo"), self.who("POST", "/api/demo", body=b"x")), ("next", "next"))
                # Until nginx has loaded it, everybody is told that it is on, and nothing new is started.
                self.assertEqual(self.gate_says(), "demo,demo-write")
                self.assertIn("port=43003 on=demo,demo-write", self.switch("status"))
                self.doCleanups()
                for args in (["on", "hang"], ["slot", "b"]):
                    self.assertIn("'all-off' once more", self.switch(*args, code=1))
                self.rust_again()
                self.assertEqual(self.who("GET", "/api/demo"), "rust-a")
                self.switch("all-off")
                self.assertEqual((self.who("GET", "/api/demo"), self.who("POST", "/api/demo"), self.gate_says()), ("next", "next", ""))
                self.assertNotIn("still", self.switch("status"))
                (self.dir / "docker").unlink()
        with self.subTest("and Rust cannot be stopped"):
            self.switch("on", "demo")
            self.broken_nginx()
            (self.dir / "docker-fails").touch()
            self.assertIn("NOTHING IS OFF", self.switch("all-off", code=1))
            self.assertEqual((self.who("GET", "/api/demo"), self.gate_says()), ("rust-a", "demo"))

    def test_a_rust_that_hangs_behind_an_nginx_that_keeps_the_old_map_is_stopped(self):
        self.switch("on", "demo")
        self.with_limit("14s")
        self.trouble("rust-a", "silent")
        nginx = " ".join(self.nginx())
        self.script("bin/deaf-nginx", f'#!/bin/bash\ncase "$*" in *reload) exit 0;; esac\nexec {nginx} "$@"\n')
        self.assertIn("Rust is stopped, and Next answers", self.switch("all-off", code=4, ENO_ROUTE_NGINX=str(self.dir / "bin/deaf-nginx")))
        self.assertEqual((self.who("GET", "/api/demo"), self.gate_says()), ("next", "demo"))
        (self.dir / "requests.rust-a.trouble").unlink()
        # Rust may have answered since the first try: the second one owes its addresses again.
        (self.dir / "state/edge-purge-owed").unlink(missing_ok=True)
        (self.dir / "purges").write_text("")
        self.switch("off", "demo")
        self.assertEqual({tuple(p) for p in self.purges()}, {("eno.vn/.well-known/demo", "eno.vn/api/demo")})
        self.rust_again()

    def test_off_that_nginx_does_not_load_can_be_given_again(self):
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        self.broken_nginx()
        for _ in range(2):
            self.assertIn("demo IS NOT OFF", self.switch("off", "demo", code=1))
            self.assertEqual((self.on(), self.who("GET", "/api/demo"), self.gate_says()), ("demo-write", "rust-a", "demo,demo-write"))
        self.assertFalse((self.dir / "docker").exists())
        (self.dir / "conf.d/zz.conf").unlink()
        self.switch("off", "demo")
        self.assertEqual((self.who("GET", "/api/demo"), self.who("POST", "/api/demo"), self.gate_says()), ("next", "rust-a", "demo-write"))
        self.assertIn("demo is not on", self.switch("off", "demo", code=1))

    def test_one_group_that_is_off_says_nothing_about_another(self):
        self.switch("on", "demo")
        self.switch("on", "hang")
        # nginx loads it, but the proof fails: the note still lists both, and only one of them is Rust's.
        self.switch("off", "demo", code=1, ENO_ROUTE_THROUGH="http://127.0.0.1:9")
        self.settles("next", "GET", "/api/demo")
        self.assertEqual((self.gate_says(), self.on()), ("demo,hang", "hang"))
        self.trouble("rust-a", "503")
        self.assertEqual([m[0] for m in self.watchdog()], ["Rust service failed, everything is back on Next"])
        self.assertEqual((self.on(), self.gate_says(), self.who("GET", "/api/hang")), ("", "", "next"))

    def test_a_reader_that_goes_away_does_not_end_a_switch(self):
        """A lost SSH connection: the first line that is printed has nowhere to go."""
        for args, server in ((["on", "demo"], "rust-a"), (["slot", "b"], "rust-b"), (["off", "demo"], "next")):
            read, write = os.pipe()
            os.close(read)
            path = f"{self.dir}/bin:{os.environ['PATH']}"
            done = subprocess.run(["bash", str(self.dir / "rs/eno-route.sh"), *args], stdout=write, stderr=write, env=self.script_env(PATH=path))
            os.close(write)
            self.assertEqual((done.returncode, self.who("GET", "/api/demo")), (0, server), args)
            self.assertFalse((self.dir / "state/edge-purge-owed").exists(), "the purge at the end was not reached")

    def test_off_wins_over_a_switch_that_is_not_finished(self):
        self.switch("on", "demo-write")
        for args, wrong, port in ((["on", "demo"], "rust-a", "43003"), (["slot", "b"], "rust-b", "43013")):
            with self.subTest(args[0]):
                if args[0] == "slot":
                    self.switch("on", "demo")
                before = "demo-write" if args[0] == "on" else "demo"
                # The new answer is wrong, or for the slot there is none, so the switch goes on asking for a while.
                (self.dir / f"requests.{wrong}.404").touch()
                switching, said = self.in_background(*args, **({} if args[0] == "on" else {"ENO_ROUTE_THROUGH": "http://127.0.0.1:9"}))
                self.until(lambda: "demo" in self.on().split(",") and f"port={port} " in self.map.read_text())
                self.switch("off", before)
                switching.join()
                self.assertEqual(said[0].returncode, 1, said[0].stderr)
                self.assertIn("an 'off' was asked for meanwhile", said[0].stderr)
                self.assertEqual((self.on(), self.who("GET", "/api/demo"), self.who("POST", "/api/demo")), ("", "next", "next"))
                self.assertIn("port=43003", self.map.read_text())
                (self.dir / f"requests.{wrong}.404").unlink()

    def test_off_does_not_wait_for_an_answer_that_does_not_come(self):
        self.switch("on", "demo")
        # It asks through nginx, which waits 60 s here.
        script = self.dir / "rs/eno-route.sh"
        script.write_text(script.read_text().replace("ASK_S=35 ", "ASK_S=55 "))
        self.addCleanup(script.write_text, script.read_text().replace("ASK_S=55 ", "ASK_S=35 "))
        self.trouble("rust-b", "silent")
        slot, said = self.in_background("slot", "b")
        self.until(lambda: "port=43013" in self.map.read_text() and any(r[0] == "rust-b" for r in self.requests()))
        started = time.monotonic()
        off, _ = self.in_background("off", "demo")
        self.until(lambda: self.on() == "")
        # The map is written a moment before nginx has it: a question of that moment still goes to the silent Rust, so none waits long here.
        def back():
            try:
                return self.who("GET", "/api/demo", timeout=2) == "next"
            except TimeoutError:
                return False
        self.until(back)
        self.assertLess(time.monotonic() - started, 40)
        # Only its purge still waits, for the nginx worker that has the question.
        self.assertTrue(off.is_alive())
        slot.join()
        self.assertIn("an 'off' was asked for meanwhile", said[0].stderr)
        self.assertEqual((self.on(), self.who("GET", "/api/demo")), ("", "next"))

    def test_on_needs_the_flag_here_and_in_the_next_that_is_live(self):
        off = ROUTES.replace("on = true", "on = false", 1)
        (self.dir / "routes.toml").write_text(off)
        said = self.switch("on", "demo", code=1)
        self.assertIn("demo has `on = false`", said)
        self.assertIn("Commit that first, deploy Next, then switch it on", said)
        # Set in the checkout, but Next was deployed from a commit without it.
        (self.dir / "repo/rust/routes.toml").write_text(off)
        self.git("add", "rust/routes.toml")
        self.git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "off")
        (self.dir / "routes.toml").write_text(ROUTES)
        (self.dir / "deployed").write_text(self.git("rev-parse", "HEAD"))
        self.assertIn("in the Next that is live", self.switch("on", "demo", code=1))
        self.assertEqual((self.on(), self.requests()), ("", []))
        self.switch("on", "hang")
        # The way back never asks.
        (self.dir / "routes.toml").write_text(ROUTES.replace("on = true", "on = false"))
        self.switch("off", "hang")
        self.assertEqual(self.on(), "")

    def test_a_release_with_older_rules_than_next_is_not_switched_on(self):
        self.rust_release("a", self.commits[0])
        said = self.switch("on", "demo", code=1)
        self.assertIn(f"lacks {self.commits[1][:9]}", said)
        self.assertIn("deploy Rust first", said)
        self.rust_release("a", "f" * 40)
        self.assertIn("git does not know the Rust release fffffffff here: 'git fetch' in ", self.switch("on", "demo", code=1))
        self.rust_release("a", self.commits[0])
        # Next is as old: they fit.
        (self.dir / "deployed").write_text(self.commits[0])
        self.switch("on", "demo")
        # The way back never asks.
        (self.dir / "deployed").unlink()
        self.switch("off", "demo")
        self.assertIn("in the Next that is live", self.switch("on", "demo", code=1))
        self.assertEqual(self.on(), "")

    def test_on_does_not_wait_behind_an_off(self):
        off = self.lock("eno-route.lock.off", fcntl.LOCK_SH)
        self.assertIn("it goes first; nothing was changed", self.switch("on", "demo", code=1))
        # A release does wait.
        slot, said = self.in_background("slot", "b")
        time.sleep(1)
        self.assertTrue(slot.is_alive())
        self.assertIn("port=43003", self.map.read_text())
        off.close()
        slot.join()
        self.assertEqual(said[0].returncode, 0, said[0].stderr)
        # Two of them do not stop each other.
        self.lock("eno-route.lock.off", fcntl.LOCK_SH)
        self.switch("all-off")

    def test_a_purge_that_waits_delays_nobody(self):
        self.visitor("/api/demo")
        first, said = self.in_background("on", "demo")
        self.until((self.dir / "purges").exists)
        self.assertTrue(first.is_alive())
        second, said_too = self.in_background("off", "demo")
        self.until(lambda: self.on() == "")
        self.settles("next", "GET", "/api/demo")
        self.assertTrue(first.is_alive(), "the first switch still waits for the old worker")
        # Nor is the deploy's lock kept for it.
        self.lock("lock").close()
        (self.dir / "requests.hold").unlink()
        first.join()
        second.join()
        self.assertEqual((said[0].returncode, said_too[0].returncode), (0, 0), said[0].stderr + said_too[0].stderr)
        self.assertNotIn("still owed", self.switch("status"))
        self.assertFalse((self.dir / "edge/answer").exists())

    def test_a_debt_of_another_switch_is_not_forgotten(self):
        self.visitor("/api/demo")
        first, said = self.in_background("on", "demo")
        self.until((self.dir / "purges").exists)
        # What a switch writes before its reload; this one never came to its purge.
        with open(self.dir / "state/edge-purge-owed", "a") as f:
            f.write("eno.vn/api/other\n")
        (self.dir / "requests.hold").unlink()
        first.join()
        self.assertEqual(said[0].returncode, 0, said[0].stderr)
        self.assertIn("still owed", self.switch("status"))
        self.switch("purge")
        self.assertIn("eno.vn/api/other", self.purges()[-1])
        self.assertNotIn("still owed", self.switch("status"))

    def test_all_off_does_not_wait_for_a_switch_that_hangs(self):
        self.switch("on", "demo")
        nginx = " ".join(self.nginx())
        self.script("bin/stuck-nginx", f'#!/bin/bash\ncase "$*" in *-t) touch {self.dir}/hangs; while [ -e {self.dir}/slow-nginx ]; do sleep 0.1; done;; esac\nexec {nginx} "$@"\n')
        (self.dir / "hangs").unlink(missing_ok=True)
        (self.dir / "slow-nginx").touch()
        hanging, said = self.in_background("on", "demo-write", ENO_ROUTE_NGINX=str(self.dir / "bin/stuck-nginx"))
        self.until((self.dir / "hangs").exists)
        self.assertIn("going on without its lock", self.switch("all-off", ENO_ROUTE_OFF_WAIT="1"))
        self.assertEqual((self.on(), self.who("GET", "/api/demo")), ("", "next"))
        # It wakes up, and does not bring back what was on before it.
        (self.dir / "slow-nginx").unlink()
        hanging.join()
        self.assertEqual(said[0].returncode, 1)
        self.assertIn("that one stays", said[0].stderr)
        self.assertEqual((self.on(), self.who("GET", "/api/demo"), self.who("POST", "/api/demo")), ("", "next", "next"))

    def test_off_stands_although_next_is_being_replaced(self):
        self.switch("on", "demo")
        self.stop("next")
        try:
            for step in (["off", "demo"], ["all-off"]):
                self.assertIn("A deploy may be replacing it just now", self.switch(*step, code=1))
                self.assertEqual(self.on(), "")
        finally:
            self.start("next", 43001)
        self.settles("next", "GET", "/api/demo")

    def with_limit(self, limit, writes="240s", once="240s"):
        self.write_location(limit, writes, once)
        self.addCleanup(self.write_location, "60s")
        self.load(self.map.read_text())

    def trouble(self, name, what):
        (self.dir / f"requests.{name}.trouble").write_text(what)

    def test_rust_silent_a_read_goes_to_next_and_a_write_ends(self):
        for group in ("demo", "demo-write"):
            self.switch("on", group)
        self.with_limit("1s", "1s")
        self.trouble("rust-a", "silent")
        for method in ("GET", "HEAD"):
            started = time.monotonic()
            self.assertEqual((self.ask(method, "/api/demo")[0], self.who(method, "/api/demo")), (200, "next"))
            self.assertLess(time.monotonic() - started, 20)
        for method in ("POST", "DELETE"):
            self.log.write_text("")
            self.assertEqual(self.ask(method, "/api/demo", body=b"x")[0], 504)
            self.assertEqual([(r[0], r[1]) for r in self.requests()], [("rust-a", method)])
        # Next has a bad moment as the stand-in: that must not shut it out for the next visitors.
        self.trouble("next", "503")
        for _ in range(3):
            self.assertEqual(self.ask("GET", "/api/demo")[0], 503)
        (self.dir / "requests.next.trouble").unlink()
        self.assertEqual(self.ask("GET", "/api/demo")[0], 200)
        # Next's own addresses keep their 240 s.
        visit = self.visitor("/api/other")
        time.sleep(2.5)
        self.assertTrue(visit.is_alive())
        self.assertEqual((NGINX_DIR / "eno.conf").read_text().count("proxy_read_timeout 240s;"), 4)

    def test_a_write_may_take_longer_than_a_read(self):
        for group in ("demo", "demo-write"):
            self.switch("on", group)
        self.with_limit("1s")
        self.trouble("rust-a", "slow")
        self.log.write_text("")
        for method in ("POST", "DELETE"):
            got = self.ask(method, "/api/demo", body=b"x")
            self.assertEqual((got[0], dict(got[1])["x-stub"]), (200, "rust-a"))
        self.assertEqual([(r[0], r[1]) for r in self.requests()], [("rust-a", "POST"), ("rust-a", "DELETE")])
        self.assertEqual(self.who("GET", "/api/demo"), "next")

    def test_a_write_that_rust_does_not_take_is_logged_as_a_stand_in(self):
        self.switch("on", "demo")
        self.switch("on", "demo-write")
        log = self.dir / "logs/eno-vn.access.log"
        self.stop("rust-a")
        try:
            log.write_text("")
            self.assertEqual(self.ask("POST", "/api/demo", body=b"x")[0], 200)
            self.assertEqual(self.ask("GET", "/api/demo")[0], 200)
            self.until(lambda: len(log.read_text().splitlines()) == 2)
            self.assertEqual([line.rpartition(" ")[2] for line in log.read_text().splitlines()], ["eno-rs=stand-in", "eno-rs=stand-in"])
            seen = self.watch_reads(log)
            self.assertEqual((len(seen["bad"]), len(seen["rust"]["bad"])), (0, 2))
            # Nobody at all: Next's fault as well, for what it was asked.
            self.stop("next")
            log.write_text("")
            self.assertEqual((self.ask("POST", "/api/demo", body=b"x")[0], self.ask("GET", "/api/demo")[0]), (502, 502))
            self.until(lambda: len(log.read_text().splitlines()) == 2)
            seen = self.watch_reads(log)
            self.assertEqual((len(seen["bad"]), len(seen["rust"]["bad"])), (2, 2))
        finally:
            self.start("rust-a", 43003)
            if "next" not in self.stubs:
                self.start("next", 43001)

    def test_the_bridge_is_the_one_of_eno_conf(self):
        def directives(file, name):
            text = (HERE.parent / file).read_text()
            body = text[text.index(f"location {name} {{"):]
            return [line.split("#")[0].strip() for line in body[:re.search(r"(?m)^ *\}$", body).start()].splitlines()[1:] if line.split("#")[0].strip()]
        self.assertEqual(directives("rs/eno-rs-location.conf", "@eno_rs_bridge"), [*directives("nginx/eno.conf", "@eno_vn_bridge"), "access_log /var/log/nginx/eno-vn.access.log eno_rs;",
            "access_log /var/log/nginx/eno-times.log eno_times if=$eno_timed;"])

    def watch_reads(self, log):
        spec = importlib.util.spec_from_file_location("watch", HERE.parent / "deploy-gate/eno-deploy-watch.py")
        watch = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(watch)
        watch.ACCESS_LOGS = (str(log),)
        return watch.requests(time.time() - 60, time.time() + 1)

    def test_a_get_that_spends_a_code_arrives_once(self):
        self.switch("on", "callback")
        self.assertEqual(self.who("GET", "/auth/callback?code=x"), "rust-a")
        self.with_limit("1s")
        self.start("bridge", 43011)
        self.addCleanup(self.stop, "bridge")
        # Longer than any other read may take, and it is still Rust's answer.
        self.trouble("rust-a", "slow")
        for method, status in (("GET", 307), ("HEAD", 405)):
            self.log.write_text("")
            self.assertEqual(self.ask(method, "/auth/callback?code=x")[0], status)
            self.assertEqual([(r[0], r[1], r[2]) for r in self.requests()], [("rust-a", method, "/auth/callback?code=x")])
        # Whatever goes wrong after that: nobody else gets the code.
        for trouble in ("502", "504", "500"):
            self.trouble("rust-a", trouble)
            self.log.write_text("")
            self.assertEqual(self.ask("GET", "/auth/callback?code=x")[0], int(trouble))
            self.assertEqual([r[0] for r in self.requests()], ["rust-a"], trouble)
        self.with_limit("1s", once="1s")
        self.trouble("rust-a", "silent")
        self.log.write_text("")
        self.assertEqual([self.ask(method, "/auth/callback?code=x")[0] for method in ("GET", "HEAD")], [504, 504])
        self.assertEqual([r[0] for r in self.requests()], ["rust-a", "rust-a"])
        self.stop("rust-a")
        try:
            # A server that takes the connection and dies: it may have read the code.
            with socket.create_server(("127.0.0.1", 43003), backlog=9) as dying:
                def die():
                    taken = dying.accept()[0]
                    taken.recv(50)
                    taken.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                    taken.close()
                threading.Thread(target=die, daemon=True).start()
                self.log.write_text("")
                self.assertEqual(self.ask("GET", "/auth/callback?code=x")[0], 502)
                self.assertEqual(self.requests(), [])
            # No connection: Next has the code to itself. Its HEAD would spend it.
            self.assertEqual(self.ask("HEAD", "/auth/callback?code=x")[0], 502)
            self.assertEqual(self.requests(), [])
            self.assertEqual(self.who("GET", "/auth/callback?code=x"), "next")
            self.assertEqual([(r[0], r[1], r[2]) for r in self.requests()], [("next", "GET", "/auth/callback?code=x")])
            # And the bridge never gets it, whatever Next does.
            self.trouble("next", "502")
            self.log.write_text("")
            self.assertEqual(self.ask("GET", "/auth/callback?code=x")[0], 502)
            self.assertEqual([r[0] for r in self.requests()], ["next"])
            self.stop("next")
            try:
                self.log.write_text("")
                self.assertEqual(self.ask("GET", "/auth/callback?code=x")[0], 502)
                self.assertEqual(self.requests(), [])
            finally:
                (self.dir / "requests.next.trouble").unlink()
                self.start("next", 43001)
        finally:
            self.start("rust-a", 43003)
        # The neighbour in another spelling, and everything after `off`, is Next's.
        self.assertEqual(self.who("GET", "/auth/callback/x"), "next")
        self.switch("off", "callback")
        self.assertEqual(self.who("GET", "/auth/callback?code=x"), "next")

    def test_a_head_that_would_run_the_get_is_found_before_the_switch(self):
        spends = self.dir / "requests.head-spends"
        self.addCleanup(spends.unlink)
        # Each address is asked: the `Allow` of both says the same whether HEAD has an answer of its own or runs the GET.
        for path in ("/auth/callback", "/auth/confirm"):
            spends.write_text(path)
            self.log.write_text("")
            said = self.switch("on", "callback", code=1)
            self.assertIn(f"HEAD {path} with: 307", said)
            self.assertIn("nothing was changed", said)
            self.assertEqual((self.on(), {r[0] for r in self.requests()}), ("", {"rust-a"}), path)

    def test_once_needs_an_nginx_that_knows_it(self):
        for file, line in (("eno-rs-location.conf", "location @eno_rs_once {"), ("eno-rs-route.conf", "if ($eno_rs = eno_rs_once) {")):
            snippet = self.dir / "snippets" / file
            fine = snippet.read_text()
            self.assertEqual(fine.count(line), 1)
            snippet.write_text(fine.replace(line, line.replace("eno_rs_once", "eno_rs_elsewhere")))
            try:
                said = self.switch("on", "callback", code=1)
            finally:
                snippet.write_text(fine)
            self.assertIn("nginx has no location @eno_rs_once", said)
            self.assertEqual((self.on(), self.requests()), ("", []))

    def test_which_answers_of_rust_go_on_to_next(self):
        for group in ("demo", "demo-write"):
            self.switch("on", group)
        # None: a 502, 503 or 504 of a route is about an outside service, which Next would ask once more.
        for status in ("502", "503", "504", "500", "404", "429"):
            self.trouble("rust-a", status)
            for method in ("GET", "HEAD", "POST"):
                self.log.write_text("")
                got = self.ask(method, "/api/demo", body=b"x" if method == "POST" else None)
                self.assertEqual((got[0], dict(got[1])["x-stub"]), (int(status), "rust-a"))
                self.assertEqual([r[0] for r in self.requests()], ["rust-a"], (status, method))

    def test_both_down_the_swap_bridge_answers(self):
        for group in ("demo", "demo-write"):
            self.switch("on", group)
        self.start("bridge", 43011)
        self.stop("rust-a")
        self.stop("next")
        try:
            self.assertEqual(self.who("GET", "/api/demo"), "bridge")
            self.assertEqual(self.ask("POST", "/api/demo", body=b"x")[0], 502)
            self.assertEqual({r[1] for r in self.requests() if r[0] == "bridge"}, {"GET"})
        finally:
            self.stop("bridge")
            self.start("rust-a", 43003)
            self.start("next", 43001)

    def test_the_log_says_who_answered(self):
        self.switch("on", "demo")
        self.with_limit("1s")
        log = self.dir / "logs/eno-vn.access.log"
        log.write_text("")
        self.ask("GET", "/api/demo?q=typed&lat=10.5&page=2", Referer="https://eno.vn/a?q=typed")
        self.ask("GET", "/api/other", **{"User-Agent": '" eno-rs=rust'})
        self.trouble("rust-a", "500")
        self.ask("GET", "/api/demo")
        self.trouble("rust-a", "silent")
        self.ask("GET", "/api/demo")
        self.until(lambda: len(log.read_text().splitlines()) == 4)
        lines = log.read_text().splitlines()
        self.assertEqual([re.sub(r'.*"(?: eno-rs=)?', "", line) for line in lines], ["rust", "", "rust", "stand-in"])
        # What somebody typed or where the pin stood is kept no more than by the format of eno.conf.
        self.assertNotIn("typed", log.read_text())
        self.assertIn('"GET /api/demo?-&page=2 HTTP/1.1" 200', lines[0])
        eno, rust = (re.search(rf"(?m)^log_format {name} '(.*)';$", (HERE.parent / file).read_text())[1] for name, file in (("eno", "nginx/eno.conf"), ("eno_rs", "rs/eno-rs-map.off.conf")))
        self.assertEqual(rust, eno + " eno-rs=$eno_rs_by")
        # And the watch after a deploy understands it.
        seen = self.watch_reads(log)
        self.assertEqual((len(seen["all"]), len(seen["bad"]), len(seen["rust"]["all"]), len(seen["rust"]["bad"])), (2, 0, 3, 2))

    def test_a_partner_group_needs_the_way_to_next_and_a_look_at_a_key(self):
        file = self.dir / "snippets/eno-rs-location.conf"
        fine = file.read_text()
        file.write_text(fine.replace("location @eno_rs_to_next {", "location @eno_rs_elsewhere {"))
        try:
            for group in ("partner", "chat", "thread", "begin", "everyday", "cases", "person", "shop", "address", "down", "sold", "guide", "staff", "question", "button", "hidden", "review"):
                said = self.switch("on", group, code=1)
                self.assertIn("nginx has no location @eno_rs_to_next", said)
                self.assertIn("nothing was changed", said)
        finally:
            file.write_text(fine)
        self.assertEqual((self.on(), self.requests()), ("", []))
        # The stub answers the wanted words only to a key.
        self.switch("on", "partner")
        self.assertEqual(self.on(), "partner")

    def test_a_listing_is_taken_down_only_where_both_releases_of_next_take_the_note(self):
        for group in ("down", "sold"):
            for image, said in (("serving", "the Next that serves does not take the notes"), ("prev", "eno-vn:prev, which a rollback brings back, does not take the notes")):
                for code, words in (("4", said), ("125", "cannot look into")):
                    with self.subTest(group=group, image=image, code=code):
                        (self.dir / f"docker-{image}").write_text(code)
                        answer = self.switch("on", group, code=1)
                        self.assertIn(words, answer)
                        self.assertIn("nothing was changed", answer)
                        self.assertEqual((self.on(), self.requests()), ("", []))
                        (self.dir / f"docker-{image}").unlink()
            # Both have it: the next question is put to the Rust server, and the one of this stand has no such address.
            self.assertIn(f"127.0.0.1:{PORTS['3003']} does not have", self.switch("on", group, code=1))
        # However long Docker takes, an `off` goes at once.
        slow = self.dir / "docker-slow"
        slow.touch()
        switch = threading.Thread(target=self.run_script, args=("on", group))
        switch.start()
        self.until(lambda: not slow.exists())
        before = time.monotonic()
        self.switch("all-off", ENO_ROUTE_OFF_WAIT="60")
        self.assertLess(time.monotonic() - before, 20)
        switch.join(60)
        # Nobody else is asked for it.
        (self.dir / "docker").unlink()
        self.switch("on", "demo")
        self.assertFalse((self.dir / "docker").exists())

    def test_an_all_off_that_goes_ahead_meanwhile_stays(self):
        # Held at its first or second question of that kind (the look before the lock, the new map under it), or where it asks the other slot. With
        # something on, and with nothing on: then the map of the `all-off` reads like the one before it.
        for args, program, words, nth, before, locked in (
            (["on", "demo-write"], "python3", "*demo,demo-write*", 1, "demo", True), (["on", "demo"], "python3", "*--on?demo*", 1, None, False),
            (["on", "demo"], "python3", "*--on?demo*", 2, None, True), (["slot", "b"], "paste", "*", 1, "demo", True), (["slot", "b"], "paste", "*", 1, None, True)):
            with self.subTest(args, before=before, locked=locked):
                if before:
                    self.switch("on", before)
                hold, reached, calls = self.dir / "hold", self.dir / "reached", self.dir / "calls"
                hold.touch()
                self.script(f"bin/{program}", f"""#!/bin/bash
case "$*" in {words}) echo >> {calls}; if [ "$(grep -c '' {calls})" = {nth} ]; then touch {reached}; while [ -e {hold} ]; do sleep 0.05; done; fi;; esac
exec {shutil.which(program)} "$@"
""")
                said = []
                switch = threading.Thread(target=lambda: said.append(self.run_script(*args)))
                switch.start()
                try:
                    self.until(reached.exists)
                    self.assertEqual("going on without its lock" in self.switch("all-off", ENO_ROUTE_OFF_WAIT="0"), locked)
                    self.assertEqual((self.map.read_text(), switch.is_alive()), (self.off_map, True))
                finally:
                    hold.unlink()
                    switch.join(60)
                    for name in (f"bin/{program}", "reached", "calls"):
                        (self.dir / name).unlink(missing_ok=True)
                self.assertEqual(said[0].returncode, 1, said[0].stdout + said[0].stderr)
                self.assertIn("an 'off' went ahead, and it stays; nothing was changed", said[0].stderr)
                self.assertEqual((self.map.read_text(), self.who("GET", "/api/demo"), self.who("POST", "/api/demo")), (self.off_map, "next", "next"))
                # It could not clear its own note while the other one held the lock.
                self.switch("all-off")

    def test_a_probe_must_find_what_the_group_says(self):
        picky, through = self.dir / "requests.rust-a.picky", self.dir / "requests.rust-a.picky-nginx"
        for wrong in ('{"good": false}', "X-Count: 0|{}", "", '{"x-count: 0": 1}'):
            with self.subTest(wrong):
                picky.write_text(wrong)
                self.log.write_text("")
                said = self.switch("on", "picky", code=1)
                self.assertIn("no line of it matches probe_has: x-count: [1-9]|", said)
                self.assertIn("nothing was changed", said)
                # Asked at the container alone: no visitor was sent there.
                self.assertEqual((self.on(), [r[0] for r in self.requests()]), ("", ["rust-a"]))
        for fine in ('{"good": true}', "X-Count: 12|{}", "one line\n$(touch pwned) *"):
            with self.subTest(fine):
                picky.write_text(fine)
                self.switch("on", "picky")
                self.switch("off", "picky")
        self.assertEqual(list(self.dir.glob("**/pwned")), [])
        with self.subTest("right at the container, wrong through nginx"):
            through.write_text("nothing")
            self.assertIn("no line of the answer matches probe_has", self.switch("on", "picky", code=1))
            self.assertEqual(self.on(), "")
            through.unlink()
        with self.subTest("an outside fault stops neither a release nor another group nor the way back"):
            self.switch("on", "picky")
            picky.write_text("nothing")
            (self.dir / "requests.next.picky").write_text("nothing")
            self.switch("slot", "b")
            self.switch("slot", "a")
            self.switch("on", "demo")
            self.switch("off", "picky")
            self.assertEqual((self.on(), self.who("GET", "/api/picky")), ("demo", "next"))

    def watchdog(self, code=0, **env):
        (self.dir / "job-watch.py").write_text(f"""import json, os
def send(subject, text):
    if os.path.exists({str(self.dir / "mail-fails")!r}): return None
    with open({str(self.dir / "mail")!r}, "a") as f: f.write(json.dumps([subject, text]) + "\\n")
    return "test mail"
""")
        path = f"{self.dir}/bin:{os.environ['PATH']}"
        done = subprocess.run([sys.executable, "-I", "-B", str(self.dir / "rs/eno-rs-watchdog.py")], capture_output=True, text=True, env={**self.script_env(PATH=path),
                              "ENO_JOB_WATCH": str(self.dir / "job-watch.py"), "ENO_RS_WATCHDOG_STATE": str(self.dir / "state/watchdog.json"), "ENO_RS_WATCHDOG_PAUSE": "0.2", **env})
        self.assertEqual(done.returncode, code, done.stdout + done.stderr)
        mail = self.dir / "mail"
        mails = [json.loads(line) for line in mail.read_text().splitlines()] if mail.exists() else []
        mail.unlink(missing_ok=True)
        return mails

    def ten_minutes_later(self):
        file = self.dir / "state/watchdog.json"
        state = json.loads(file.read_text())
        file.write_text(json.dumps({k: v - 600 if k in ("tried", "purged") else v for k, v in state.items()}))

    def test_the_watchdog(self):
        for name in ("mail", "mail-fails", "state/watchdog.json"):
            (self.dir / name).unlink(missing_ok=True)
        with self.subTest("nothing on: it asks nobody"):
            self.trouble("rust-a", "503")
            self.assertEqual((self.watchdog(), self.requests()), ([], []))
        with self.subTest("well, or bad for a moment"):
            (self.dir / "requests.rust-a.trouble").unlink()
            self.switch("on", "demo")
            before = self.map.read_text()
            self.assertEqual(self.watchdog(), [])
            self.trouble("rust-a", "503")
            better = threading.Timer(1.5, (self.dir / "requests.rust-a.trouble").unlink)
            better.start()
            self.assertEqual(self.watchdog(ENO_RS_WATCHDOG_PAUSE="1.5"), [])
            better.join()
            self.assertEqual(self.map.read_text(), before)
        with self.subTest("the slot nginx uses is the one that counts"):
            self.trouble("rust-b", "503")
            self.assertEqual(self.watchdog(), [])
            (self.dir / "requests.rust-b.trouble").unlink()
        with self.subTest("bad, while a deploy holds its lock: off, one email, and it stays off"):
            self.trouble("rust-a", "503")
            held = self.lock("lock")
            (self.dir / "purges").write_text("")
            (subject, text), = self.watchdog()
            held.close()
            # The database may be what is down: the edge keeps its other pages.
            self.assertEqual({tuple(p) for p in self.purges()}, {("eno.vn/.well-known/demo", "eno.vn/api/demo")})
            self.assertEqual((subject, self.on()), ("Rust service failed, everything is back on Next", ""))
            self.assertIn("It was answering for: demo", text)
            self.assertIn("it answers 503", text)
            self.assertEqual(self.who("GET", "/api/demo"), "next")
            (self.dir / "requests.rust-a.trouble").unlink()
            self.assertEqual((self.watchdog(), self.on()), ([], ""))
        with self.subTest("Next does not answer either: nothing changes"):
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.stop("next")
            before = self.workers()
            self.assertEqual((self.watchdog(code=1), self.on(), self.workers()), ([], "demo", before))
            self.start("next", 43001)
            (self.dir / "requests.rust-a.trouble").unlink()
            self.switch("off", "demo")
        with self.subTest("the whole server stalled, and is back"):
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.stop("next")
            def back():
                self.until(lambda: sum(r[2] == "/readyz" for r in self.requests()) >= 4)
                time.sleep(1)
                (self.dir / "requests.rust-a.trouble").unlink()
                self.start("next", 43001)
            self.log.write_text("")
            coming = threading.Thread(target=back)
            coming.start()
            try:
                self.assertEqual((self.watchdog(ENO_RS_WATCHDOG_PAUSE="6"), self.on()), ([], "demo"))
            finally:
                coming.join()
            self.switch("off", "demo")
        with self.subTest("somebody switched off while it waited"):
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.stop("next")
            self.log.write_text("")
            def quicker():
                for looks in 2, 4:   # `until` waits 30 s, four looks take 36
                    self.until(lambda: sum(r[2] == "/readyz" for r in self.requests()) >= looks)
                time.sleep(1)
                self.start("next", 43001)
                self.switch("off", "demo")
            coming = threading.Thread(target=quicker)
            coming.start()
            try:
                self.assertEqual((self.watchdog(ENO_RS_WATCHDOG_PAUSE="12"), self.on()), ([], ""))
            finally:
                coming.join()
                (self.dir / "requests.rust-a.trouble").unlink()
        with self.subTest("dead, and the mail does not go out at first"):
            self.switch("on", "demo")
            self.stop("rust-a")
            (self.dir / "mail-fails").touch()
            try:
                self.assertEqual((self.watchdog(code=1), self.on()), ([], ""))
                (self.dir / "mail-fails").unlink()
                self.assertEqual([m[0] for m in self.watchdog()], ["Rust service failed, everything is back on Next"])
                self.assertEqual(self.watchdog(), [])
            finally:
                self.start("rust-a", 43003)
        with self.subTest("nginx refuses its configuration: Rust is stopped, told once, tried again after ten minutes, and told again"):
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.broken_nginx()
            (subject, text), = self.watchdog()
            self.assertEqual(subject, "Rust service failed and was stopped, nginx needs a hand")
            self.assertIn("It was answering for: demo", text)
            self.assertEqual(self.who("GET", "/api/demo"), "next")
            (self.dir / "docker").unlink()
            self.assertEqual((self.watchdog(), (self.dir / "docker").exists()), ([], False))
            (self.dir / "conf.d/zz.conf").unlink()
            self.ten_minutes_later()
            self.assertEqual([m[0] for m in self.watchdog()], ["Rust service failed, everything is back on Next"])
            self.assertEqual((self.watchdog(), self.gate_says()), ([], ""))
            (self.dir / "requests.rust-a.trouble").unlink()
            self.rust_again()
        with self.subTest("Rust cannot be stopped either"):
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.broken_nginx()
            (self.dir / "docker-fails").touch()
            self.assertEqual([m[0] for m in self.watchdog(code=1)], ["Rust service failed and COULD NOT BE SWITCHED OFF"])
            self.assertEqual(self.watchdog(code=1), [])
            for leave in "conf.d/zz.conf", "docker-fails":
                (self.dir / leave).unlink()
        with self.subTest("somebody has mended nginx and reloaded it: no reload, no purge, no mail"):
            subprocess.run([*self.nginx(), "-s", "reload"], check=True, capture_output=True)
            self.settles("next", "GET", "/api/demo")
            self.ten_minutes_later()
            state = json.loads((self.dir / "state/watchdog.json").read_text())
            (self.dir / "state/watchdog.json").write_text(json.dumps({**state, "purges": 0}))
            (self.dir / "purges").write_text("")
            before = self.workers()
            self.assertEqual((self.watchdog(), self.purges(), self.workers(), self.gate_says()), ([], [], before, ""))
        with self.subTest("and a new failure in the same hour is told"):
            (self.dir / "requests.rust-a.trouble").unlink()
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.broken_nginx()
            self.assertEqual([m[0] for m in self.watchdog()], ["Rust service failed and was stopped, nginx needs a hand"])
            (self.dir / "conf.d/zz.conf").unlink()
            # A person ends it by hand; that must not silence the next one either.
            self.switch("all-off")
            self.rust_again()
            (self.dir / "requests.rust-a.trouble").unlink()
            self.assertEqual(self.watchdog(), [])
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.broken_nginx()
            self.ten_minutes_later()
            self.assertEqual([m[0] for m in self.watchdog()], ["Rust service failed and was stopped, nginx needs a hand"])
            (self.dir / "conf.d/zz.conf").unlink()
            self.switch("all-off")
            self.rust_again()
            (self.dir / "requests.rust-a.trouble").unlink()
            self.assertEqual(self.watchdog(), [])
        with self.subTest("a person mended it and switched it on again before that"):
            self.switch("on", "demo")
            (self.dir / "state/watchdog.json").write_text('{"failed": 1}')
            self.assertEqual((self.watchdog(), self.on()), ([], "demo"))
            self.switch("off", "demo")
            self.assertEqual(self.watchdog(), [])
        with self.subTest("Next was away for the moment of the proof: no false alarm, and no second all-off"):
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.script("once.sh", f"[ \"$1\" = purge ] || echo x >> {self.dir}/tried\nENO_ROUTE_THROUGH=http://127.0.0.1:9 exec bash {self.dir}/rs/eno-route.sh \"$1\"\n")
            self.assertEqual([m[0] for m in self.watchdog(ENO_ROUTE_SCRIPT=str(self.dir / "once.sh"))], ["Rust service failed, everything is back on Next"])
            self.assertEqual((self.dir / "tried").read_text(), "x\n")
            (self.dir / "requests.rust-a.trouble").unlink()
        with self.subTest("Cloudflare does not answer: the mail is out before, and the purge is tried again later"):
            self.switch("on", "demo")
            self.trouble("rust-a", "503")
            self.script("order.sh", f"[ \"$1\" != purge ] || {{ [ -s {self.dir}/mail ] && touch {self.dir}/mail-was-first; exit 3; }}\nexec bash {self.dir}/rs/eno-route.sh \"$1\"\n")
            (self.dir / "purges").write_text("")
            self.assertEqual([m[0] for m in self.watchdog(ENO_ROUTE_SCRIPT=str(self.dir / "order.sh"))], ["Rust service failed, everything is back on Next"])
            self.assertTrue((self.dir / "mail-was-first").exists())
            self.assertEqual((self.purges(), self.watchdog(), self.purges()), ([], [], []))
            # Another switch owes everything. That is not the watchdog's to purge.
            with open(self.dir / "state/edge-purge-owed", "a") as f:
                f.write("tags\n")
            self.ten_minutes_later()
            self.assertEqual(self.watchdog(), [])
            self.assertEqual({tuple(p) for p in self.purges()}, {("eno.vn/.well-known/demo", "eno.vn/api/demo")})
            (self.dir / "requests.rust-a.trouble").unlink()
        units = [(HERE / f"eno-rs-watchdog.{kind}").read_text() for kind in ("service", "timer")]
        self.assertIn("ExecStart=/usr/bin/python3 -I -B /opt/eno/app/infra/vn-node/rs/eno-rs-watchdog.py\n", units[0])

    def test_only_a_probe_from_this_machine_learns_who_answered(self):
        self.switch("on", "demo")
        def served(**headers):
            return dict(self.ask("GET", "/api/demo", **headers)[1]).get("X-Eno-Served")
        self.assertIsNone(served())
        self.assertIsNone(served(**{"X-Eno-Probe": "1"}))
        self.assertIsNone(served(**{"X-Eno-Probe": "1", "CF-Ray": ""}))
        self.assertEqual(served(**{"X-Eno-Probe": "1", "CF-Ray": "", "CF-Connecting-IP": ""}), "127.0.0.1:43003")


class Routes(unittest.TestCase):
    def tool(self, *args, routes=None):
        env = dict(os.environ)
        if routes is not None:
            with tempfile.NamedTemporaryFile("w", suffix=".toml") as f:
                f.write(routes)
                f.flush()
                return subprocess.run([sys.executable, str(HERE / "eno-route-map.py"), *args], capture_output=True, text=True, env={**env, "ENO_ROUTES": f.name})
        return subprocess.run([sys.executable, str(HERE / "eno-route-map.py"), *args], capture_output=True, text=True, env=env)

    def test_the_repos_own_file(self):
        self.assertEqual(self.tool("map").stdout, (HERE / "eno-rs-map.off.conf").read_text(), "write it again: eno-route-map.py map > eno-rs-map.off.conf")
        self.assertNotIn("~^", self.tool("map").stdout)
        names = [line.split()[0] for line in self.tool("list").stdout.splitlines()]
        self.assertEqual(self.tool("map", "--on", ",".join(names)).returncode, 0)

    def test_what_a_group_may_not_say(self):
        good = ROUTES.split("\n\n")[0]
        self.assertEqual(self.tool("list", routes=good).returncode, 0)
        for old, new in (
            ('"/api/demo",', '"/listings",'), ('"/api/demo",', '"/api/demo/",'), ('"/api/demo",', '"/api//demo",'), ('"/api/demo",', '"/api/../demo",'),
            ('"/api/demo",', '"/api/(.*)",'), ('"/api/demo",', '"/api/a b",'), ('"/api/demo",', '"/api/demo?x",'), ('"/api/demo",', '"/api/demo\\n",'),
            ('"/api/demo",', '"/api/x{id}",'), ('"/api/demo",', '"/api/demo", "/api/demo",'), ('"/api/demo",', '"/api/demo", "/api/{any}",'),
            ('"GET", "HEAD", "OPTIONS"', '"GET", "TRACE"'), ('"GET", "HEAD", "OPTIONS"', '"get"'), ('"GET", "HEAD", "OPTIONS"', ""), ('"GET", "HEAD", "OPTIONS"', '"HEAD"'),
            ('probe = "/api/demo?probe=1"', ""), ('probe = "/api/demo', 'probe = "/api/other'), ("on = true", 'on = "no"'), ('owner = "test"', ""),
            ('name = "demo"', 'name = "de,mo"'), ("on = true", "on = true\nofff = true"),
        ):
            with self.subTest(new):
                self.assertIn(old, good)
                result = self.tool("list", routes=good.replace(old, new))
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn("routes.toml: ", result.stderr)
        # The refusal of a guest is a probe only with its words.
        asks = 'probe = "/api/demo?probe=1"'
        guest = good.replace(asks, asks + '\nprobe_status = 401\nprobe_has = "auth"')
        self.assertEqual(self.tool("probes", "demo", routes=guest).stdout.splitlines()[0], "GET /api/demo?probe=1 401 auth")
        self.assertEqual(self.tool("probes", "demo", routes=guest.replace("401", "405")).stdout.splitlines()[0], "GET /api/demo?probe=1 405 auth")
        self.assertEqual(self.tool("probes", "demo", routes=guest.replace("401", "400")).stdout.splitlines()[0], "GET /api/demo?probe=1 400 auth")
        for wrong in (guest.replace("401", "500"), guest.replace("401", '"401"'), guest.replace('probe_has = "auth"', "")):
            with self.subTest(wrong):
                self.assertIn("`probe_status` is 401", self.tool("list", routes=wrong).stderr)
        # What spends a code: said to do so, with its HEAD, by whole addresses.
        sign_in = "[[group]]" + ROUTES.split("[[group]]")[-1]
        self.assertEqual(self.tool("list", routes=sign_in).returncode, 0)
        [line] = [line for line in self.tool("map", "--on", "callback", routes=sign_in).stdout.splitlines() if line.startswith('  "~^eno')]
        self.assertIn('(?:GET|HEAD) (?:/auth/callback|/auth/confirm)(?:\\?|$)" eno_rs_once;', line)
        for old, new, why in (("once = true\n", "", "`once` is"), ("once = true", "once = false", "`once` is"), ("once = true", 'once = "yes"', "`once` is"),
                              ('"GET", "HEAD"', '"GET"', "names GET and HEAD"), ('"/auth/confirm"]', '"/auth/{what}"]', "not a path"),
                              ('"/auth/confirm"]', '"/auth/escape"]', "not a path")):
            with self.subTest(new):
                self.assertIn(why, self.tool("list", routes=sign_in.replace(old, new)).stderr)
        # A single file outside those roots is taken by its whole address only.
        self.assertEqual(self.tool("list", routes=good.replace('"/api/demo",', '"/api/demo", "/robots.txt",')).returncode, 0)
        for other in ('"/robots.txt.bak",', '"/app/x",', '"/md/homes",'):
            with self.subTest(other):
                self.assertEqual(self.tool("list", routes=good.replace('"/api/demo",', '"/api/demo", ' + other)).returncode, 1)
        # Next's own routes beside a pattern.
        beside = good.replace('"/api/demo/{id}/x"', '"/api/geocode/{what}"')
        self.assertIn("/api/geocode/search", self.tool("list", routes=beside).stderr)
        self.assertEqual(self.tool("list", routes=beside.replace('"/api/geocode/{what}"', NEXT_GEOCODE)).returncode, 0)
        # Not where they answer none of the group's methods; a file that hands its methods on may answer any.
        taken = '[[group]]\nname = "d"\nowner = "x"\non = false\nmethods = ["DELETE"]\npaths = ["/api/notifications/{id}"]\n'
        self.assertEqual(self.tool("list", routes=taken).returncode, 0)
        self.assertIn("/api/notifications/read", self.tool("list", routes=taken.replace('"DELETE"', '"DELETE", "POST"')).stderr)
        self.assertIn("/api/mcp/ads", self.tool("list", routes=taken.replace("notifications", "mcp")).stderr)
        self.assertIn("no such group", self.tool("map", "--on", "nope").stderr)

    def test_a_pattern_may_leave_an_address_out(self):
        # `except` names what the group itself does not answer: it stays with the group that has it, or with Next.
        reads = ('[[group]]\nname = "a"\nowner = "x"\non = false\nmethods = ["GET", "HEAD"]\npaths = ["/api/conversations/{id}"]\n'
                 'except = ["/api/conversations/unread"]\nprobe = "/api/conversations/probe"\n')
        own = '\n[[group]]\nname = "b"\nowner = "x"\non = false\nmethods = ["GET"]\npaths = ["/api/conversations/unread"]\nprobe = "/api/conversations/unread"\n'
        for routes in (reads + own, own + "\n" + reads):
            self.assertEqual(self.tool("list", routes=routes).returncode, 0)
        line = 'except = ["/api/conversations/unread"]\n'
        self.assertIn("/api/conversations/unread", self.tool("list", routes=reads.replace(line, "")).stderr)
        for wrong in ('"/api/conversations/unread/x"', '"/api/conversations/{x}"', '"/api/conversations/{id}"', "5"):
            with self.subTest(wrong):
                self.assertIn("`except` lists plain addresses", self.tool("list", routes=reads.replace(line, f"except = [{wrong}]\n")).stderr)
        made = self.tool("map", "--on", "a", routes=reads + own)
        self.assertEqual(made.returncode, 0, made.stderr)
        self.assertIn("  # route a /api/conversations/{id} GET HEAD\n", made.stdout)
        [line] = [line for line in made.stdout.splitlines() if line.startswith('  "~^')]
        taken = re.compile(line.split('"')[1][1:])
        for name, rust in (("k1", True), ("k1?opened=1", True), ("unread", False), ("unread?x=1", False), ("unread-1", True), ("unreadable", True), ("k1/messages", False)):
            with self.subTest(name):
                self.assertEqual(bool(taken.match(f"eno.vn GET /api/conversations/{name}")), rust)

    def test_a_pattern_may_be_a_part_of_a_name(self):
        good = ROUTES.split("\n\n")[0]
        part = good.replace('"/api/demo/{id}/x"', '"/sitemaps/listings-{k}.xml"')
        made = self.tool("map", "--on", "demo", routes=part)
        self.assertEqual(made.returncode, 0, made.stderr)
        [line] = [line for line in made.stdout.splitlines() if line.startswith('  "~^') and "eno_rs_read" in line]
        taken = re.compile(line.split('"')[1][1:].replace("\\\\", "\\"))
        for name, rust in (("listings-0.xml", True), ("listings-199.xml", True), ("listings-0.xml?x=1", True), ("pages.xml", False), ("vi.xml", False), ("ko.xml", False),
                           ("bing-folders.xml", False), ("listings-.xml", False), ("listings-0.xml/x", False), ("listings-a/b.xml", False), ("listings-0xxml", False)):
            with self.subTest(name):
                self.assertEqual(bool(taken.match(f"eno.vn GET /sitemaps/{name}")), rust)
        for paths, code in (('"/sitemaps/listings-{k}.xml", "/sitemaps/pages.xml"', 0), ('"/sitemaps/listings-{}.xml"', 1), ('"/sitemaps/listings-{a}{b}.xml"', 1),
                            ('"/sitemaps/-{k}.xml"', 1), ('"/sitemaps/{k}.xml"', 1)):
            with self.subTest(paths):
                self.assertEqual(self.tool("list", routes=good.replace('"/api/demo/{id}/x"', paths)).returncode, code)
        for path, code in (("/sitemaps/pages.xml", 0), ("/sitemaps/list-{k}.xml", 0), ("/sitemaps/listings-{k}.txt", 0), ("/sitemaps/listings-3.xml", 1),
                           ("/sitemaps/listings-1-{k}.xml", 1)):
            with self.subTest(path):
                other = f'\n\n[[group]]\nname = "other"\nowner = "test"\non = false\nmethods = ["GET"]\npaths = ["{path}"]\nprobe = "{path.replace("{k}", "0")}"\n'
                self.assertEqual(self.tool("list", routes=part + other).returncode, code)

    def test_which_group_may_be_on(self):
        off = ROUTES.split("\n\n")[0].replace("on = true", "on = false")
        self.assertEqual(self.tool("may", "demo", routes=ROUTES.split("\n\n")[0]).returncode, 0)
        self.assertIn("demo has `on = false`", self.tool("may", "demo", routes=off).stderr)
        # The first drill of README.md.
        self.assertEqual(self.tool("may", "health").returncode, 0)


PARTS = 4


def tests_of(suite):
    return [t for x in suite for t in (tests_of(x) if isinstance(x, unittest.TestSuite) else [x])]


def run_part(part):
    """Every PARTS-th test. The parts run at once, so each has its own ports: run_all() moved them in this file's text."""
    mine = sorted(tests_of(unittest.defaultTestLoader.loadTestsFromModule(sys.modules["__main__"])), key=lambda t: t.id())[part::PARTS]
    result = unittest.TextTestRunner(durations=3).run(unittest.TestSuite(mine)) if sys.version_info >= (3, 12) else unittest.TextTestRunner().run(unittest.TestSuite(mine))
    print(f"part {part}: {result.testsRun} tests")
    return 0 if result.wasSuccessful() and result.testsRun == len(mine) else 1


def run_all():
    text = Path(__file__).read_text()
    ports = r"\b(4300[13]|4301[13]|48000|44321|48181|48443|48080)\b"
    start = "import sys; t = sys.stdin.read(); sys.argv = ['test_route.py', '--part', sys.argv[2]]; __file__ = %r; exec(compile(t, __file__, 'exec'))" % str(Path(__file__).resolve())
    running, failed, ran = [], 0, 0
    ends = time.monotonic() + 540   # before the 10 minutes of the CI job, so that a hang still shows what was said
    try:
        for part in range(PARTS):
            out = tempfile.TemporaryFile("w+")
            child = subprocess.Popen([sys.executable, "-B", "-c", start, "-", str(part)], stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT, text=True)
            running.append((child, out))
            child.stdin.write(re.sub(ports, lambda m: str(int(m[1]) + 100 * part), text))
            child.stdin.close()
        for child, _ in running:
            try:
                failed |= child.wait(max(1, ends - time.monotonic()))
            except subprocess.TimeoutExpired:
                failed = 1
    finally:
        for child, out in running:
            if child.poll() is None:
                print("a part did not end and is stopped")
                child.terminate()
                try:
                    child.wait(10)
                except subprocess.TimeoutExpired:
                    child.kill()
            out.seek(0)
            said = out.read()
            print(said, flush=True)
            ran += sum(int(n) for n in re.findall(r"(?m)^part \d: (\d+) tests$", said))
    every = len(tests_of(unittest.defaultTestLoader.loadTestsFromModule(sys.modules["__main__"])))
    print(f"{ran} of {every} tests ran, {'some FAILED' if failed or ran != every else 'all passed'}")
    return 1 if failed or ran != every else 0


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if sys.argv[1:2] == ["--part"]:
        sys.exit(run_part(int(sys.argv[2])))
    if len(sys.argv) == 1:
        sys.exit(run_all())
    unittest.main()   # one test by its name: test_route.py Route.test_…
