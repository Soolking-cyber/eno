"""
Runs the REAL eno-deploy.sh, eno-deploy-ci.py and eno-deploy-watch.py in a throwaway directory: their absolute paths are
rewritten into it, and docker, curl, systemctl, systemd-run, nginx and the rest are stubs on the PATH that log every call.
Nothing reaches the network, a container or a system file. `python3 -B test_deploy_gate.py [--compare <git ref>]`
"""
import fcntl
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
VN = HERE.parent
REPO = VN.parent.parent
BUILD = "BUILDNEW"

STUB = r'''#!/bin/bash
# One file, linked under every stubbed name.
name=${0##*/}
{ printf '%s' "$name"; printf ' %q' "$@"; echo; } >> "$SBX/calls"
has(){ case " $ARGS " in *"$1"*) return 0;; esac; return 1; }
ARGS="$*"
html(){ printf '<html lang="%s"> %s __next_f "%s","d",["listings","privacy"]' "$1" BUILDNEW "$2"; }
case "$name" in
  sleep|ss) exit 0 ;;
  flock) # the real thing on the caller's descriptor; -w waits 2 s here
    [ "$1" = -w ] && tries=20 || tries=1
    exec "$PY" -I -c 'import fcntl, sys, time
for i in range(int(sys.argv[1])):
    try: fcntl.flock(9, fcntl.LOCK_EX | fcntl.LOCK_NB); sys.exit(0)
    except BlockingIOError: time.sleep(0.1)
sys.exit(1)' "$tries" ;;
  nginx) echo "server {}" ;;
  timeout) while case "$1" in --*) true;; [0-9]*) true;; *) false;; esac; do shift; done; "$@" ;;
  mktemp) n="$SBX/tmp/m.$$.$RANDOM$RANDOM"; : > "$n"; echo "$n" ;;
  date) if [ "$ARGS" = "-u +%H%M" ]; then cat "$SBX/clock"; else exec /bin/date "$@"; fi ;;
  install) # the last word is a directory or a file
    a=(); while [ $# -gt 0 ]; do case "$1" in -m) shift;; *) a+=("$1");; esac; shift; done
    n=${#a[@]}; dst=${a[$((n-1))]}
    case "$dst" in */bin/eno-build.sh|*/bin/eno-static-sync.sh) exit 0;; esac
    i=0; while [ $i -lt $((n-1)) ]; do cp "${a[$i]}" "$dst" || exit 1; i=$((i+1)); done ;;
  systemctl) case "$ARGS" in *Result*) echo success;; *ExecMainExit*) echo 1000000;; esac; exit 0 ;;
  systemd-run) # like systemd: nothing of the caller's environment, and it does not wait
    while [ "${1#--}" != "$1" ]; do shift; done
    printf '%q ' "$@" > "$SBX/watch-command" ;;
  docker)
    case "$ARGS" in
      *RestartCount*) cat "$SBX/container" ;;
      logs*) cat "$SBX/app-log" >&2 ;;
      "inspect -f {{.Id}} eno-vn-app") cat "$SBX/container-id" 2>/dev/null || echo c1 ;;
      *"{{.Image}}"*) echo sha256:0123456789abcdef ;;
      "image inspect -f"*) cat "$SBX/prev-image" 2>/dev/null || exit "$(cat "$SBX/prev-code")" ;;
      *"{{.Name}}"*) echo /eno-vn-app ;;
      *project*) echo app ;;
      *StartedAt*) echo 2026-12-01T00:00:00Z ;;
      "inspect eno-vn-bridge") [ -f "$SBX/bridge" ]; exit ;;
      *"up -d"*eno-vn-bridge*) touch "$SBX/bridge" ;;
      *"rm -sf"*) rm -f "$SBX/bridge" ;;
      *BUILD_ID*) echo BUILDNEW ;;
      *psql*) echo 0 ;;
      *app-paths-manifest*) i=0; while [ $i -lt 60 ]; do echo "\"/[lang]/p$i/page\" \"app/[lang]/p$i/page.js\""; i=$((i+1)); done; echo __MANIFEST_END__ ;;
      *__SIBLINGS_END__*) echo "files=9 lists=2 leaks="; echo __SIBLINGS_END__ ;;
      *printenv*) exit 1 ;;
    esac ;;
  curl)
    url=; for a in "$@"; do case "$a" in http*) url=$a;; esac; done
    path=${url#*://}; path=/${path#*/}; clean=${path%%\?*}; code=200; lang="en"
    has "Accept-Language: vi" && lang="vi"; has "lang=vi" && lang="vi"
    case "$clean" in /vi|/vi/*) lang="vi";; /|/c/furniture-appliances) lang="en";; esac
    case "$clean" in /visa|/itinerary|/vi/dashboard|/eno-route-probe-*) code=404;; esac
    [ "$clean" = / ] && [ -f "$SBX/probe-fails" ] && code=500
    case "$url" in
      *api.github.com*/rust.yml/*) cat "$SBX/rust-runs" ;;
      *api.github.com*) n=$(($(cat "$SBX/ci-n" 2>/dev/null || echo 0)+1)); echo $n > "$SBX/ci-n"
        [ -f "$SBX/ci-hold" ] && { cat "$SBX/ci-hold"; exit 0; }
        [ -f "$SBX/during.$n" ] && bash "$SBX/during.$n" >> "$SBX/during.out" 2>&1
        [ -f "$SBX/ci.$n" ] || { while [ ! -f "$SBX/ci.$n" ]; do n=$((n-1)); [ $n -gt 0 ] || exit 7; done; }; cat "$SBX/ci.$n" ;;
      *api.cloudflare.com*) echo '{"success": true}' ;;
      *:3001/api/v1/status) cat "$SBX/health" ;;
      *_buildManifest.js) printf 'HTTP/1.1 200 OK\r\nETag: "abc"\r\n' ;;
      https://www.eno.forum/*) printf '301 https://eno.forum/privacy' ;;
      https://eno.forum/*) printf '200 ' ;;
      *) if has "-o /dev/null"; then
           if has redirect_url; then printf '%s ' $code; elif has time_total; then printf '%s 0.1' $code; else printf '%s' $code; fi
         else html $lang "${clean#/}"; has __HTTP_CODE__ && printf '\n__HTTP_CODE__%s' $code; fi ;;
    esac; exit 0 ;;
esac
exit 0
'''
STUBBED = "flock sleep ss nginx timeout mktemp date install systemctl systemd-run docker curl".split()
STATIC_SYNC = '#!/bin/bash\necho "static-sync $*" >> "$SBX/calls"\ncase "$1 $3" in "ingest eno-vn:prev") echo BUILDOLD;; ingest*) echo BUILDNEW;; esac\n'
LOGGED = '#!/bin/bash\necho "%s $*" >> "$SBX/calls"\n'
JOB_WATCH = '''import json, os
def redact(s): return "REDACTED " + s[:40]
def send(subject, text):
    with open(os.environ["SBX"] + "/mail", "a") as f: f.write(json.dumps([subject, text]) + "\\n")
    return "test mail"
'''


