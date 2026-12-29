#!/usr/bin/env python3
"""Derives the keys the Rust service signs with from the secrets of the site, and writes them into its settings file. Shows no key.

  eno-rs-keys.py --look      says which lines would be written; changes nothing
  eno-rs-keys.py             writes them

Run as root on the server. The service never gets a secret of the site, only these, each good for one purpose. The same bytes as in TypeScript:
src/lib/auth/handoff.ts (handoffPairKey), src/lib/api/oauth.ts (signingKey), src/lib/api/oauth-grant.ts (grantKey). Run it again after one of the
secrets has changed: until then what one side signs the other refuses. The service takes the lines with its next start (eno-rs-deploy.sh --again).
"""
import fcntl
import hmac
import json
import os
import subprocess
import sys

RS_ENV = os.environ.get("ENO_RS_ENV_FILE", "/opt/eno/secrets/eno-rs.env")
LOCK = os.environ.get("ENO_DEPLOY_LOCK", "/var/lock/eno-deploy.lock")
NEXT = os.environ.get("ENO_NEXT_CONTAINER", "eno-vn-app")
# The line, the site's settings it comes from (the first that is not empty), salt and purpose.
KEYS = (
    ("ENO_RS_HANDOFF_PAIR_KEY", ("IDENTITY_HASH_PEPPER", "SUPABASE_SECRET_KEY"), "eno-handoff-v1", "pair-code"),
    ("ENO_RS_ACCESS_TOKEN_KEY", ("SUPABASE_SECRET_KEY", "CRON_SECRET"), "eno-oauth-v1", "partner-api-access-token"),
    ("ENO_RS_GRANT_KEY", ("SUPABASE_SECRET_KEY", "CRON_SECRET"), "eno-oauth-v1", "authorization-grant"),
)


def derive(secret, salt, purpose):
    """HKDF with SHA-256, 32 bytes, in hex: one block of it is enough."""
    key = hmac.digest(salt.encode(), secret.encode(), "sha256")
    return hmac.digest(key, purpose.encode() + b"\x01", "sha256").hex()


def lines(site):
    found = {}
    for name, sources, salt, purpose in KEYS:
        secret = next((site[s] for s in sources if site.get(s)), None)
        if secret is None:
            sys.exit(f"[XX] the site has none of {', '.join(sources)}: nothing was changed")
        found[name] = derive(secret, salt, purpose)
    return found


def site_settings():
    """What the running container of the site has, not what a file says."""
    asked = subprocess.run(["docker", "inspect", "--format", "{{json .Config.Env}}", NEXT], capture_output=True, text=True)
    if asked.returncode != 0:
        sys.exit(f"[XX] docker does not show the container {NEXT}: nothing was changed")
    return dict(line.split("=", 1) for line in json.loads(asked.stdout) if "=" in line)


def main():
    if sys.argv[1:] not in ([], ["--look"]):
        sys.exit(__doc__)
    look = sys.argv[1:] == ["--look"]
    lock = open(LOCK, "a")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        sys.exit("[XX] a deploy is running: nothing was changed, try again later")
    wanted = lines(site_settings())
    with open(RS_ENV, encoding="utf-8") as file:
        old = file.read()
    if old and not old.endswith("\n"):
        sys.exit(f"[XX] {RS_ENV} does not end with a line break: nothing was changed")
    kept = [line for line in old.splitlines() if line.split("=", 1)[0] not in wanted]
    before = dict(line.split("=", 1) for line in old.splitlines() if line.split("=", 1)[0] in wanted and "=" in line)
    for name, key in wanted.items():
        print(f"{name}: {'as it is' if before.get(name) == key else 'new' if name not in before else 'changes'}")
    if look or before == wanted:
        print("[ok] nothing was changed")
        return
    new = RS_ENV + ".keys"
    handle = os.open(new, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(handle, "w", encoding="utf-8") as file:
        os.fchmod(file.fileno(), 0o600)
        file.write("".join(line + "\n" for line in kept + [f"{name}={key}" for name, key in wanted.items()]))
        file.flush()
        os.fsync(file.fileno())
    os.replace(new, RS_ENV)
    print(f"[ok] written to {RS_ENV}. The running service was not touched: eno-rs-deploy.sh --again")


if __name__ == "__main__":
    main()
