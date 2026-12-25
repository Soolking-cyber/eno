#!/usr/bin/env python3
"""eno-route.sh against a real nginx with this repo's eno.conf, in front of stub servers on ports 4xxxx.

  python3 -B infra/vn-node/rs/test_route.py      needs nginx and curl on the PATH; touches nothing outside a temporary folder
"""
import json
import os
import re
import shutil
import signal
import socket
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

ROUTES = """
[[group]]
name = "demo"
owner = "test"
on = false
methods = ["GET", "HEAD", "OPTIONS"]
paths = ["/api/demo", "/api/demo/{id}/x", "/.well-known/demo"]
probe = "/api/demo?probe=1"

[[group]]
name = "demo-write"
owner = "test"
on = false
methods = ["POST", "DELETE"]
paths = ["/api/demo", "/api/hang"]

[[group]]
name = "hang"
owner = "test"
on = false
methods = ["GET"]
paths = ["/api/hang"]
probe = "/api/hang?fine"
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
            allow = {"/api/demo": "GET,HEAD,POST,DELETE", "/api/demo/probe/x": "GET,HEAD", "/.well-known/demo": "GET,HEAD", "/api/hang": "GET,HEAD,POST,DELETE", "/api/old": "GET,HEAD"}.get(path)
            if os.path.exists(log + "." + name + ".read-only"): allow = "GET,HEAD"
            if os.path.exists(log + "." + name + ".no-x") and path.endswith("/x"): allow = None
            if headers.get("x-eno-edge") != "''' + SECRET + r'''" or not allow: self.wfile.write(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
            else: self.wfile.write(("HTTP/1.1 405 Method Not Allowed\r\nallow: %s\r\ncontent-length: 0\r\n\r\n" % allow).encode())
            return
        while path.endswith("?slow") and os.path.exists(log + ".hold"): time.sleep(0.02)
        api = path.startswith("/api")
        status = "200 OK"
        if headers.get("origin", "https://eno.vn") != "https://eno.vn" or (api and headers.get("x-eno-edge") != "''' + SECRET + r'''"): status = "403 Forbidden"
        elif path == "/api/hang" and name != "next": return
        elif os.path.exists(log + "." + name + ".404"): status = "404 Not Found"
        out = b"" if method == "HEAD" else name.encode()
        self.wfile.write(("HTTP/1.1 %s\r\nx-stub: %s\r\ncontent-type: text/html\r\ncontent-security-policy: %s\r\nset-cookie: a=1\r\nset-cookie: b=2\r\n"
            "x-nextjs-cache: HIT\r\ncache-control: public, max-age=5\r\ncontent-length: %d\r\nconnection: close\r\n\r\n" % (status, name, "x" * 20000, len(name))).encode() + out)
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
FLOCK = """#!/usr/bin/env perl
use Fcntl ':flock';
open(my $fd, '>&=', $ARGV[1]) or exit 1;
exit(flock($fd, LOCK_EX | LOCK_NB) ? 0 : 1);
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
        for name in ("bin", "rs", "snippets", "conf.d", "sites", "state", "logs", "tmp", "edge"):
            (cls.dir / name).mkdir()
        (cls.dir / "stub.py").write_text(STUB)
        cls.script("bin/curl", CURL.format(curl=shutil.which("curl"), dir=cls.dir))
        if not shutil.which("flock"):
            cls.script("bin/flock", FLOCK)
        for file in ("eno-route.sh", "eno-route-map.py", "edge-curl.sh", "eno-rs-map.off.conf"):
            (cls.dir / "rs" / file).write_text(moved((HERE / file).read_text()))
        (cls.dir / "cf-token").write_text("test-token\n")
        cls.write_nginx()
        for name, port in (("next", 43001), ("rust-a", 43003), ("rust-b", 43013), ("supabase", 48000)):
            cls.start(name, port)
        started = subprocess.run(cls.nginx(), capture_output=True, text=True)
        assert started.returncode == 0, started.stderr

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
        return [shutil.which("nginx"), "-p", str(cls.dir), "-c", str(cls.dir / "nginx.conf")]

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
        site = (NGINX_DIR / "eno.conf").read_text()
        cls.plain = local(site)
        # The two edits of README.md: the include as the last line of `location /`, in both servers that lead to Next.
        edited, count = re.subn(r"(?ms)(^  location / \{\n    proxy_pass http://127\.0\.0\.1:3001;.*?)(^  \}\n)", lambda m: m[1] + INCLUDE + m[2], site)
        assert count == 2, count
        cls.with_include = local(edited)
        (cls.dir / "sites/eno.conf").write_text(cls.with_include)
        (cls.dir / "conf.d/eno-header-buffers.conf").write_text((NGINX_DIR / "eno-header-buffers.conf").read_text())
        temp = "".join(f"  {k}_temp_path {cls.dir}/tmp/{k};\n" for k in ("client_body", "proxy", "fastcgi", "uwsgi", "scgi"))
        (cls.dir / "nginx.conf").write_text(
            f"pid {cls.dir}/nginx.pid;\nerror_log {cls.dir}/logs/error.log;\nworker_processes 2;\nevents {{}}\nhttp {{\n{temp}  access_log off;\n"
            f"  include {cls.dir}/conf.d/*.conf;\n  include {cls.dir}/sites/*.conf;\n}}\n")
        cls.map = cls.dir / "conf.d/eno-rs-map.conf"
        cls.off_map = (cls.dir / "rs/eno-rs-map.off.conf").read_text()
        cls.map.write_text(cls.off_map)

    @classmethod
    def start(cls, name, port):
        cls.stubs[name] = subprocess.Popen([sys.executable, str(cls.dir / "stub.py"), name, str(port), str(cls.log)])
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
        (self.dir / "state/state").write_text("active a x y\nprevious b x y\n")
        for extra in ("purges", "purge-fails", "conf.d/zz.conf", "requests.rust-a.404", "requests.rust-b.404", "requests.rust-a.read-only", "requests.rust-b.no-x",
                      "requests.hold", "state/edge-purge-owed", "state/nginx-workers-old", "edge/answer"):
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
        return subprocess.run(["bash", str(self.dir / "rs/eno-route.sh"), *args], capture_output=True, text=True, env={
            "PATH": path, "ENO_ROUTES": str(self.dir / "routes.toml"), "ENO_ROUTE_MAP": str(self.map), "ENO_RS_STATE_DIR": str(self.dir / "state"),
            "ENO_DEPLOY_LOCK": str(self.dir / "lock"), "ENO_ROUTE_THROUGH": f"http://127.0.0.1:{ENTRY}", "CF_TOKEN_FILE": str(self.dir / "cf-token"),
            "ENO_RS_ENV_FILE": str(self.dir / "eno-rs.env"), "ENO_ROUTE_NGINX": " ".join(self.nginx()), "ENO_ROUTE_PURGE_WAIT": "0",
            "ENO_ROUTE_NGINX_PID": str(self.dir / "nginx.pid"), **env})

    def switch(self, *args, code=0, **env):
        result = self.run_script(*args, **env)
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)
        self.assertNotIn(SECRET, result.stdout + result.stderr)
        return result.stdout + result.stderr

    def ask(self, method, path, host="eno.vn", body=None, **headers):
        """Status, headers in order, body. The path goes out as it is written."""
        c = HTTPConnection("127.0.0.1", ENTRY, timeout=60)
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

    def test_rust_down_a_read_goes_to_next_and_a_write_nowhere(self):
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
        try:
            self.log.write_text("")
            for method in ("GET", "HEAD"):
                self.assertEqual(self.ask(method, "/api/demo")[0], 200)
                self.assertEqual(self.who(method, "/api/demo"), "next")
            for method in ("POST", "DELETE"):
                self.assertEqual(self.ask(method, "/api/demo", body=b"x")[0], 502)
            self.assertEqual({r[1] for r in self.requests()}, {"GET", "HEAD"})
            # Back to Next while Rust is down, which is when it matters.
            self.switch("off", "demo-write")
            self.assertEqual(self.who("POST", "/api/demo"), "next")
        finally:
            self.start("rust-a", 43003)
        self.assertEqual(self.who("GET", "/api/demo"), "rust-a")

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
        self.assertRegex(self.switch("status"), r"demo +here on +routes.toml off")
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
        self.assertIn("cannot say how to prove it", self.switch("off", "demo"))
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
            self.assertIn("has NOT loaded it", self.switch("all-off", code=1))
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
        (self.dir / "requests.rust-a.404").touch()
        (self.dir / "requests.rust-a.read-only").unlink()
        self.assertIn("demo is not answered by slot a", self.switch("slot", "a", code=1))
        self.assertEqual(self.map.read_text(), good)
        self.settles("rust-b", "GET", "/api/demo")
        # The traffic has moved: the caller must not stop the slot because of the edge.
        (self.dir / "requests.rust-a.404").unlink()
        (self.dir / "purge-fails").touch()
        self.assertIn("eno-route.sh purge", self.switch("slot", "a", code=3))
        self.assertIn("port=43003", self.map.read_text())

    def test_on_uses_the_active_slot_and_needs_one(self):
        (self.dir / "state/state").write_text("active b x y\n")
        self.switch("on", "demo")
        self.assertEqual(self.who("GET", "/api/demo"), "rust-b")
        self.switch("all-off")
        (self.dir / "state/state").unlink()
        self.assertIn("no Rust release is active", self.switch("on", "demo", code=1))

    def test_one_change_at_a_time(self):
        script = f'exec 9>"{self.dir}/lock"; PATH="{self.dir}/bin:$PATH"; flock -n 9; "$@"; exit $?'   # the exit keeps this shell, the lock's holder, alive: a last command is exec'd in its place
        def held(*args, **env):
            route = {"ENO_ROUTE_MAP": str(self.map), "ENO_DEPLOY_LOCK": str(self.dir / "lock"), "ENO_RS_STATE_DIR": str(self.dir / "state"),
                     "ENO_ROUTES": str(self.dir / "routes.toml"), "ENO_ROUTE_NGINX": " ".join(self.nginx()), "ENO_ROUTE_NGINX_PID": str(self.dir / "nginx.pid"), "ENO_RS_ENV_FILE": str(self.dir / "eno-rs.env")}
            return subprocess.run(["bash", "-c", script, "x", "bash", str(self.dir / "rs/eno-route.sh"), *args], capture_output=True, text=True, env={**os.environ, **route, **env})
        refused = held("all-off")
        self.assertEqual(refused.returncode, 1)
        self.assertIn("is running", refused.stderr)
        inherited = held("slot", "b", ENO_ROUTE_LOCK_FD="9")
        self.assertEqual(inherited.returncode, 0, inherited.stderr)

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
            ('probe = "/api/demo?probe=1"', ""), ('probe = "/api/demo', 'probe = "/api/other'), ("on = false", 'on = "no"'), ('owner = "test"', ""),
            ('name = "demo"', 'name = "de,mo"'), ("on = false", "on = false\nofff = true"),
        ):
            with self.subTest(new):
                self.assertIn(old, good)
                result = self.tool("list", routes=good.replace(old, new))
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn("routes.toml: ", result.stderr)
        # Next's own routes beside a pattern.
        beside = good.replace('"/api/demo/{id}/x"', '"/api/geocode/{what}"')
        self.assertIn("/api/geocode/search", self.tool("list", routes=beside).stderr)
        self.assertEqual(self.tool("list", routes=beside.replace('"/api/geocode/{what}"', NEXT_GEOCODE)).returncode, 0)
        self.assertIn("no such group", self.tool("map", "--on", "nope").stderr)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    unittest.main()
