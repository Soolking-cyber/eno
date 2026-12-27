#!/usr/bin/env python3
"""
eno · the JOB WATCH — one email to support@eno.vn when a scheduled job on this box fails (owner, 2026-12-13, after the
affiliate-crawl job had failed ten nights in a row unseen: a red systemd unit tells nobody).

Run every ten minutes by eno-job-watch.timer as /opt/eno/bin/eno-job-watch.py. Python 3.12 STANDARD LIBRARY ONLY (the host
has no pip packages). Tests: `python3 -B -m unittest test_eno_job_watch` in this directory. Install: README.md.

WHAT IT WATCHES: every eno-* / reach-* unit that has an ACTIVE timer, read from systemd itself — a new job is watched without
a line here, and a disabled timer is not (a retired job stays "failed" for ever), except the few in REQUIRED: those are
reported when their timer is gone. It reads, and changes nothing.

WHEN IT WRITES (replayed over 2026-11-14 → 12-13: 20 emails, ten of them affiliate-crawl; alerting on every failure: 45):
  · a job whose next run is 13 h away or more: its first failure; 6–13 h: the 2nd failed run in a row; sooner: the 3rd. (13,
    not 24: a daily job caught up late after a reboot has a short gap that day.) A frequent job that a restart cut off recovers by itself on the next run.
  · …and only when it is still failed 15 minutes after it was first seen so, with no good run since.
  · a job still running after 3 hours (the longest takes half an hour; most units have no time limit of their own); Reach's Facebook jobs
    have longer limits, in STUCK_LONG.
  · at most one email a job in 20 hours, so a job that fails every night is reported every night.
Jobs due at the same scan share one email.

⛔ TWO WAYS OUT. The mail server on this box first (no daily quota), then Resend. Both failing = exit 1, nothing is marked as
sent, and the next scan tries again. Both end in the same mailbox, on this box: Resend covers a refused login or a full
queue, and holds the message while the mail server is down — it does not replace it.
⛔ WHAT IT REMEMBERS IS IN /run (memory): a full disk is one of the things that makes jobs fail, and must not silence this.
⛔ THE EMAIL CARRIES ONE LOG LINE, with addresses, long numbers and anything shaped like a key removed (redact).
"""
import json
import os
import re
import smtplib
import ssl
import subprocess
import sys
import time
import urllib.request
from datetime import datetime, timedelta, timezone
from email.message import EmailMessage

TO = "support@eno.vn"
CONTAINER = "eno-vn-app"
ENV_FILE = "/opt/eno/secrets/eno-vn.env"
STATE = os.environ.get("ENO_JOB_WATCH_STATE", "/run/eno-job-watch/state.json")
WATCHED = re.compile(r"^(?:eno|reach)-[A-Za-z0-9@._-]+\.service$")
SELF = "eno-job-watch.service"
SETTLE_S = 15 * 60
COOLDOWN_S = 20 * 3600
STUCK_S = 3 * 3600
# Reach's Facebook jobs share one account, so they run one after another and the wait for the one before counts as running.
STUCK_LONG = {"reach-facebook-import.service": 6 * 3600, "reach-facebook-questions.service": 7 * 3600,
              "reach-facebook-reader.service": 8 * 3600, "reach-facebook-leads.service": 10 * 3600,
              "reach-facebook-check.service": 11 * 3600}  # the check carries out a "Run now" itself
# Started by another job, so no timer lists it: watched while that job's timer is on, with that job's gap.
STARTED_BY = {"reach-facebook-questions.service": "reach-facebook-leads.service"}
# Jobs that delete personal data on a deadline, and the backup: a timer that is off or missing is itself the fault, and the scan
# below cannot see it (it reads ACTIVE timers). Retired one on purpose? Take its line out here.
REQUIRED = ("eno-backup.service", "eno-restore-drill.service", "eno-cron-business-verification-retention.service",
            "eno-cron-school-proof-retention.service", "eno-cron-storage-tombstones.service",
            "eno-cron-teacher-draft-retention.service", "eno-cron-visa-retention.service")
DETAILS_S = 60
HOUR = 3600
ICT = timezone(timedelta(hours=7))


