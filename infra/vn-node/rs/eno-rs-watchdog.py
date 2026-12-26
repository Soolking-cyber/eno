#!/usr/bin/env python3
"""
eno · is the Rust service that visitors are sent to still well? If not, everything goes back to Next.

Run every minute by eno-rs-watchdog.timer, from the checkout. While no group is on it reads one line of a file and ends. Otherwise it
asks the container that nginx uses for /readyz. After LOOKS bad answers in a row, about 40 seconds, it runs `eno-route.sh all-off` and
emails support@eno.vn through eno-job-watch's own mail code. The email goes out as soon as it is known who answers; the edge purge is a
call of its own after that. An `off` that was not seen to work leaves the map that nginx may still run in LOADED, and that one counts
then. Before it is tried again nginx is asked who answers: if it is Next, there is nothing left to do. Once in ten minutes at most.

⛔ IT NEVER SWITCHES ANYTHING ON. A person does, once the reason is known.
⛔ IT MUST NOT MAKE AN OUTAGE WORSE. /readyz fails with the database too, and then the edge's stored pages are what visitors still get. So
only the addresses Rust had are purged and not everything, and while Next does not answer either, it changes nothing.
"""
import http.client
import importlib.util
import json
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
MAP = os.environ.get("ENO_ROUTE_MAP", "/etc/nginx/conf.d/eno-rs-map.conf")
LOADED = os.path.join(os.environ.get("ENO_ROUTE_RUN_DIR", "/run/eno-route"), "map-still-loaded")
THROUGH = os.environ.get("ENO_ROUTE_THROUGH", "http://127.0.0.1:8181").removeprefix("http://")
ROUTE = os.environ.get("ENO_ROUTE_SCRIPT", os.path.join(HERE, "eno-route.sh"))
JOB_WATCH = (os.environ.get("ENO_JOB_WATCH", "/opt/eno/bin/eno-job-watch.py"), os.path.join(HERE, "../job-watch/eno-job-watch.py"))
STATE = os.environ.get("ENO_RS_WATCHDOG_STATE", "/run/eno-rs-watchdog/state.json")
NEXT = 3001
LOOKS = 4
PAUSE_S = float(os.environ.get("ENO_RS_WATCHDOG_PAUSE", "10"))
LIMIT_S = 5
RETRY_S = 600    # an all-off that did not get through, or a purge
MAIL_S = 3600    # while all-off keeps failing: one email an hour
PURGES = 6


def record():
    """(port, groups that are on) from the map nginx runs; (None, "") when there is no map."""
    for path in LOADED, MAP:
        try:
            with open(path, encoding="utf-8") as f:
                lines = f.read().splitlines()
            break
        except FileNotFoundError:
            pass
    else:
        return None, ""
    m = re.fullmatch(r"# eno-route port=(\d+) on=([a-z0-9,-]*)", lines[1] if len(lines) > 1 else "")
    if not m:
        raise RuntimeError(f"{path} does not say what is on")
    return int(m[1]), m[2]


def trouble(port):
    """What is wrong with the container, or None."""
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=LIMIT_S)
    try:
        c.request("GET", "/readyz")
        r = c.getresponse()
        body = r.read(500).decode("utf-8", "replace")
        return None if r.status == 200 else f"it answers {r.status}: {body}"
    except (OSError, http.client.HTTPException) as e:
        return f"no answer ({type(e).__name__})"
    finally:
        c.close()


def who_answers():
    """nginx's own word for one address of each group that was Rust's: "next" if all are, "stand-in" (Next, after Rust did not listen) or
    None. After an `off` that was not proved one group may be Next's and another still Rust's."""
    paths = {}
    try:
        with open(LOADED if os.path.exists(LOADED) else MAP, encoding="utf-8") as f:
            for p in map(str.split, f):
                if p[:2] == ["#", "route"]:
                    paths[p[2]] = paths.get(p[2]) or (p[3] if "GET" in p[4:] else None)
    except OSError:
        return None
    all_of_them = "next" if paths else None
    for path in paths.values():
        said = who_answers_at(path) if path else None
        if not said:
            return None
        if said == "stand-in":
            all_of_them = said
    return all_of_them


def who_answers_at(path):
    """As a stranger, whom both refuse before a route runs."""
    c = http.client.HTTPConnection(THROUGH, timeout=40)   # longer than Rust's and Next's limit together
    try:
        c.request("GET", re.sub(r"\{[a-z_]+\}", "probe", path), headers={"Host": "eno.vn", "X-Eno-Probe": "1", "Origin": "https://probe.invalid"})
        servers = (c.getresponse().getheader("X-Eno-Served") or "").split(", ")
    except (OSError, http.client.HTTPException):
        return None
    finally:
        c.close()
    if servers[-1] != f"127.0.0.1:{NEXT}":
        return None
    return "next" if len(servers) == 1 else "stand-in"


def next_answers():
    c = http.client.HTTPConnection("127.0.0.1", NEXT, timeout=LIMIT_S)
    try:
        c.request("GET", "/api/v1/status", headers={"Host": "eno.vn"})
        return c.getresponse().status < 500
    except (OSError, http.client.HTTPException):
        return False
    finally:
        c.close()