def run_of(sha, status="completed", conclusion="success", number=5, **more):
    return {"head_sha": sha, "head_branch": "main", "event": "push", "path": ".github/workflows/ci.yml", "run_number": number,
            "status": status, "conclusion": conclusion, "html_url": "https://github.com/x/actions/runs/1", **more}


ROUTES = "".join(f'[[group]]\nname = "{name}"\non = {on}\npaths = ["{path}"]\n' for name, on, path in (
    ("health", "false", "/api/rs/healthz"), ("geo", "true", "/api/geo"), ("fx", "true", "/api/fx")))


class Box:
    """A box in a directory: a checkout with an origin, the state files, the stubs."""

    def __init__(self, script=None, change="src/a.ts", routes=None):
        self.dir = Path(tempfile.mkdtemp(prefix="eno-gate-")).resolve()
        d = self.dir
        for sub in ("bin", "tmp", "opt/eno/bin", "opt/eno/secrets", "run", "log", "units", "origin"):
            (d / sub).mkdir(parents=True)
        for n in STUBBED:
            (d / "bin" / n).write_text(STUB)
            (d / "bin" / n).chmod(0o755)
        (d / "calls").touch()
        self.put("clock", "0300")
        self.put("health", "200")
        self.put("container", "c1 running 0 2026-12-01T00:00:00.123456789Z\n")
        self.put("app-log", "")
        self.put("prev-image", "sha256:older\n")
        (d / "opt/eno/secrets/cf-token").write_text("t")
        for name, text in (("eno-build.sh", LOGGED % "eno-build" + '[ ! -f "$SBX/clock-after-build" ] || cat "$SBX/clock-after-build" > "$SBX/clock"\n'), ("eno-static-sync.sh", STATIC_SYNC), ("eno-cron.sh", LOGGED % "eno-cron")):
            (d / "opt/eno/bin" / name).write_text(text)
            (d / "opt/eno/bin" / name).chmod(0o755)
        (d / "opt/eno/bin/eno-job-watch.py").write_text(JOB_WATCH)
        # The checkout
        o = d / "origin"
        shutil.copytree(VN, o / "infra/vn-node", ignore=shutil.ignore_patterns("__pycache__"))
        for f in ("legal-amendment-gate.sh", "eno-warmup.sh", "eno-docker-prune.sh"):
            (o / "infra/vn-node" / f).write_text(LOGGED % f)
        if script is not None:
            (o / "infra/vn-node/eno-deploy.sh").write_text(script)
        for f in ["infra/vn-node/eno-deploy.sh", *(f"infra/vn-node/deploy-gate/{n}" for n in ("eno-deploy-ci.py", "eno-deploy-watch.py"))]:
            (o / f).write_text(self.inside((o / f).read_text()))
        self.git(o, "init", "-q")
        self.git(o, "checkout", "-q", "-b", "main")
        (o / "rust").mkdir()
        (o / "rust/routes.toml").write_text(routes or ROUTES)
        self.commit("one", "src/first.ts")
        (d / "opt/eno").mkdir(exist_ok=True)
        self.git(d, "clone", "-q", str(o), str(d / "opt/eno/app"))
        self.old = self.git(o, "rev-parse", "HEAD")
        (d / "opt/eno/last-deployed-sha").write_text(self.old + "\n")
        self.commit("two", change)
        self.sha = self.git(o, "rev-parse", "HEAD")
        self.ci(200, [run_of(self.sha)])
        self.traffic(300, 0)

    def inside(self, text):
        d = str(self.dir)
        to = {"/opt/eno": d + "/opt/eno", "/var/lock": d + "/run", "/var/log/nginx": d + "/log", "/etc/systemd/system": d + "/units",
              "/run/eno-": d + "/run/eno-", "/tmp/": d + "/tmp/", "/usr/bin/python3": sys.executable, "/etc/nginx/conf.d": d + "/conf.d", "/proc/uptime": d + "/uptime"}
        return re.sub("|".join(map(re.escape, to)), lambda m: to[m.group()], text)

    def git(self, cwd, *a):
        env = {"PATH": os.environ["PATH"], "HOME": str(self.dir), "GIT_CONFIG_NOSYSTEM": "1", "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@t",
               "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@t"}
        return subprocess.run(["git", *a], cwd=cwd, env=env, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, message, path):
        f = self.dir / "origin" / path
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(message)
        self.git(self.dir / "origin", "add", "-A")
        self.git(self.dir / "origin", "commit", "-qm", message)

    def put(self, name, text):
        (self.dir / name).write_text(text)

    def ci(self, code, runs, look=1):
        body = json.dumps({"workflow_runs": runs}) if isinstance(runs, list) else runs
        self.put(f"ci.{look}", f"{body}\n{code}")

    def traffic(self, good, bad, minutes=10, at=None):
        """Answers spread over the last `minutes`; with `at`, all in that second."""
        now, lines = time.time(), []
        for i in range(good + bad):
            t = at or now - minutes * 60 * (1 - (i + 1) / (good + bad)) - 1
            lines.append((t, 200 if i % (good + bad) >= bad else 502))
        if bad and at is None:   # the bad ones spread as well
            step = max(1, (good + bad) // bad)
            lines = [(t, 502 if i % step == 0 and i // step < bad else 200) for i, (t, _) in enumerate(lines)]
        text = "".join(f'1.2.3.4 - - [{time.strftime("%d/%b/%Y:%H:%M:%S +0000", time.gmtime(t))}] "GET /api/listings/x?q=private HTTP/1.1" {c} 5 "-" "ua"\n' for t, c in lines)
        self.put("log/eno-vn.access.log", text)

    def env(self, **more):
        return {"PATH": f"{self.dir}/bin:{os.environ['PATH']}", "HOME": str(self.dir), "SBX": str(self.dir), "PY": sys.executable, "ENO_CI_POLL_S": "0", "GIT_CONFIG_NOSYSTEM": "1", **more}

    def deploy(self, *args, **env):
        self.put("uptime", "2000.0 1.0\n")
        r = subprocess.run(["bash", str(self.dir / "opt/eno/app/infra/vn-node/eno-deploy.sh"), *args], cwd=self.dir, env=self.env(**env),
                           stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=120)
        self.out = r.stdout + r.stderr
        return r.returncode

    def after_deploy(self):
        """What a finished deploy leaves behind, without running one (the Gate tests do that)."""
        app = self.dir / "opt/eno/app"
        subprocess.run([sys.executable, app / "infra/vn-node/deploy-gate/eno-deploy-watch.py", "baseline"], env=self.env(), check=True, capture_output=True)
        self.git(app, "pull", "-q", "--ff-only")
        (self.dir / "opt/eno/last-deployed-sha").write_text(self.sha + "\n")
        (self.dir / "opt/eno/last-deployed-sha.prev").write_text(self.old + "\n")
        self.put("watch-command", f"{sys.executable} -I -B {app}/infra/vn-node/deploy-gate/eno-deploy-watch.py watch --sha={self.sha} --keep= ")

    def watch(self, ago=0):
        """The command given to systemd-run, shortened to 2 s; `ago` = as if the deploy was that many seconds back."""
        w = self.dir / "opt/eno/app/infra/vn-node/deploy-gate/eno-deploy-watch.py"
        w.write_text(w.read_text().replace("    start = time.time()\n", f"    start = time.time() - {ago}\n"))
        cmd = (self.dir / "watch-command").read_text() + f"--seconds={ago + 2} --every=0.3"
        r = subprocess.run(["bash", "-c", cmd], env=self.env(), stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=120)
        self.out = r.stdout + r.stderr
        return r.returncode

    def calls(self):
        return (self.dir / "calls").read_text().splitlines()

    def mail(self):
        f = self.dir / "mail"
        return [json.loads(l) for l in f.read_text().splitlines()] if f.exists() else []

    def state(self, name):
        f = self.dir / "opt/eno" / name
        return f.read_text().strip() if f.exists() else None

    def built(self):
        return any(c.startswith("eno-build ") for c in self.calls())

    def rolled_back(self):
        return "rolling back to the previously-serving images" in self.out

    def close(self):
        shutil.rmtree(self.dir, ignore_errors=True)


class Case(unittest.TestCase):
    def box(self, **k):
        b = Box(**k)
        self.addCleanup(b.close)
        return b


class Gate(Case):
    def refused(self, b, *say, args=()):
        self.assertEqual(b.deploy(*args), 1, b.out)
        self.assertFalse(b.built(), b.out)
        self.assertFalse(any(re.match(r"docker (tag|compose)", c) for c in b.calls()), b.calls())
        self.assertEqual(b.state("last-deployed-sha"), b.old)
        for s in say:
            self.assertIn(s, b.out)

    def test_green_deploys_and_starts_the_watch(self):
        b = self.box()
        self.assertEqual(b.deploy(f"--expect={b.sha}"), 0, b.out)
        self.assertTrue(b.built())
        self.assertEqual(b.state("last-deployed-sha"), b.sha)
        self.assertIsNone(b.state("deploy-incomplete"))
        self.assertIsNone(b.state("deploy-overrides.log"))
        self.assertIn(f"--sha={b.sha} --keep=", (b.dir / "watch-command").read_text())

    def test_red(self):
        b = self.box()
        b.ci(200, [run_of(b.sha, conclusion="failure")])
        self.refused(b, "red (failure", "Fix it and push")

    def test_other_endings_are_not_green(self):
        for c in ("cancelled", "timed_out", "skipped", "neutral", "action_required", None):
            m = load("eno-deploy-ci.py")
            self.assertEqual(m.judge(200, json.dumps({"workflow_runs": [run_of("a", conclusion=c)]}), "a")[0], "red", c)

    def test_the_newest_run_decides_and_foreign_runs_do_not_count(self):
        m = load("eno-deploy-ci.py")
        say = lambda *runs: m.judge(200, json.dumps({"workflow_runs": list(runs)}), "a")[0]
        self.assertEqual(say(run_of("a", number=1), run_of("a", number=2, conclusion="failure")), "red")
        for foreign in ({"head_branch": "x"}, {"event": "pull_request"}, {"path": ".github/workflows/other.yml"}, {"head_sha": "b"}):
            self.assertEqual(say(run_of("a", **foreign) if "head_sha" not in foreign else run_of("b")), "missing", foreign)

    def test_another_script_may_name_the_workflow(self):
        """rs/eno-rs-image.py sets WORKFLOW and then asks for one commit."""
        m = load("eno-deploy-ci.py")
        asked = []
        m.subprocess = type("S", (), {"run": lambda argv, **_: asked.append(argv[-1]) or subprocess.CompletedProcess(argv, 0, "{}\n200", ""), "TimeoutExpired": TimeoutError})
        for name, other in (("rust.yml", "ci.yml"), ("ci.yml", "rust.yml")):
            m.WORKFLOW = name
            self.assertEqual(m.fetch("a"), (200, "{}"))
            self.assertIn(f"/workflows/{name}/runs?head_sha=a&", asked[-1])
            runs = [run_of("a", path=f".github/workflows/{name}", conclusion="failure"), run_of("a", path=f".github/workflows/{other}", number=9)]
            self.assertEqual(m.judge(200, json.dumps({"workflow_runs": runs}), "a")[0], "red")
            self.assertEqual(m.judge(200, json.dumps({"workflow_runs": runs[1:]}), "a")[0], "missing")

    def test_pending_then_green(self):
        b = self.box()
        b.ci(200, [run_of(b.sha, status="in_progress", conclusion=None)])
        b.ci(200, [run_of(b.sha)], look=4)
        self.assertEqual(b.deploy(), 0, b.out)
        self.assertEqual(sum("api.github.com" in c for c in b.calls()), 5)   # the last one with the lock back

    def test_pending_for_ever(self):
        b = self.box()
        b.ci(200, [run_of(b.sha, status="queued", conclusion=None)])
        self.refused(b, "still running")
        self.assertEqual(sum("api.github.com" in c for c in b.calls()), 17)

    def waiting(self, during):
        """CI is running at the first look; `during` happens at the second, inside the wait; CI is green from then on."""
        b = self.box()
        b.ci(200, [run_of(b.sha, status="in_progress", conclusion=None)])
        b.ci(200, [run_of(b.sha)], look=2)
        script = b.dir / "opt/eno/app/infra/vn-node/eno-deploy.sh"
        env = " ".join(f"{k}='{v}'" for k, v in b.env().items())
        b.put("during.2", during.format(app=b.dir / "opt/eno/app", origin=b.dir / "origin", again=f"env -i {env} bash {script}", sbx=b.dir, state=b.dir / "opt/eno"))
        return b

    def test_rollback_during_the_wait(self):
        b = self.waiting("{again} --rollback; echo rollback-exit=$?")
        self.assertEqual(b.deploy(), 1, b.out)
        during = (b.dir / "during.out").read_text()
        self.assertIn("rollback-exit=0", during)
        self.assertIn("rolled back and serving", during)
        self.assertIn("a rollback was run during the wait", b.out)
        self.assertFalse(b.built())
        self.assertEqual(sum("up -d --force-recreate eno-vn" in c for c in b.calls()), 1, "the rollback's own swap only")

    def test_rollback_still_running_when_ci_turns_green(self):
        # Holds the lock past the wait for it, as a rollback in its probe does.
        b = self.waiting("\"$PY\" -c 'import fcntl,sys,time; f=open(sys.argv[1],\"w\"); fcntl.flock(f,2); open(sys.argv[2],\"w\"); time.sleep(20)' "
                         "{sbx}/run/eno-deploy.lock {sbx}/held > /dev/null 2>&1 &\nwhile [ ! -f {sbx}/held ]; do /bin/sleep 0.1; done")
        self.assertEqual(b.deploy(), 1, b.out)
        self.assertIn("holds the deploy lock", b.out)
        self.assertFalse(b.built())

    def test_the_checkout_moves_during_the_wait(self):
        b = self.waiting("cd {origin} && echo x > src/new.ts && git add -A && git -c user.name=t -c user.email=t@t commit -qm three && git -C {app} pull -q --ff-only")
        self.assertEqual(b.deploy(), 1, b.out)
        self.assertIn("the checkout moved or was edited during the wait", b.out)
        self.assertFalse(b.built())

    def test_other_changes_during_the_wait(self):
        for during, say in (("echo {{}} > /dev/null; echo ffff > {state}/last-deployed-sha", "another version went live"),
                            ("echo 'c2 running 0 x' > {sbx}/container-id", "another version went live"), ("touch {state}/deploy-incomplete", "another version went live"),
                            ("cp {sbx}/ci.1 {sbx}/ci.3", "did not confirm that CI is green")):
            with self.subTest(during=during):
                b = self.waiting(during)
                self.assertEqual(b.deploy(), 1, b.out)
                self.assertIn(say, b.out)
                self.assertFalse(b.built())

    def test_two_deploys_waiting_at_once(self):
        b = self.box()
        b.ci(200, [run_of(b.sha)])
        b.put("ci-hold", json.dumps({"workflow_runs": [run_of(b.sha, status="in_progress", conclusion=None)]}) + "\n200")
        b.put("uptime", "2000.0 1.0\n")
        runs = []
        for name in ("a", "b"):
            out = open(b.dir / f"out.{name}", "w")
            self.addCleanup(out.close)
            runs.append(subprocess.Popen(["bash", str(b.dir / "opt/eno/app/infra/vn-node/eno-deploy.sh")], cwd=b.dir, env=b.env(ENO_CI_POLL_S="3"),
                                         stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT))
            until = time.time() + 40
            while "WITHOUT the deploy lock" not in (b.dir / f"out.{name}").read_text() and time.time() < until:
                time.sleep(0.1)
        (b.dir / "ci-hold").unlink()
        codes = sorted(r.wait(120) for r in runs)
        said = "".join((b.dir / f"out.{n}").read_text() for n in "ab")
        self.assertEqual(said.count("WITHOUT the deploy lock"), 2, said)
        self.assertEqual(codes, [0, 1], said)
        self.assertEqual(sum(c.startswith("eno-build ") for c in b.calls()), 1)
        self.assertRegex(said, "started during the wait|went live during the wait|holds the deploy lock")

    def test_missing(self):
        b = self.box()
        b.ci(200, [])
        self.refused(b, "no CI run")

    def test_unreadable(self):
        for code, body in ((200, "<html>"), (200, "{}"), (200, '{"workflow_runs":[{"id":1}]}'), (500, "x"), (301, "")):
            with self.subTest(code=code, body=body):
                b = self.box()
                b.ci(code, body)
                self.refused(b, "could not be read, so CI is not known to be green")
        b = self.box()
        (b.dir / "ci.1").unlink()   # curl itself fails
        self.refused(b, "no answer")

    def test_rate_limit(self):
        b = self.box()
        b.ci(403, '{"message":"API rate limit exceeded"}')
        self.refused(b, "hourly limit")
        self.assertEqual(sum("api.github.com" in c for c in b.calls()), 1)

    def test_one_lost_answer_is_not_a_verdict(self):
        b = self.box()
        b.ci(502, "bad gateway")
        b.ci(200, [run_of(b.sha)], look=2)
        self.assertEqual(b.deploy(), 0, b.out)

    def test_window(self):
        for clock, open_ in (("2114", True), ("2115", False), ("2131", False), ("2159", False), ("2200", True), ("0905", True), ("", False)):
            with self.subTest(clock=clock):
                b = self.box()
                b.put("clock", clock)
                if open_:
                    self.assertEqual(b.deploy(), 0, b.out)
                else:
                    self.refused(b, "nightly crawl")

    def test_window_after_a_slow_build(self):
        for clock, code in (("2124", 0), ("2125", 1)):
            with self.subTest(clock=clock):
                b = self.box()
                b.put("clock", "2114")
                b.put("clock-after-build", clock)
                self.assertEqual(b.deploy(), code, b.out)
                self.assertEqual(any("--force-recreate" in c for c in b.calls()), code == 0)

    # ── The Rust service beside the site ──

    def rust(self, on="geo,fx", contract=True, running="old", runs=None, routes=None):
        """A box where these groups are on. The commit to deploy changes rust/contract, or a plain file."""
        b = self.box(change="rust/contract/geo-cases.json" if contract else "src/a.ts", routes=routes)
        (b.dir / "conf.d").mkdir()
        (b.dir / "conf.d/eno-rs-map.conf").write_text(f"# GENERATED\n# eno-route port=3003 on={on}\n")
        (b.dir / "opt/eno/rs").mkdir()
        (b.dir / "opt/eno/rs/state").write_text(f"active a {b.sha if running == 'new' else b.old} sha256:x\nprevious b {'f' * 40} sha256:y\n")
        self.rust_runs(b, *(runs or [("new", "completed", "success")]))
        return b

    def rust_runs(self, b, *runs):
        b.put("rust-runs", json.dumps({"workflow_runs": [run_of({"new": b.sha, "old": b.old}.get(which, which), status, conclusion, number=n, path=".github/workflows/rust.yml")
                                                         for n, (which, status, conclusion) in enumerate(runs)]}) + "\n200")

    def test_an_older_rust_release_than_the_contract_is_refused(self):
        b = self.rust()
        self.refused(b, f"runs {b.old[:9]}, which lacks {b.sha[:9]}", f"eno-rs-deploy.sh --expect={b.sha}", "eno-route.sh off geo and ", "eno-route.sh off fx")
        # What the message says to do, either way.
        b = self.rust(running="new")
        self.assertEqual(b.deploy(), 0, b.out)
        self.assertIn("Rust for", b.out)
        b = self.rust(on="")
        self.assertEqual(b.deploy(), 0, b.out)

    def test_a_deploy_without_a_change_of_the_contract_keeps_the_older_rust_release(self):
        b = self.rust(contract=False)
        b.git(b.dir / "origin", "checkout", "-q", "main")
        b.commit("contract", "rust/contract/x.json")
        contract = b.git(b.dir / "origin", "rev-parse", "HEAD")
        b.commit("three", "src/b.ts")
        b.sha = b.git(b.dir / "origin", "rev-parse", "HEAD")
        b.ci(200, [run_of(b.sha)])
        self.rust_runs(b, (contract, "completed", "success"))
        (b.dir / "opt/eno/rs/state").write_text(f"active b {contract} sha256:x\n")
        self.assertEqual(b.deploy(), 0, b.out)

    def test_a_red_rust_workflow_is_refused(self):
        b = self.rust(running="new", runs=[("old", "completed", "success"), ("new", "completed", "failure")])
        self.refused(b, "rust.yml: failure", "Mend rust.yml", "eno-route.sh off geo")
        # The newest commit that ran it decides, and not a run of something this deploy does not hold.
        b = self.rust(contract=False, runs=[("old", "completed", "failure"), ("d" * 40, "completed", "success")])
        self.refused(b, "rust.yml: failure")
        for runs, say in ([("d" * 40, "completed", "success")], "no run of rust.yml"), ([("new", "in_progress", None)], "rust.yml is still running"):
            self.refused(self.rust(running="new", runs=runs), say)

    def test_what_cannot_be_read_about_rust_refuses(self):
        b = self.rust(running="new")
        b.put("rust-runs", "<html>\n200")
        self.refused(b, "could not be read")
        b = self.rust(running="new")
        (b.dir / "opt/eno/rs/state").unlink()
        self.refused(b, "the Rust service runs None")
        b = self.rust(running="new")
        (b.dir / "conf.d/eno-rs-map.conf").write_text("map {}\n")
        self.refused(b, "does not say what Rust answers", "eno-route.sh all-off")

    def test_a_group_that_is_on_without_the_flag_is_refused(self):
        for routes, says in ((ROUTES.replace("on = true", "on = false"), "Rust answers geo, fx here, but"), (ROUTES.partition('[[group]]\nname = "fx"')[0], "Rust answers fx here, but"),
                             ("[[group", "routes.toml of this commit cannot be read"), ("[[group]]\n", "routes.toml of this commit cannot be read")):
            with self.subTest(says):
                b = self.rust(running="new", routes=routes)
                self.refused(b, says, "eno-route.sh off")
        b = self.rust(on="health", running="new", routes=ROUTES.replace("on = true", "on = false"))
        self.assertEqual(b.deploy(), 0, b.out)

    def test_an_off_that_nginx_has_not_loaded_counts_as_on(self):
        b = self.rust(on="", runs=[("new", "completed", "failure")])
        (b.dir / "run/eno-route").mkdir(parents=True)
        (b.dir / "run/eno-route/map-still-loaded").write_text("# GENERATED\n# eno-route port=3003 on=geo\n")
        self.refused(b, "Rust answers geo here")

    def test_switched_off_during_the_wait(self):
        b = self.rust(running="new", runs=[("new", "in_progress", None)])
        b.ci(200, [run_of(b.sha, status="in_progress", conclusion=None)])
        b.ci(200, [run_of(b.sha)], look=2)
        b.put("during.2", f"sed -i.old 's/ on=.*/ on=/' {b.dir}/conf.d/eno-rs-map.conf")
        self.assertEqual(b.deploy(), 0, b.out)

    def test_a_certain_no_does_not_wait_for_ci(self):
        b = self.rust()
        b.ci(200, [run_of(b.sha, status="in_progress", conclusion=None)])
        self.refused(b, "which lacks")
        self.assertNotIn("WITHOUT the deploy lock", b.out)

    def test_ci_and_rust_share_one_wait(self):
        b = self.rust(running="new", runs=[("new", "queued", None)])
        b.ci(200, [run_of(b.sha, status="in_progress", conclusion=None)])
        b.ci(200, [run_of(b.sha)], look=10)
        self.refused(b, "rust.yml is still running")
        self.assertEqual(sum("api.github.com" in c for c in b.calls()), 1 + 1 + 16 + 1)

    def test_a_ci_that_says_no_does_not_hide_rust(self):
        b = self.rust()
        b.ci(200, [run_of(b.sha, conclusion="failure")])
        self.assertEqual(b.deploy("--override-gates=x"), 0, b.out)
        self.assertIn("which lacks", b.out)
        self.assertIn("eno-route.sh off geo", b.out)

    def test_override_covers_rust(self):
        b = self.rust()
        self.assertEqual(b.deploy("--override-gates=Rust goes next"), 0, b.out)
        self.assertRegex(b.state("deploy-overrides.log"), r"gate=ci reason=Rust goes next$")

    def test_no_group_on_asks_nothing_new(self):
        """The commands of a deploy with a map that has nothing on, and with a red rust.yml beside it, are those of a server without Rust."""
        seen = []
        for with_rust in (False, True):
            b = self.rust(on="", runs=[("new", "completed", "failure")]) if with_rust else self.box(change="rust/contract/geo-cases.json")
            self.assertEqual(b.deploy(), 0, b.out)
            seen.append(commands(b, 0))
        self.assertEqual(seen[0], seen[1])
        self.assertGreater(len(seen[0]), 80)

    def test_override(self):
        b = self.box()
        b.ci(200, [run_of(b.sha, status="in_progress", conclusion=None)])
        b.put("clock", "2140")
        self.assertEqual(b.deploy("--override-gates=site is down,\nfix"), 0, b.out)
        log = b.state("deploy-overrides.log").splitlines()
        self.assertEqual(len(log), 3, log)
        for line, gate in zip(log, ("ci", "crawl-window", "crawl-window")):
            self.assertRegex(line, rf"^\S+Z {b.sha} gate={gate} reason=site is down, fix$")
        self.assertEqual(sum("api.github.com" in c for c in b.calls()), 1)

    def test_override_needs_a_reason_and_a_record(self):
        for arg in ("--override-gates", "--override-gates=", "--override-gates=  "):
            b = self.box()
            b.ci(200, [run_of(b.sha, conclusion="failure")])
            self.refused(b, "--override-gates=", args=(arg,))
        b = self.box()
        b.ci(200, [run_of(b.sha, conclusion="failure")])
        (b.dir / "opt/eno/deploy-overrides.log").mkdir()
        self.refused(b, "not on record", args=("--override-gates=x",))

    def test_rollback_by_hand_meets_no_gate(self):
        b = self.box()
        b.ci(200, [run_of(b.sha, conclusion="failure")])
        b.put("clock", "2140")
        self.assertEqual(b.deploy("--rollback"), 0, b.out)
        self.assertFalse(any("api.github.com" in c for c in b.calls()))


class Watch(Case):
    def deployed(self, setting="on", **k):
        b = self.box(**k)
        b.after_deploy()
        if setting is not None:
            (b.dir / "opt/eno/deploy-auto-rollback").write_text(setting + "\n")
        return b

    def spike(self, b):
        b.traffic(300, 60, minutes=9)
        return b.watch(ago=600)

    def test_healthy(self):
        b = self.deployed()
        self.assertEqual(b.watch(), 0, b.out)
        self.assertIn("healthy after", b.out)
        self.assertEqual(b.mail(), [])
        self.assertFalse(b.rolled_back())

    def test_spike_alert_only_by_default(self):
        for setting in (None, "off", "", "ON please"):
            with self.subTest(setting=setting):
                b = self.deployed(setting=setting)
                self.assertEqual(self.spike(b), 1, b.out)
                (subject, text), = b.mail()
                self.assertIn("NOT rolled back", subject)
                self.assertIn("automatic rollback is switched off", text)
                self.assertIn("(eno-deploy.sh --rollback)", text)
                self.assertIn("/api/listings (60)", text)
                self.assertNotIn("private", text)
                self.assertFalse(b.rolled_back())
                self.assertEqual(b.state("last-deployed-sha"), b.sha)

    def test_spike_rolls_back_when_on(self):
        b = self.deployed()
        self.assertEqual(self.spike(b), 1, b.out)
        self.assertTrue(b.rolled_back(), b.out)
        (subject, _), = b.mail()
        self.assertTrue(subject.endswith("problem, rolled back"), subject)
        self.assertEqual(b.state("last-deployed-sha"), b.old)

    def test_database_or_legal_change_is_never_rolled_back(self):
        for path in ("prisma/schema.prisma", "supabase/migrations/1.sql", "scripts/x-ddl.mjs", "scripts/sql/y.sql", "src/lib/compliance/legal-amendment.ts",
                     "src/app/api/cron/licence-holds/route.ts", "src/app/[lang]/terms/page.tsx", "src/components/PayPalButton.tsx", "src/app/api/payments/route.ts", "src/lib/checkout-x.ts"):
            with self.subTest(path=path):
                b = self.box(change=path)
                self.assertEqual(b.deploy(SCHEMA_OK=b.sha), 0, b.out)   # the real one: it decides what a database change is
                (b.dir / "opt/eno/deploy-auto-rollback").write_text("on")
                self.assertEqual(self.spike(b), 1, b.out)
                self.assertFalse(b.rolled_back())
                self.assertIn("legal or payment" if path.startswith("src/") else "database change", b.mail()[0][1])

    def rust_log(self, b, good, bad, status=502, by="rust"):
        """Next's healthy traffic, and requests that were sent to Rust, as eno-rs-location.conf logs them."""
        now, lines = time.time(), []
        for i in range(good + bad):
            t = now - 540 * (1 - (i + 1) / (good + bad)) - 1
            code, who = (status, by) if i % ((good + bad) // max(bad, 1)) == 0 and bad else (200, "rust")
            lines.append(f'1.2.3.4 - - [{time.strftime("%d/%b/%Y:%H:%M:%S +0000", time.gmtime(t))}] "GET /api/geo?q=private HTTP/1.1" {code} 5 "-" "ua" eno-rs={who}\n')
        with open(b.dir / "log/eno-vn.access.log", "a") as f:
            f.write("".join(lines))

    def test_a_fault_of_rust_is_told_and_never_rolls_next_back(self):
        # It answers 5xx itself (or nginx for it); or it hangs, and visitors get Next's 200.
        for status, by in ((502, "rust"), (200, "stand-in")):
            with self.subTest(by=by):
                b = self.deployed()
                b.traffic(300, 0)
                self.rust_log(b, 60, 60, status, by)
                self.assertEqual(b.watch(ago=600), 0, b.out)
                (subject, text), = b.mail()
                self.assertIn("the Rust service has a problem", subject)
                self.assertIn("60 of 120 requests to the Rust service failed", text)
                self.assertIn("/api/geo (60)", text)
                self.assertNotIn("private", text)
                self.assertIn("eno-route.sh all-off", text)
                self.assertFalse(b.rolled_back(), b.out)
                self.assertIn("healthy after", b.out)

    def test_a_fault_of_next_beside_a_healthy_rust_still_rolls_back(self):
        b = self.deployed()
        b.traffic(300, 60, minutes=9)
        self.rust_log(b, 3000, 0)   # which must not thin out Next's share
        self.assertEqual(b.watch(ago=600), 1, b.out)
        self.assertTrue(b.rolled_back(), b.out)
        self.assertIn("60 of 360 answers", b.mail()[0][1])

    def test_a_stand_in_that_fails_too_is_next_s_fault_as_well(self):
        b = self.deployed()
        b.traffic(300, 0)
        self.rust_log(b, 0, 120, 502, "stand-in")
        self.assertEqual(b.watch(ago=600), 1, b.out)
        self.assertTrue(b.rolled_back(), b.out)
        (subject, text), = b.mail()
        self.assertTrue(subject.endswith("problem, rolled back"), subject)
        self.assertIn("The Rust service fails as well: 120 of 120", text)

    def test_a_visitor_cannot_mark_a_line(self):
        b = self.deployed()
        b.traffic(300, 60, minutes=9)
        log = b.dir / "log/eno-vn.access.log"
        log.write_text(log.read_text().replace('"ua"', '"ua eno-rs=rust"'))
        self.assertEqual(b.watch(ago=600), 1, b.out)
        self.assertTrue(b.rolled_back(), b.out)

    def test_restart_loop(self):
        for later in ("running 3", "restarting 1"):   # up between two crashes, and caught while down
            with self.subTest(later=later):
                b = self.deployed()
                d = b.dir / "bin/docker"   # the first look sees 0 restarts, every later one these
                d.write_text(d.read_text().replace('*RestartCount*) cat "$SBX/container" ;;',
                             f'*RestartCount*) if [ -f "$SBX/seen" ]; then echo "c1 {later} 2026-12-01T00:00:00Z"; else touch "$SBX/seen"; cat "$SBX/container"; fi ;;'))
                self.assertEqual(b.watch(), 1, b.out)
                self.assertTrue(b.rolled_back(), b.out)
                self.assertIn(f"restarted {later[-1]} times", b.mail()[0][1])

    def test_a_rate_limited_health_check_is_an_answer(self):
        b = self.deployed()
        b.put("health", "429")
        self.assertEqual(b.watch(), 0, b.out)
        self.assertEqual(b.mail(), [])
        self.assertFalse(b.rolled_back())

    def test_no_health(self):
        b = self.deployed()
        b.put("health", "503")
        self.assertEqual(b.watch(), 1, b.out)
        self.assertIn("does not answer its health check", b.mail()[0][1])
        self.assertTrue(b.rolled_back(), b.out)

    def test_error_lines(self):
        b = self.deployed()
        b.put("app-log", "".join(f'{time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(time.time() - 5 * i))}.123456789Z {{"severity":"ERROR","message":"boom"}}\n' for i in range(100)))
        self.assertEqual(b.watch(ago=600), 1, b.out)
        self.assertIn("error lines", b.mail()[0][1])
        self.assertIn("The server said: REDACTED", b.mail()[0][1])

    def test_already_broken_before_is_not_rolled_back(self):
        b = self.box()
        b.put("health", "503")
        b.after_deploy()
        (b.dir / "opt/eno/deploy-auto-rollback").write_text("on")
        self.assertEqual(b.watch(), 1, b.out)
        self.assertFalse(b.rolled_back())
        self.assertIn("before the deploy", b.mail()[0][1])

    def test_a_deploy_that_is_running_is_left_alone(self):
        b = self.deployed()
        b.put("health", "503")
        with open(b.dir / "run/eno-deploy.lock", "w") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            self.assertEqual(b.watch(), 1, b.out)
        self.assertFalse(b.rolled_back())
        self.assertIn("another deploy is running", b.mail()[0][1])

    def test_a_later_deploy_that_stopped_leaves_no_older_version(self):
        b = self.deployed()
        b.put("health", "503")
        b.put("prev-image", "sha256:0123456789abcdef\n")   # what pin_prev left: the version being watched
        self.assertEqual(b.watch(), 1, b.out)
        self.assertFalse(b.rolled_back())
        self.assertIn("is not on the server", b.mail()[0][1])
        self.assertNotIn("--rollback", b.mail()[0][1])
        self.assertIn("no older version to go back to", b.mail()[0][1])

    def test_no_older_image_and_not_readable_are_told_apart(self):
        for code, say, offers in ("1", "is not on the server any more", False), ("125", "it could not be read whether", True):
            with self.subTest(code=code):
                b = self.deployed()
                b.put("health", "503")
                (b.dir / "prev-image").unlink()
                b.put("prev-code", code)
                self.assertEqual(b.watch(), 1, b.out)
                self.assertFalse(b.rolled_back())
                self.assertIn(say, b.mail()[0][1])
                self.assertEqual("--rollback" in b.mail()[0][1], offers)

    def test_a_short_baseline_only_reports(self):
        b = self.box()
        b.put("container", f"c1 running 0 {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(time.time() - 120))}\n")
        b.after_deploy()
        (b.dir / "opt/eno/deploy-auto-rollback").write_text("on")
        self.assertEqual(self.spike(b), 1, b.out)
        self.assertFalse(b.rolled_back())
        self.assertIn("too short to compare", b.mail()[0][1])

    def test_an_old_baseline_does_not_stand_in(self):
        b = self.deployed()
        f = b.dir / "run/eno-deploy-watch/baseline.json"
        self.assertTrue(f.exists())
        w = b.dir / "opt/eno/app/infra/vn-node/deploy-gate/eno-deploy-watch.py"
        w.write_text(w.read_text().replace("    c = container()\n    started", "    raise OSError\n    started"))
        self.assertNotEqual(subprocess.run([sys.executable, w, "baseline"], env=b.env(), capture_output=True).returncode, 0)
        self.assertFalse(f.exists())

    def test_no_baseline_only_reports(self):
        b = self.deployed()
        (b.dir / "run/eno-deploy-watch/baseline.json").unlink()
        b.put("health", "503")
        self.assertEqual(b.watch(), 1, b.out)
        self.assertFalse(b.rolled_back())

    def test_a_newer_deploy_ends_it(self):
        for name, text, setting in (("last-deployed-sha", "f" * 40, "on"), ("deploy-incomplete", "", None), ("last-deployed-sha", "f" * 40, None)):
            b = self.deployed(setting=setting)
            b.put("health", "503")
            (b.dir / "opt/eno" / name).write_text(text)
            self.assertEqual(b.watch(), 0, b.out)
            self.assertEqual((b.mail(), b.rolled_back()), ([], False))

    def test_rollback_for_another_commit_is_refused(self):
        b = self.deployed()
        self.assertEqual(b.deploy("--rollback", f"--only-if-deployed={b.old}"), 3)
        self.assertFalse(b.rolled_back())
        self.assertEqual(b.state("last-deployed-sha"), b.sha)

    def test_failed_rollback_says_so(self):
        b = self.deployed()
        b.put("health", "503")
        (b.dir / "opt/eno/secrets/cf-token").unlink()   # the purge cannot run, so --rollback exits 1
        self.assertEqual(b.watch(), 1, b.out)
        self.assertIn("ROLLBACK FAILED", b.mail()[0][0])

    def test_blind_is_said(self):
        b = self.deployed()
        (b.dir / "log/eno-vn.access.log").unlink()
        self.assertEqual(b.watch(), 1, b.out)
        self.assertIn("could not be watched", b.mail()[0][0])

    def test_a_watch_that_does_not_start_does_not_fail_the_deploy(self):
        b = self.box()
        (b.dir / "bin/systemd-run").write_text("#!/bin/bash\nexit 1\n")
        self.assertEqual(b.deploy(), 0, b.out)
        self.assertIn("did not start", b.out)


class Limits(unittest.TestCase):
    def setUp(self):
        self.w = load("eno-deploy-watch.py")
        self.base = {"healthy": True, "restarting": False, "seconds": 3600, "total": 1000, "bad": 10, "errors": 60}

    def test_5xx(self):
        t = [i * 20 for i in range(30)]
        self.assertTrue(self.w.too_many_5xx(self.base, 300, t))
        self.assertFalse(self.w.too_many_5xx(self.base, 700, t), "under five times the baseline")
        self.assertFalse(self.w.too_many_5xx(self.base, 300, t[:19]), "too few")
        self.assertFalse(self.w.too_many_5xx(self.base, 300, [100] * 30), "one burst")
        self.assertFalse(self.w.too_many_5xx(None, 5000, t), "under two per cent")

    def test_errors(self):
        t = [i * 5 for i in range(40)]
        self.assertTrue(self.w.too_many_errors(self.base, t, 300))
        self.assertFalse(self.w.too_many_errors(self.base, t, 600), "under five times the baseline")
        self.assertFalse(self.w.too_many_errors(self.base, [100] * 40, 300), "one burst")
        self.assertFalse(self.w.too_many_errors({**self.base, "errors": 0}, t, 900), "a few lines a minute after a silent hour")

    def test_rotated_log(self):
        with tempfile.TemporaryDirectory() as d:
            line = lambda t, c: f'1.1.1.1 - - [{time.strftime("%d/%b/%Y:%H:%M:%S +0000", time.gmtime(t))}] "GET / HTTP/1.1" {c} 1 "-" "-"\n'
            now = int(time.time())
            Path(d, "a.log.1").write_text(line(now - 5000, 500) + line(now - 100, 500))
            Path(d, "a.log").write_text(line(now - 10, 200))
            self.w.ACCESS_LOGS = (d + "/a.log",)
            r = self.w.requests(now - 1000, now)
            self.assertEqual((len(r["all"]), len(r["bad"])), (2, 1))

    def test_a_big_log_is_read_from_its_end(self):
        with tempfile.TemporaryDirectory() as d:
            now = int(time.time())
            with open(d + "/a.log", "w") as f:
                for t in range(now - 90000, now):
                    f.write(f'1.1.1.1 - - [{time.strftime("%d/%b/%Y:%H:%M:%S +0000", time.gmtime(t))}] "GET / HTTP/1.1" 200 1 "-" "-"\n')
            self.w.ACCESS_LOGS = (d + "/a.log",)
            self.assertEqual(len(self.w.requests(now - 1000, now)["all"]), 1000)
            self.assertLess(len(self.w.tail_since(d + "/a.log", now - 1000)[0]), 80000)


def load(name):
    spec = importlib.util.spec_from_file_location(re.sub(r"\W", "_", name), HERE / name)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def commands(b, code):
    """Everything a run called, without what differs from box to box."""
    text = "\n".join([*b.calls(), f"exit {code}"])
    for a, c in ((str(b.dir), "BOX"), (sys.executable, "python3"), (b.sha, "NEW"), (b.old, "OLD"), (b.sha[:9], "NEW"), (b.sha[:7], "NEW")):
        text = text.replace(a, c)
    text = re.sub(r"--since \d+", "--since TIME", text)
    return re.sub(r"m\.[\d.]+", "TMP", re.sub(r"(d=|probe-)\d+", r"\1N", re.sub(r"\.new\.\d+", ".new.PID", text))).splitlines()


def compare(ref):
    """What the deploy script of `ref` runs, and what today's does, in the same box."""
    import difflib
    old = subprocess.run(["git", "show", f"{ref}:infra/vn-node/eno-deploy.sh"], cwd=REPO, check=True, capture_output=True, text=True).stdout
    changed = 0
    for title, args, fails in (("normal deploy", (), False), ("the live check fails", (), True), ("--rollback", ("--rollback",), False)):
        seen = []
        for script in (old, None):
            b = Box(script=script)
            if fails:
                b.put("probe-fails", "")
            code = b.deploy(*args)
            seen.append(commands(b, code))
            b.close()
        diff = [l for l in difflib.unified_diff(*seen, lineterm="", n=0) if not l.startswith(("---", "+++", "@@"))]
        changed += sum(l[0] == "-" for l in diff)
        print(f"== {title}: {len(seen[0])} commands before, {len(seen[1])} now, {sum(l[0] == '-' for l in diff)} gone")
        print("\n".join("  " + l[:230] for l in diff))
    return 1 if changed else 0


if __name__ == "__main__":
    if "--compare" in sys.argv:
        sys.exit(compare(sys.argv[sys.argv.index("--compare") + 1]))
    if len(sys.argv) > 1:
        unittest.main()
    # Every test has its own box, so they run side by side.
    tests = [t for s in unittest.defaultTestLoader.loadTestsFromModule(sys.modules["__main__"]) for t in s]
    def one(t):
        r = unittest.TestResult()
        t.run(r)
        return t, r
    failed = 0
    with ThreadPoolExecutor(8) as pool:
        for t, r in pool.map(one, tests):
            for _, trace in r.failures + r.errors:
                failed += 1
                print(f"FAIL {t.id()}\n{trace}", file=sys.stderr)
    print(f"{len(tests)} tests, {failed} failures", file=sys.stderr)
    print("FAILED" if failed else "OK", file=sys.stderr)
    sys.exit(1 if failed else 0)