def run(*argv, timeout=15):
    """A command's stdout, or '' when it fails: a missing answer is "not known", never "fine"."""
    try:
        # errors="replace": eno-cron.sh cuts its log line at 200 bytes, in the middle of a Vietnamese letter if it falls so.
        r = subprocess.run(argv, capture_output=True, encoding="utf-8", errors="replace", timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        return ""
    return r.stdout if r.returncode == 0 else ""


# ── What systemd knows ────────────────────────────────────────────────────────────────────────────────

def timers():
    """{service: seconds between its runs} of every watched job with an active timer. Raises when systemd gives no list."""
    out = {}
    for t in json.loads(run("systemctl", "list-timers", "--no-pager", "--output=json") or "[]"):
        unit = t.get("activates") or ""
        if not WATCHED.match(unit) or unit == SELF:
            continue
        nxt, last = t.get("next") or 0, t.get("last") or 0
        # Microseconds. Never run yet, or no next run: a rare job, reported on its first failure.
        out[unit] = (nxt - last) / 1e6 if nxt and last and nxt > last else 24 * HOUR
    out.update({unit: out[by] for unit, by in STARTED_BY.items() if by in out})
    return out


def unit_state(show, now, stuck_s=STUCK_S):
    """
    One unit's `systemctl show` block → ('ok' | 'failed' | 'stuck' | 'busy' | 'unknown', when its last run ended — for a stuck
    one, began — as a unix time). 'unknown' is a job that has not run since the box started.
    """
    p = dict(line.split("=", 1) for line in show.splitlines() if "=" in line)
    stamp = re.match(r"^@(\d+)", p.get("StateChangeTimestamp", ""))
    if p.get("ActiveState") in ("activating", "active", "deactivating", "reloading"):
        # Every job here is Type=oneshot: `activating` for as long as it runs.
        stuck = p["ActiveState"] == "activating" and stamp and now - int(stamp.group(1)) >= stuck_s
        return ("stuck", int(stamp.group(1))) if stuck else ("busy", 0)
    if not stamp or "Result" not in p:
        return "unknown", 0
    return ("ok" if p["Result"] == "success" and p.get("ActiveState") != "failed" else "failed"), int(stamp.group(1))


def unit_states(units, now):
    """{unit: unit_state} in ONE question to systemd. Raises when it does not answer for every unit: never "nothing failed"."""
    raw = run("systemctl", "show", *units, "--timestamp=unix", "-p", "Id,ActiveState,Result,StateChangeTimestamp")
    blocks = {m.group(1): b for b in raw.split("\n\n") if (m := re.search(r"^Id=(.+)$", b, re.M))}
    missing = [u for u in units if u not in blocks]
    if missing:
        raise RuntimeError(f"systemd did not answer for {len(missing)} of {len(units)} jobs")
    return {u: unit_state(blocks[u], now, STUCK_LONG.get(u, STUCK_S)) for u in units}


def last_good(unit):
    """When the job last finished well, as a unix time, or None (not in the journal)."""
    line = run("journalctl", "-u", unit, "--grep", "^Finished ", "-n", "1", "-o", "short-unix", "--no-pager", "-q", timeout=8)
    m = re.match(r"^(\d+)", line)
    return int(m.group(1)) if m else None


def last_words(unit):
    """The last line THIS run printed (never an earlier run's), else how systemd says it ended."""
    p = dict(l.split("=", 1) for l in run("systemctl", "show", unit, "-p", "InvocationID,Result,ExecMainStatus").splitlines() if "=" in l)
    lines = []
    if re.fullmatch(r"[0-9a-f]{32}", p.get("InvocationID", "")):
        lines = run("journalctl", f"_SYSTEMD_UNIT={unit}", "_SYSTEMD_INVOCATION_ID=" + p["InvocationID"], "-n", "5", "-o", "cat", "--no-pager", "-q", timeout=8).splitlines()
    said = next((l for l in reversed(lines) if l.strip()), "")
    return redact(said) or f"nothing (result: {p.get('Result') or 'not known'}, code {p.get('ExecMainStatus') or '?'})"


def redact(line):
    line = re.sub(r"[^\s@<>\"']+@[^\s@<>\"']+", "[address]", line)
    line = re.sub(r"(?i)\b(bearer|basic)\s+\S+", r"\1 [hidden]", line)
    line = re.sub(r"(?i)((?:key|token|secret|password|passwd|pwd)[\"']?\s*[=:]\s*[\"']?)[^\s\"',&}]+", r"\1[hidden]", line)
    line = re.sub(r"://[^\s/@]+@", "://[hidden]@", line)
    line = re.sub(r"[A-Za-z0-9_+/=-]{28,}", "[hidden]", line)
    line = re.sub(r"\+?\d[\d .-]{8,}\d", "[number]", line)
    return re.sub(r"\s+", " ", line).strip()[:300]


# ── The decision (pure: tests drive it) ───────────────────────────────────────────────────────────────

def failures_needed(gap_s):
    return 1 if gap_s >= 13 * HOUR else 2 if gap_s >= 6 * HOUR else 3


def decide(state, seen, now):
    """
    `seen`: {unit: (gap_s, status, ended)}. Returns the units to report and updates `state` in place:
    state['failing'][unit] = {since, runs: [ended…]}, state['mailed'][unit] = unix time.
    """
    failing, mailed = state.setdefault("failing", {}), state.setdefault("mailed", {})
    for unit in list(failing):
        if unit not in seen:  # its timer is gone or disabled
            del failing[unit]
    due = []
    for unit, (gap, status, ended) in sorted(seen.items()):
        if status == "ok":
            failing.pop(unit, None)
            continue
        if status == "off":  # a REQUIRED job without an active timer; `ended` is 0
            f = failing.setdefault(unit, {"since": now, "runs": []})
            if now - f["since"] >= SETTLE_S and now - mailed.get(unit, 0) >= COOLDOWN_S:
                due.append(unit)
            continue
        if status not in ("failed", "stuck"):
            continue  # running now, or not readable: keep what we know
        f = failing.setdefault(unit, {"since": now, "runs": []})
        if status == "failed" and ended not in f["runs"]:  # a stuck run is counted once, when it ends
            f["runs"] = (f["runs"] + [ended])[-200:]
        sent = mailed.get(unit, 0)
        enough = status == "stuck" or (len(f["runs"]) >= failures_needed(gap) and now - f["since"] >= SETTLE_S)
        # A failure is said once (`ended > sent`); a stuck run is the same run every day, so only the cooldown holds it.
        if enough and now - sent >= COOLDOWN_S and (ended > sent or status == "stuck"):
            due.append(unit)
    return due


# ── The email ─────────────────────────────────────────────────────────────────────────────────────────

def short(unit):
    return re.sub(r"^(?:eno-cron-|eno-)", "", unit[: -len(".service")])


def when(ts):
    return datetime.fromtimestamp(ts, ICT).strftime("%a %d %b, %H:%M")


def streak(r):
    """How often in a row. A job that runs more often than this script looks is not counted run by run."""
    return "" if r["runs"] < 2 else f", {r['runs']} times in a row" if r["gap"] >= 1200 else ", again and again"


def compose(reports):
    """`reports`: [{unit, gap, stuck, ended, runs, good, words}] → (subject, text)."""
    names = [short(r["unit"]) for r in reports]
    subject = f"Server job failed: {names[0]}" if len(names) == 1 else f"{len(names)} server jobs failed: {', '.join(names)}"
    out = ["A scheduled job on the eno.vn server failed and has not recovered by itself." if len(names) == 1
           else "These scheduled jobs on the eno.vn server failed and have not recovered by themselves.", ""]
    for r in reports:
        if r.get("off"):
            out += [short(r["unit"]), "  Switched off: its timer is not active, so it does not run at all", ""]
            continue
        out += [short(r["unit"]), f"  Stuck: running since {when(r['ended'])} (Vietnam time)" if r.get("stuck")
                else f"  Failed: {when(r['ended'])} (Vietnam time)" + streak(r)]
        out.append(f"  Last worked: {when(r['good'])}" if r["good"] else "  Last worked: not known")
        if r["words"]:
            out.append(f"  The server said: {r['words']}")
        out.append("")
    out += ["What to do: paste this to Claude:", f"  The {' and '.join(names)} job{'s' if len(names) > 1 else ''} on the eno.vn server failed. Find out why and fix it.", "",
            "You get at most one email a day about each job while it keeps failing."]
    return subject[:180], "\n".join(out) + "\n"


docker_answers = True


def setting(name):
    """From the running app (what it really uses), else from its env file (the app, or docker, may be what is down)."""
    global docker_answers
    if docker_answers:
        value = run("docker", "exec", CONTAINER, "printenv", name, timeout=10).strip()
        if value:
            return value
        docker_answers = bool(run("docker", "exec", CONTAINER, "printenv", "PATH", timeout=10))
    try:
        with open(ENV_FILE, encoding="utf-8") as f:
            for line in f:
                if line.startswith(name + "="):
                    return line.split("=", 1)[1].strip().strip("\"'")
    except OSError:
        pass
    return ""


def send_smtp(subject, text):
    host, user, password = setting("MAIL_SMTP_HOST"), setting("MAIL_SMTP_USER"), setting("MAIL_SMTP_PASS")
    port = int(setting("MAIL_SMTP_PORT") or 465)
    if not (host and user and password):
        raise RuntimeError("no mail server settings")
    m = EmailMessage()
    m["From"], m["To"], m["Subject"] = f"eno.vn server <{user}>", TO, subject
    m["Auto-Submitted"] = "auto-generated"
    m.set_content(text)
    tls = ssl.create_default_context()
    if port == 465:
        server = smtplib.SMTP_SSL(host, port, timeout=30, context=tls)
    else:
        server = smtplib.SMTP(host, port, timeout=30)
    with server:
        if port != 465:
            server.starttls(context=tls)
        server.login(user, password)
        server.send_message(m)


def send_resend(subject, text):
    key = setting("RESEND_API_KEY")
    if not key:
        raise RuntimeError("no Resend key")
    body = json.dumps({"from": "eno.vn server <no-reply@eno.vn>", "to": [TO], "subject": subject, "text": text}).encode()
    # Its edge refuses urllib's own User-Agent.
    req = urllib.request.Request("https://api.resend.com/emails", data=body, method="POST", headers={
        "Authorization": f"Bearer {key}", "Content-Type": "application/json", "User-Agent": "eno-job-watch/1"})
    with urllib.request.urlopen(req, timeout=30) as res:
        if res.status >= 300:
            raise RuntimeError(f"HTTP {res.status}")


def send(subject, text, ways=None):
    """The name of the way that worked, or None. Errors are named by type only: a message could carry a credential."""
    for name, way in ways or (("mail server", send_smtp), ("Resend", send_resend)):
        try:
            way(subject, text)
            return name
        except Exception as e:
            code = getattr(e, "smtp_code", None) or getattr(e, "code", None)
            print(f"job-watch: {name} did not take the email: {type(e).__name__}{f' {code}' if code else ''}")
    return None


# ── One scan ──────────────────────────────────────────────────────────────────────────────────────────

def load(path):
    try:
        with open(path, encoding="utf-8") as f:
            s = json.load(f)
        return s if isinstance(s, dict) else {}
    except (OSError, ValueError):
        return {}


def save(path, state):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".new", "w", encoding="utf-8") as f:
        json.dump(state, f)
    os.replace(path + ".new", path)


