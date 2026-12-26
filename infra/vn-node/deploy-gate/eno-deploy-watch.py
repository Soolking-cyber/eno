#!/usr/bin/env python3
"""
eno · the 15 minutes after a deploy. eno-deploy.sh runs `baseline` before it builds and starts `watch` (its own systemd unit,
eno-deploy-watch, so a dropped ssh does not end it) once the deploy is complete. README.md has the settings.

COMPARED WITH THE HOUR BEFORE THE DEPLOY (less if the app was started later than that):
  · health     three failed looks in a row at the app itself (loopback, not through Cloudflare)
  · restarts   the container restarted twice, or is not running on two looks in a row
  · 5xx        the share of answers in nginx's own log
  · errors     error lines the app wrote, per minute
5xx and errors count only when they are many, at least FACTOR times the baseline, and spread over MINUTES different minutes: a
burst is not a regression. It judges the last five minutes and the whole watch.

ON A REGRESSION it emails support@eno.vn through eno-job-watch's own mail code and stops. It rolls back first, with
`eno-deploy.sh --rollback`, ONLY when the owner's setting is on, the deploy carried no database or legal change, no other
deploy is running, and the baseline shows the fault is new.
⛔ WHAT THE RUST SERVICE ANSWERS IS COUNTED APART (nginx marks it in the same log, rs/eno-rs-location.conf): a fault of it is emailed as
its own and never rolls Next back.
⛔ A NEWER DEPLOY, OR A ROLLBACK BY HAND, ENDS THE WATCH: it speaks for one container of one commit. `--only-if-deployed` makes
eno-deploy.sh check that again under its lock.
"""
import argparse
import collections
import fcntl
import functools
import importlib.util
import json
import os
import re
import subprocess
import sys
import time
from datetime import datetime

CONTAINER = "eno-vn-app"
HEALTH = "http://127.0.0.1:3001/api/v1/status"
ACCESS_LOGS = ("/var/log/nginx/eno-vn.access.log", "/var/log/nginx/eno-vn-shops.access.log")
BASELINE = "/run/eno-deploy-watch/baseline.json"
SETTING = "/opt/eno/deploy-auto-rollback"   # the one setting: the word `on` in this file. Anything else, or no file: alert only
DEPLOYED = "/opt/eno/last-deployed-sha"
LOCK = "/var/lock/eno-deploy.lock"
INCOMPLETE = "/opt/eno/deploy-incomplete"
DEPLOY = "/opt/eno/app/infra/vn-node/eno-deploy.sh"
JOB_WATCH = ("/opt/eno/bin/eno-job-watch.py", "/opt/eno/app/infra/vn-node/job-watch/eno-job-watch.py")

BASE_S, ENOUGH_S = 3600, 600
RECENT_S = 300
FACTOR = 5
MINUTES = 3
MIN_5XX, MIN_SHARE = 20, 0.02
MIN_ERRORS, QUIET_ERRORS = 30, 1 / 60   # a second: a quieter hour before counts as one line a minute
ERROR_LINE = re.compile(r'"severity":"(?:ERROR|CRITICAL)"|^\s*⨯|^(?:Uncaught )?\w*Error\b|unhandled ?rejection|uncaught ?exception', re.I)
RUST_LINE = re.compile(r'" eno-rs=(rust|stand-in)$')   # Rust answered; or Next did, after Rust had failed
ACCESS_LINE = re.compile(r'\[([^\]]+)\] "([^"]*)" (\d{3}) ')


