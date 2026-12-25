#!/usr/bin/env python3
"""
eno · may this commit be deployed? Exit 0 only when the CI run of a push to main is finished and successful for exactly this
commit; 1 = no; 2 = not known yet at the last look (still running, not there yet, one lost answer), which is not a yes either.
Called by eno-deploy.sh, step 2c.

  eno-deploy-ci.py --sha=<full sha> [--polls=N]      one look a minute, N looks at most

The repository is public, so GitHub is read WITHOUT a login: there is no secret here. That allows 60 reads an hour for this
server's address; one deploy uses 18 at most. "Could not read" is never "green".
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
MISSING_LOOKS = 3   # a run appears seconds after the push
BAD_LOOKS = 3       # one lost answer is not a verdict


def fetch(sha):
    """(HTTP code, body). Code 0 = no answer."""
    url = (f"https://api.github.com/repos/{REPO}/actions/workflows/{WORKFLOW}/runs"
           f"?head_sha={sha}&branch=main&event=push&per_page=20")
    try:
        r = subprocess.run(["curl", "-sS", "--max-time", "20", "-A", "eno-deploy", "-H", "Accept: application/vnd.github+json",
                            "-w", "\n%{http_code}", url], capture_output=True, encoding="utf-8", errors="replace", timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return 0, ""
    body, _, code = r.stdout.rpartition("\n")
    return (int(code) if r.returncode == 0 and code.isdigit() else 0), body


def judge(code, body, sha):
    """→ (green | red | pending | missing | limited | unreadable, detail)"""
    if code in (403, 429):
        return "limited", f"HTTP {code}"
    if code != 200:
        return "unreadable", f"HTTP {code}" if code else "no answer"
    try:
        runs = json.loads(body)["workflow_runs"]
        # GitHub filtered already; the answer is checked again, because it is what opens the gate.
        mine = [r for r in runs if r["head_sha"] == sha and r["head_branch"] == "main" and r["event"] == "push"
                and r["path"].split("@")[0].endswith("/" + WORKFLOW)]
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


def main(argv):
    p = argparse.ArgumentParser()
    p.add_argument("--sha", required=True)
    p.add_argument("--polls", type=int, default=16)
    a = p.parse_args(argv)
    if not re.fullmatch(r"[0-9a-f]{40}", a.sha):
        print(f"CI: not a full commit id: {a.sha!r}")
        return 1
    missing = bad = 0
    verdict, detail = "unreadable", "not asked"
    for look in range(a.polls):
        if look:
            time.sleep(POLL_S)
        verdict, detail = judge(*fetch(a.sha), a.sha)
        print(f"CI for {a.sha[:9]}: {verdict} ({detail})", flush=True)
        if verdict == "green":
            return 0
        missing = missing + 1 if verdict == "missing" else 0
        bad = bad + 1 if verdict == "unreadable" else 0
        if verdict in ("red", "limited") or missing >= MISSING_LOOKS or bad >= BAD_LOOKS:
            print(WHAT_TO_DO[verdict])
            return 1
    if a.polls > 1:
        print(WHAT_TO_DO[verdict])
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