def load():
    try:
        with open(STATE, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def save(state):
    try:
        os.makedirs(os.path.dirname(STATE), exist_ok=True)
        with open(STATE + ".new", "w", encoding="utf-8") as f:
            json.dump(state, f)
        os.replace(STATE + ".new", STATE)
    except OSError as e:   # the email matters more
        print(f"rs-watchdog: {STATE}: {type(e).__name__}")


def send(subject, text):
    for path in JOB_WATCH:
        try:
            spec = importlib.util.spec_from_file_location("eno_job_watch", path)
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            return mod.send(subject, text)
        except Exception as e:
            print(f"rs-watchdog: {path}: {type(e).__name__}")
    return None


def deliver(state):
    """Sends what is waiting. What cannot be sent waits for the next run."""
    if not state.get("mail"):
        return True
    way = send(*state["mail"])
    print(f"rs-watchdog: emailed through {way}" if way else "rs-watchdog: ⛔ THE EMAIL COULD NOT BE SENT YET")
    if way:
        state["mail"] = None
    save(state)
    return bool(way)


def route(what, limit):
    """The exit code of eno-route.sh, or None. `mapped`: no purge of everything, and none at all by all-off itself."""
    try:
        return subprocess.run(["bash", ROUTE, what], stdin=subprocess.DEVNULL, timeout=limit, env={**os.environ, "ENO_ROUTE_PURGE": "mapped"}).returncode
    except subprocess.TimeoutExpired:
        return None


def purge(state):
    """What all-off left to do at the edge. Nobody is told: Cloudflare forgets those answers by itself, only later."""
    now = time.time()
    if state.get("purges") and now - state.get("purged", 0) >= RETRY_S:
        done = route("purge", 500) == 0
        state.update(purges=0 if done else state["purges"] - 1, purged=now)
        save(state)


def finish(state, sent):
    purge(state)
    return 0 if sent else 1


def main():
    state = load()
    sent = deliver(state)
    for look in range(LOOKS):
        if look:
            time.sleep(PAUSE_S)
        # Every time: a release or a person may have changed it meanwhile.
        port, on = record()
        wrong = trouble(port) if on else None
        if not wrong:
            if state.pop("failed", None):   # a person mended it, or switched it off
                state.pop("mailed", None)
                save(state)
            return finish(state, sent)
        print(f"rs-watchdog: 127.0.0.1:{port}, look {look + 1} of {LOOKS}: {wrong}", flush=True)
        if state.get("failed"):
            break
    if state.get("failed") or os.path.exists(LOADED):
        who = who_answers()
        if who == "next":
            print("rs-watchdog: Next answers, so the last all-off did get through")
            if os.path.exists(LOADED):
                os.remove(LOADED)
            state.pop("failed", None)
            state.pop("mailed", None)
            save(state)
            return finish(state, sent)
        if time.time() - state.get("tried", 0) < RETRY_S:
            return 0 if who and sent else 1
    if not next_answers():
        time.sleep(PAUSE_S)
        if not next_answers():
            print("rs-watchdog: Next does not answer either, so nothing is switched")
            return 1   # eno-job-watch reports a unit that keeps failing
        port, still = record()
        # Somebody was quicker, or the whole server had stalled for a moment.
        if not still or not trouble(port):
            return finish(state, sent)
    state["tried"] = time.time()
    code = route("all-off", 300)
    if code not in (0, 3, 4):
        time.sleep(PAUSE_S)   # it also says 1 when Next was being replaced at that moment
        if who_answers() == "next":
            code = 0
            if os.path.exists(LOADED):
                os.remove(LOADED)
    off = code in (0, 3)
    now = time.time()
    if off:
        state.pop("failed", None)
        state.pop("mailed", None)
    else:
        state["failed"] = now
    state.update(purges=PURGES, purged=0)
    tell = off or now - state.get("mailed", 0) >= MAIL_S
    if tell:
        if not off:
            state["mailed"] = now
        state["mail"] = letter(code, on, wrong)
    save(state)
    told = deliver(state)
    purge(state)
    return 0 if told and (off or code == 4) else 1


def letter(code, on, wrong):
    lines = [f"The Rust service on the eno.vn server failed its health check: {wrong}", "", f"It was answering for: {on}", ""]
    if code in (0, 3):
        subject = "Rust service failed, everything is back on Next"
        lines += ["All of it is answered by Next again. The site works. Nothing goes back to Rust by itself.",
                  "For a short time Cloudflare may still hold answers of before; they are being removed now."]
        advice = "The Rust service on the eno.vn server failed and was switched off (docker logs eno-rs-a and eno-rs-b, journalctl -u eno-rs-watchdog). Find out why."
    elif code == 4:
        subject = "Rust service failed and was stopped, nginx needs a hand"
        lines += ["Next answers all reading again. nginx could not load its configuration (a full disk, or a mistake in one of its files), so the Rust service was stopped instead.",
                  "If one of those addresses saves something, saving fails until nginx has loaded it. It is tried again every ten minutes."]
        advice = "Run `eno-route.sh all-off` on the eno.vn server, read what nginx says (journalctl -u eno-rs-watchdog), mend that and run it again. Do not start eno-rs-a or eno-rs-b before."
    else:
        subject = "Rust service failed and COULD NOT BE SWITCHED OFF"
        lines += [f"`eno-route.sh all-off` ended with code {code}. nginx may still send those addresses to Rust: visitors may get errors there. It is tried again every ten minutes."]
        advice = "Run eno-route.sh all-off on the eno.vn server now and read what it says (journalctl -u eno-rs-watchdog)."
    return [subject, "\n".join([*lines, "", "What to do: paste this to Claude:", f"  {advice}"]) + "\n"]


if __name__ == "__main__":
    sys.exit(main())