def scan(now, dry=False):
    state = load(STATE)
    jobs = timers()
    if not jobs:
        raise RuntimeError("systemd lists no watched job")
    states = unit_states(list(jobs), now)
    seen = {unit: (gap, *states[unit]) for unit, gap in jobs.items()}
    seen.update({unit: (24 * HOUR, "off", 0) for unit in REQUIRED if unit not in seen})
    due = decide(state, seen, now)
    print(f"job-watch: {len(seen)} jobs, {len(state['failing'])} failing, {len(due)} to report" + (f": {', '.join(map(short, due))}" if due else ""))
    ok = True
    if due:
        # ⛔ THE EMAIL MATTERS MORE THAN ITS DETAILS: many jobs down at once, on a box that answers slowly, must not use up
        # the unit's 300 s before anything is sent. Past a minute, the rest go out without them.
        until = time.monotonic() + DETAILS_S
        more = lambda ask, u: ask(u) if time.monotonic() < until else None
        subject, text = compose([{
            "unit": u, "gap": seen[u][0], "off": seen[u][1] == "off", "stuck": seen[u][1] == "stuck", "ended": seen[u][2], "runs": len(state["failing"][u]["runs"]), "good": more(last_good, u), "words": more(last_words, u),
        } for u in due])
        if dry:
            print(subject + "\n\n" + text)
            return 0
        way = send(subject, text)
        if way:
            print(f"job-watch: emailed through {way}")
            for u in due:
                state["mailed"][u] = now
        ok = bool(way)
    if not dry:
        save(STATE, state)
    return 0 if ok else 1


def main(argv):
    if "--test" in argv:  # --test [resend]: one test email, through both ways in turn or Resend alone
        ways = (("Resend", send_resend),) if "resend" in argv else None
        way = send("Test: alerts for failed server jobs are on",
                   "This is a test. From now on you get an email here when a scheduled job on the eno.vn server fails and does not\nrecover by itself. Nothing to do.\n", ways)
        print(f"job-watch: test email sent through {way}" if way else "job-watch: the test email could not be sent")
        return 0 if way else 1
    return scan(int(time.time()), dry="--dry-run" in argv)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