def run(*argv, timeout=20):
    """(exit code, stdout, stderr); exit code None = it could not be run or took too long."""
    try:
        r = subprocess.run(argv, capture_output=True, encoding="utf-8", errors="replace", timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        return None, "", ""
    return r.returncode, r.stdout, r.stderr


# ── What can be read. None = "not known", never "fine" ────────────────────────────────────────────────

def container():
    code, out, _ = run("docker", "inspect", "-f", "{{.Id}} {{.State.Status}} {{.RestartCount}} {{.State.StartedAt}}", CONTAINER)
    p = out.split()
    if code != 0 or len(p) != 4 or not p[2].isdigit():
        return None
    return {"id": p[0], "status": p[1], "restarts": int(p[2]), "started": stamp(p[3])}


def stamp(rfc3339):
    m = re.match(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(\.\d{1,6})?\d*(Z|[+-]\d\d:\d\d)", rfc3339)
    if not m:
        return None
    return datetime.fromisoformat(m.group(1) + (m.group(3) if m.group(3) != "Z" else "+00:00")).timestamp() + float(m.group(2) or 0)


def healthy():
    code, out, _ = run("curl", "-s", "-o", "/dev/null", "-m", "10", "-H", "Host: eno.vn", "-w", "%{http_code}", HEALTH)
    return code == 0 and out.strip() in ("200", "429")   # a rate-limited answer is an answer


@functools.lru_cache(maxsize=4096)
def nginx_time(text):
    try:
        return datetime.strptime(text, "%d/%b/%Y:%H:%M:%S %z").timestamp()
    except ValueError:
        return None


def tail_since(path, since):
    """The lines of a log from `since` on, read from its end; and whether the file starts later than that."""
    size, want = os.path.getsize(path), 4 << 20
    with open(path, "rb") as f:
        while True:
            start = max(0, size - want)
            f.seek(start)
            lines = f.read(size - start).decode("utf-8", "replace").splitlines()
            if start:
                lines = lines[1:]   # cut in the middle
            first = next((t for l in lines if (m := ACCESS_LINE.search(l)) and (t := nginx_time(m.group(1)))), None)
            if start == 0 or (first and first < since):
                return lines, start == 0 and (first is None or first >= since)
            want *= 4


def requests(since, until):
    """{all: [times], bad: [times of 5xx], paths: Counter, rust: the same of what was sent to Rust} or None when the main log cannot be read."""
    next_, rust = ({"all": [], "bad": [], "paths": collections.Counter()} for _ in range(2))
    for i, path in enumerate(ACCESS_LOGS):
        try:
            lines, short = tail_since(path, since)
            if short and os.path.exists(path + ".1"):   # rotated in between
                lines = tail_since(path + ".1", since)[0] + lines
        except OSError:
            if i == 0:
                return None
            continue
        for line in lines:
            m = ACCESS_LINE.search(line)
            t = m and nginx_time(m.group(1))
            if not t or not since <= t <= until:
                continue
            by = RUST_LINE.search(line)
            stand_in = by and by.group(1) == "stand-in"
            fault = m.group(3)[0] == "5"
            # A stand-in is a fault of Rust's and an answer of Next's.
            for who, failed in ([(rust, fault or stand_in)] if by else []) + ([(next_, fault)] if stand_in or not by else []):
                who["all"].append(t)
                if failed:
                    who["bad"].append(t)
                    # The area only (/api/listings, /c): a full address can carry an id or what a person typed.
                    part = (m.group(2).split(" ") + ["", ""])[1].split("?")[0].split("/")
                    who["paths"]["/" + "/".join(part[1:3] if part[1:2] == ["api"] else part[1:2])] += 1
    return {**next_, "rust": rust}


def error_lines(since, until):
    """{times, sample} of the app's error lines, or None."""
    code, out, err = run("docker", "logs", "-t", "--since", str(int(since)), CONTAINER, timeout=60)
    if code != 0:
        return None
    times, sample = [], ""
    for line in out.splitlines() + err.splitlines():
        when, _, text = line.partition(" ")
        if ERROR_LINE.search(text) and (t := stamp(when)) and since <= t <= until:
            times.append(t)
            sample = text
    return {"times": times, "sample": sample}


# ── The decision (pure) ───────────────────────────────────────────────────────────────────────────────

def spread(times):
    return len({int(t // 60) for t in times})


def too_many_5xx(base, total, bad):
    share = len(bad) / total if total else 0
    before = base["bad"] / base["total"] if base and base["total"] else 0
    return len(bad) >= MIN_5XX and share >= max(MIN_SHARE, FACTOR * before) and spread(bad) >= MINUTES


def too_many_errors(base, times, seconds):
    before = base["errors"] / base["seconds"] if base and base["errors"] is not None else 0
    before = max(before, QUIET_ERRORS)
    return len(times) >= MIN_ERRORS and len(times) / seconds >= FACTOR * before and spread(times) >= MINUTES


def why_not_roll_back(kind, base, keep, setting_on, busy, older):
    """Every reason against an automatic rollback; an empty list allows it."""
    out = []
    if not setting_on:
        out.append("automatic rollback is switched off")
    if keep:
        out.append(f"this deploy came with {keep}, so going back to the older version needs a decision")
    if busy:
        out.append("another deploy is running right now")
    if older is None:
        out.append("it could not be read whether the version from before this deploy is still on the server")
    elif not older:
        out.append("the version from before this deploy is not on the server any more (a later deploy that began and stopped replaces it)")
    if not base:
        out.append("there are no numbers from before the deploy to compare with")
    elif kind == "health" and not base["healthy"]:
        out.append("the site failed the same check before the deploy")
    elif kind == "restarts" and base["restarting"]:
        out.append("the app was already restarting before the deploy")
    elif (kind == "5xx" and base["total"] is None) or (kind == "errors" and base["errors"] is None):
        out.append("this number could not be read before the deploy")
    elif kind in ("5xx", "errors") and base["seconds"] < ENOUGH_S:
        out.append("the app had started less than ten minutes before the deploy, too short to compare with")
    return out


# ── Before the deploy ─────────────────────────────────────────────────────────────────────────────────

def baseline():
    now = time.time()
    try:
        os.unlink(BASELINE)   # an earlier deploy's must not stand in for this one's
    except FileNotFoundError:
        pass
    c = container()
    started = c["started"] if c and c["started"] else None
    since = max(now - BASE_S, started or 0)
    req, err = requests(since, now), error_lines(since, now)
    base = {"healthy": healthy(), "restarting": bool(c and c["restarts"] and started and now - started < BASE_S),
            "seconds": max(1, now - since), "total": len(req["all"]) if req else None, "bad": len(req["bad"]) if req else 0,
            "errors": len(err["times"]) if err else None,
            "rust": {"total": len(req["rust"]["all"]), "bad": len(req["rust"]["bad"])} if req else None}
    os.makedirs(os.path.dirname(BASELINE), exist_ok=True)
    with open(BASELINE + ".new", "w", encoding="utf-8") as f:
        json.dump(base, f)
    os.replace(BASELINE + ".new", BASELINE)
    print(f"before the deploy ({base['seconds'] / 60:.0f} min): {base['bad']} of {base['total']} answers were 5xx, {base['errors']} error lines, "
          f"health {'ok' if base['healthy'] else 'FAILED'}")
    return 0


# ── After the deploy ──────────────────────────────────────────────────────────────────────────────────

def read(path):
    try:
        with open(path, encoding="utf-8") as f:
            return f.read().strip()
    except OSError:
        return ""


def load_baseline(now):
    try:
        if now - os.path.getmtime(BASELINE) > 6 * 3600:   # an older deploy's
            return None
        base = json.loads(read(BASELINE))
        return base if {"healthy", "restarting", "seconds", "total", "bad", "errors"} <= base.keys() else None
    except (OSError, ValueError, AttributeError):
        return None


def job_watch():
    for path in JOB_WATCH:
        try:
            spec = importlib.util.spec_from_file_location("eno_job_watch", path)
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            return mod
        except Exception as e:
            print(f"deploy-watch: {path}: {type(e).__name__}")
    return None


def alert(subject, lines):
    jw = job_watch()
    for attempt in range(3):
        way = jw and jw.send(subject, "\n".join(lines) + "\n")
        if way:
            print(f"deploy-watch: emailed through {way}")
            return True
        if attempt < 2:
            time.sleep(5)
    print("deploy-watch: ⛔ THE ALERT COULD NOT BE SENT:\n" + subject + "\n" + "\n".join(lines))
    return False


UNWATCHED = ["The deploy finished, but the 15-minute check after it could not read what it needs. Nothing is known to be wrong.", "",
             "What to do: paste this to Claude:", "  Check the deploy watch on the eno.vn server (journalctl -u eno-deploy-watch)."]


def superseded(sha, first):
    c = container()
    return read(DEPLOYED) != sha or os.path.exists(INCOMPLETE) or bool(c and first and c["id"] != first["id"])


def deploy_running():
    """eno-deploy.sh holds this lock from its first line to the end of its last check."""
    try:
        with open(LOCK, "a") as f:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        return True
    except OSError as e:
        print(f"deploy-watch: lock: {type(e).__name__}")
    return False


def older_kept():
    """Is :prev another image than the one serving? None = could not be read. eno-deploy.sh pins it from the running container before every build, so a
    deploy that began after this one and stopped before its swap leaves :prev = the version being watched."""
    a, prev, _ = run("docker", "image", "inspect", "-f", "{{.Id}}", "eno-vn:prev")
    b, now, _ = run("docker", "inspect", "-f", "{{.Image}}", CONTAINER)
    if a == 1 and b == 0:   # docker answered: there is no such image
        return False
    return prev.strip() != now.strip() if a == 0 and b == 0 else None


def rust_fault(base, req, start, now):
    """What is wrong with the Rust service, or None."""
    before = base.get("rust") if base else None
    for since in (start, now - RECENT_S):
        total, bad = sum(t >= since for t in req["all"]), [t for t in req["bad"] if t >= since]
        if too_many_5xx(before, total, bad):
            worst = ", ".join(f"{p} ({n})" for p, n in req["paths"].most_common(3))
            return f"{len(bad)} of {total} requests to the Rust service failed ({100 * len(bad) / total:.1f} %). Next answered in its place where it could. Most: {worst}."
    return None


def tell_rust_fault(name, what):
    alert(f"{name}: the Rust service has a problem", [
        "The Rust service fails. The new version of the site was not rolled back for it, and is still being watched.", "", f"  {what}", "",
        "What to do: paste this to Claude:",
        "  The Rust service on the eno.vn server fails. Send it back to Next (infra/vn-node/rs/eno-route.sh all-off), then find out why (docker logs eno-rs-a and eno-rs-b)."])


def regression(first, base, start, now, state):
    """(kind, what happened) or None."""
    state["sick"] = 0 if healthy() else state["sick"] + 1
    c = container()
    if c is None or first is None:
        state["blind"]["the container's state"] += 1
    else:
        state["down"] = 0 if c["status"] == "running" else state["down"] + 1
        again = c["restarts"] - first["restarts"]
        if again >= 2 or state["down"] >= 2:
            return "restarts", f"The app restarted {again} times since the deploy (state now: {c['status']})."
    if state["sick"] >= 3:
        return "health", "The app does not answer its health check."
    req, err = requests(start, now), error_lines(start, now)
    if req is None:
        state["blind"]["nginx's log"] += 1
    if err is None:
        state["blind"]["the app's log"] += 1
    recent = now - RECENT_S
    state["rust"] = req and rust_fault(base, req["rust"], start, now)
    if req:
        for since in (start, recent):
            total, bad = sum(t >= since for t in req["all"]), [t for t in req["bad"] if t >= since]
            if too_many_5xx(base, total, bad):
                before = f"{100 * base['bad'] / base['total']:.1f} %" if base and base["total"] else "not known"
                worst = ", ".join(f"{p} ({n})" for p, n in req["paths"].most_common(3))
                return "5xx", f"{len(bad)} of {total} answers are server errors ({100 * len(bad) / total:.1f} %; before the deploy: {before}). Most: {worst}."
    if err:
        late = [t for t in err["times"] if t >= recent]
        # Never less than a minute, or the first look would divide by almost nothing.
        if too_many_errors(base, err["times"], max(60, now - start)) or too_many_errors(base, late, min(RECENT_S, max(60, now - start))):
            state["sample"] = err["sample"]
            before = f"{base['errors'] / base['seconds'] * 60:.1f} a minute" if base and base["errors"] is not None else "not known"
            return "errors", f"The app wrote {len(err['times'])} error lines in {(now - start) / 60:.0f} minutes (before the deploy: {before})."
    return None


def roll_back(sha):
    """eno-deploy.sh's exit code: 0 = the previous version serves again, 3 = another deploy replaced this one first."""
    try:
        r = subprocess.run(["bash", DEPLOY, "--rollback", f"--only-if-deployed={sha}"], stdin=subprocess.DEVNULL, timeout=1200)
        return r.returncode
    except (OSError, subprocess.TimeoutExpired) as e:
        print(f"deploy-watch: rollback: {type(e).__name__}")
        return 1


def watch(a):
    start = time.time()
    base, first = load_baseline(start), container()
    name, rust_told = f"eno.vn deploy {a.sha[:9]}", False
    state = {"sick": 0, "rust": None, "down": 0, "sample": "", "blind": collections.Counter()}
    looks, found = 0, None
    print(f"deploy-watch: {a.sha[:9]} for {a.seconds / 60:.0f} min, automatic rollback {'ON' if read(SETTING) == 'on' else 'off'}", flush=True)
    while time.time() - start < a.seconds:
        time.sleep(a.every)
        found = regression(first, base, start, time.time(), state)
        looks += 1
        if superseded(a.sha, first):
            print("deploy-watch: another deploy or a rollback took over; stopping")
            return 0
        if found:
            break
        if state["rust"] and not rust_told:
            rust_told = True
            print(f"deploy-watch: RUST: {state['rust']}", flush=True)
            tell_rust_fault(name, state["rust"])
    if not found:
        blind = [what for what, n in state["blind"].items() if n * 2 > looks]
        if blind:
            print(f"deploy-watch: could not read {' and '.join(blind)} on most looks")
            alert(f"{name}: could not be watched", UNWATCHED)
            return 1
        print(f"deploy-watch: healthy after {looks} looks")
        return 0

    kind, what = found
    print(f"deploy-watch: REGRESSION ({kind}): {what}", flush=True)
    busy = deploy_running()
    older = older_kept()   # after the lock: a deploy that pins :prev in between is then seen
    against = why_not_roll_back(kind, base, a.keep, read(SETTING) == "on", busy, older)
    code = None if against else roll_back(a.sha)
    if code == 3:
        print("deploy-watch: another deploy took over; stopping")
        return 0
    lines = [f"After the deploy of {a.sha[:9]} the site got worse.", "", f"  {what}"]
    jw = job_watch() if state["sample"] else None
    if jw:
        lines.append(f"  The server said: {jw.redact(state['sample'])}")
    if state["rust"]:
        lines.append(f"  The Rust service fails as well: {state['rust']}")
    lines.append("")
    if against:
        subject = f"{name}: problem, NOT rolled back"
        # Without an older image the script's rollback would start the same version again.
        advice = ("decide whether to roll back (eno-deploy.sh --rollback)" if older is not False
                  else "fix it with a new deploy: the server has no older version to go back to, unless one is built from an earlier commit")
        lines += ["It was not rolled back: " + "; ".join(against) + ".", "", "What to do: paste this to Claude:",
                  f"  The eno.vn deploy {a.sha[:9]} made the site worse. Look at it now and {advice}."]
    elif code == 0:
        subject = f"{name}: problem, rolled back"
        lines += ["The version from before the deploy is serving again.", "The new code is still on main, so the next deploy brings it back.", "",
                  "What to do: paste this to Claude:", f"  The eno.vn deploy {a.sha[:9]} was rolled back automatically. Find out why and fix it before the next deploy."]
    else:
        subject = f"{name}: problem, ROLLBACK FAILED"
        lines += ["The automatic rollback did not finish. The site may be down.", "", "What to do NOW: paste this to Claude:",
                  f"  The eno.vn deploy {a.sha[:9]} is bad and its automatic rollback failed. Look now (journalctl -u eno-deploy-watch)."]
    alert(subject, lines)
    return 1


def main(argv):
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="do", required=True)
    sub.add_parser("baseline")
    w = sub.add_parser("watch")
    w.add_argument("--sha", required=True)
    w.add_argument("--keep", required=True, help="why the older version must not come back by itself; empty = it may")
    w.add_argument("--seconds", type=float, default=900)
    w.add_argument("--every", type=float, default=30)
    a = p.parse_args(argv)
    if a.do == "baseline":
        return baseline()
    try:
        return watch(a)
    except Exception as e:   # a watch that dies says so
        print(f"deploy-watch: {type(e).__name__}: {e}")
        alert(f"eno.vn deploy {a.sha[:9]}: could not be watched", UNWATCHED)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
