#!/usr/bin/env python3
"""
eno · may this commit be deployed? Exit 0 only when the CI run of a push to main is finished and successful for exactly this
commit; 1 = no; 2 = not known yet at the last look (still running, not there yet, one lost answer), which is not a yes either.
Called by eno-deploy.sh, step 2c.

  eno-deploy-ci.py --sha=<full sha> [--polls=N]      one look a minute, N looks at most

The repository is public, so GitHub is read WITHOUT a login: there is no secret here. That allows 60 reads an hour for this
server's address; one deploy uses 18 at most, twice that while Rust answers something. "Could not read" is never "green".

WHILE eno-route.sh HAS A GROUP ON, the Rust service has to fit this commit too, because Rust copies rules of the TypeScript:
  · rust.yml is green for the newest commit, up to this one, that ran it (its `contract` job compares the two)
  · the Rust release that is running holds the last change to rust/contract
With no group on, nothing of this is read or asked.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import time

REPO = "Soolking-cyber/eno"
WORKFLOW = "ci.yml"
POLL_S = float(os.environ.get("ENO_CI_POLL_S", "60"))  # tests shorten it
RUST_LOADED = "/run/eno-route/map-still-loaded"   # the map before an `off` that was not seen to work: nginx may still run it
RUST_MAP = "/etc/nginx/conf.d/eno-rs-map.conf"   # its second line says what is on (rs/eno-route.sh)
RUST_STATE = "/opt/eno/rs/state"                 # the running release (rs/eno-rs-deploy.sh)
MISSING_LOOKS = 3   # a run appears seconds after the push
BAD_LOOKS = 3       # one lost answer is not a verdict


# ⛔ rs/eno-rs-image.py uses fetch(sha) and judge(code, body, sha) too, and sets WORKFLOW for them: read it when they are called.

def fetch(sha, workflow=None):
    """(HTTP code, body). Code 0 = no answer. Without a sha: the newest runs."""
    url = (f"https://api.github.com/repos/{REPO}/actions/workflows/{workflow or WORKFLOW}/runs?"
           + (f"head_sha={sha}&" if sha else "") + f"branch=main&event=push&per_page={20 if sha else 50}")
    try:
        r = subprocess.run(["curl", "-sS", "--max-time", "20", "-A", "eno-deploy", "-H", "Accept: application/vnd.github+json",
                            "-w", "\n%{http_code}", url], capture_output=True, encoding="utf-8", errors="replace", timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return 0, ""
    body, _, code = r.stdout.rpartition("\n")
    return (int(code) if r.returncode == 0 and code.isdigit() else 0), body


def judge(code, body, sha, workflow=None):
    """→ (green | red | pending | missing | limited | unreadable, detail)"""
    if code in (403, 429):
        return "limited", f"HTTP {code}"
    if code != 200:
        return "unreadable", f"HTTP {code}" if code else "no answer"
    try:
        runs = json.loads(body)["workflow_runs"]
        # GitHub filtered already; the answer is checked again, because it is what opens the gate.
        mine = [r for r in runs if (in_history(r["head_sha"], sha) if workflow else r["head_sha"] == sha) and r["head_branch"] == "main" and r["event"] == "push"
                and r["path"].split("@")[0].endswith("/" + (workflow or WORKFLOW))]
        if not mine:
            return "missing", "no run"
        last = max(mine, key=lambda r: r["run_number"])
        status, conclusion, url = last["status"], last["conclusion"], str(last["html_url"])
    except (ValueError, KeyError, TypeError, AttributeError) as e:
        return "unreadable", f"unexpected answer ({type(e).__name__})"
    if status != "completed":
        return "pending", f"{status}, {url}"
    return ("green" if conclusion == "success" else "red"), f"{conclusion}, {url}"


WHAT_TO_DO = {
    "red": "Fix it and push, or re-run the failed job on that page if it was a passing fault. Then deploy again.",
    "pending": "CI is still running. Wait for it, then deploy again.",
    "missing": "GitHub has no CI run for a push of this commit to main. Push it, or deploy the newest commit of main.",
    "limited": "GitHub's hourly limit for reads without a login is used up. Deploy again within the hour.",
    "unreadable": "GitHub could not be read, so CI is not known to be green. Check githubstatus.com and this server's network, then deploy again.",
}


# ── The Rust service ──────────────────────────────────────────────────────────────────────────────────

def git(*argv):
    """(exit code, stdout), in the checkout that is deployed: eno-deploy.sh's own folder at this point."""
    try:
        r = subprocess.run(["git", *argv], capture_output=True, encoding="utf-8", errors="replace", timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return None, ""
    return r.returncode, r.stdout.strip()


def in_history(old, new):
    return bool(re.fullmatch(r"[0-9a-f]{40}", str(old))) and git("merge-base", "--is-ancestor", old, new)[0] == 0


def rust_groups():
    """The groups that are on here; "" = none, None = the map does not say."""
    for path in RUST_LOADED, RUST_MAP:
        try:
            with open(path, encoding="utf-8") as f:
                lines = f.read().splitlines()
            break
        except FileNotFoundError:
            continue
        except (OSError, ValueError):
            return None
    else:
        return ""
    m = re.fullmatch(r"# eno-route port=\d+ on=([a-z0-9,-]*)", lines[1] if len(lines) > 1 else "")
    return m and m[1]


def rust_release():
    """The commit of the running Rust release, or None."""
    try:
        with open(RUST_STATE, encoding="utf-8") as f:
            return next((p[2] for p in map(str.split, f) if len(p) == 4 and p[0] == "active"), None)
    except (OSError, ValueError):
        return None


def without_flag(sha, on):
    """Those of these groups for which rust/routes.toml of this commit does not say `on = true`; None = it cannot be read."""
    try:
        import tomllib
        code, text = git("show", f"{sha}:rust/routes.toml")
        groups = {g["name"]: g for g in tomllib.loads(text)["group"]} if code == 0 else None
        # As eno-route-map.py: under /api/rs/ Rust is alone, so there is nothing to differ from.
        return groups and [n for n in on.split(",") if n not in groups or (groups[n]["on"] is not True and not all(p.startswith("/api/rs/") for p in groups[n]["paths"]))]
    except (ImportError, ValueError, KeyError, TypeError, AttributeError):
        return None


def judge_rust(sha):
    """→ (verdict as in judge, detail, what to do) for the Rust service that answers here beside this commit."""
    rs = "bash /opt/eno/app/infra/vn-node/rs"
    on = rust_groups()
    if on == "":   # switched off meanwhile
        return "green", "nothing is on any more", ""
    if on is None:
        return "red", f"{RUST_MAP} does not say what Rust answers", f"Switch it off ({rs}/eno-route.sh all-off), then deploy again."
    off = " and ".join(f"{rs}/eno-route.sh off {g}" for g in on.split(","))
    bare = without_flag(sha, on)
    if bare is None:
        return "red", "rust/routes.toml of this commit cannot be read", f"Look at the checkout, or send Rust's part back to Next: {off}"
    if bare:
        return "red", f"Rust answers {', '.join(bare)} here, but rust/routes.toml of this commit does not say `on = true` for it", (
            "Without that CI only warns when Next's rules and Rust's differ. Set it and push, or send it back to Next: " + " and ".join(f"{rs}/eno-route.sh off {n}" for n in bare))
    code, body = fetch(None, "rust.yml")
    verdict, detail = judge(code, body, sha, "rust.yml")
    if verdict != "green":
        todo = {"red": f"Rust answers {on} here and may not fit this commit. Mend rust.yml and push, then deploy Rust and this again. Or send it back to Next first: {off}",
                "pending": f"rust.yml is still running. Wait for it, or send Rust's part back to Next: {off}",
                "missing": f"GitHub has no run of rust.yml for this commit or one before it. Send Rust's part back to Next: {off}"}
        return verdict, f"rust.yml: {detail}", todo.get(verdict, WHAT_TO_DO.get(verdict))
    changed, last = git("log", "-1", "--format=%H", sha, "--", "rust/contract")
    running = rust_release()
    if changed != 0 or not last:
        return "red", "the last change to rust/contract cannot be read", f"Look at the checkout, or: {off}"
    if not running or not in_history(last, running):
        # The first green run with that change built an image, because it is a change to rust/; a later one may have had nothing to build.
        built = [r for r in json.loads(body)["workflow_runs"] if r["conclusion"] == "success" and in_history(last, r["head_sha"]) and in_history(r["head_sha"], sha)]
        image = min(built, key=lambda r: r["run_number"])["head_sha"] if built else "<a commit whose run of rust.yml is green>"
        return "red", f"the Rust service runs {str(running)[:9]}, which lacks {last[:9]}, the last change to rust/contract", (
            f"Rust answers {on} here by older rules than this commit's. Deploy Rust first: {rs}/eno-rs-deploy.sh --expect={image}   Or send it back to Next: {off}   Then deploy again.")
    return "green", f"{on} on {running[:9]}", ""


def main(argv):
    p = argparse.ArgumentParser()
    p.add_argument("--sha", required=True)
    p.add_argument("--polls", type=int, default=16)
    a = p.parse_args(argv)
    if not re.fullmatch(r"[0-9a-f]{40}", a.sha):
        print(f"CI: not a full commit id: {a.sha!r}")
        return 1
    code, looks = wait(a.sha, a.polls, "CI", lambda: (*judge(*fetch(a.sha), a.sha), None))
    if rust_groups() == "":
        return code
    # One wait for both. When CI said no, one look at Rust all the same: whoever overrides the one must know about the other.
    rust, _ = wait(a.sha, 1 if code else max(1, a.polls - looks + 1), "Rust", lambda: judge_rust(a.sha), last=True)
    return 1 if 1 in (code, rust) else code or rust


def wait(sha, polls, what, look_once, last=False):
    """(exit code, looks taken)"""
    missing = bad = 0
    verdict, detail = "unreadable", "not asked"
    for look in range(polls):
        if look:
            time.sleep(POLL_S)
        verdict, detail, todo = look_once()
        print(f"{what} for {sha[:9]}: {verdict} ({detail})", flush=True)
        if verdict == "green":
            return 0, look + 1
        missing = missing + 1 if verdict == "missing" else 0
        bad = bad + 1 if verdict == "unreadable" else 0
        if verdict in ("red", "limited") or missing >= MISSING_LOOKS or bad >= BAD_LOOKS:
            print(todo or WHAT_TO_DO[verdict])
            return 1, look + 1
    if polls > 1 or last:
        print(todo or WHAT_TO_DO[verdict])
    return 2, polls


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
