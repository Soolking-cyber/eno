#!/usr/bin/env python3
"""
What eno-rs-deploy.sh needs to know from GitHub, read WITHOUT a login: the repository and the image are public, so there is no secret here.

  eno-rs-image.py ci <commit>              exit 0 only if ci.yml and rust.yml are both finished and green for a push of it to main
  eno-rs-image.py evidence <commit> <dir>  writes <dir>/manifest and <dir>/bundle.jsonl for `gh attestation verify`, prints the digest

Whatever cannot be read, or is not what it should be, ends with exit 1 and the reason. Nothing here says that an image is good: that is
for `gh attestation verify`, with these two files. GitHub allows 60 reads an hour without a login; a deploy uses 3.
"""
import hashlib
import importlib.util
import json
import re
import subprocess
import sys
import time
from pathlib import Path

API = "https://api.github.com/repos/Soolking-cyber/eno"
IMAGE = "soolking-cyber/eno-rs"
MANIFESTS = ", ".join([
    "application/vnd.oci.image.index.v1+json", "application/vnd.oci.image.manifest.v1+json",
    "application/vnd.docker.distribution.manifest.list.v2+json", "application/vnd.docker.distribution.manifest.v2+json",
])
TRIES = 3


class Refused(Exception):
    pass


def read(what, url, *headers):
    """The bytes of a 200. One lost answer is asked for again."""
    args = ["curl", "-sS", "--max-time", "20", "--max-filesize", "20000000", "-A", "eno-deploy", "-w", "\n%{http_code}"]
    for header in headers:
        args += ["-H", header]
    code = "no answer"
    for attempt in range(TRIES):
        if attempt:
            time.sleep(2)
        try:
            r = subprocess.run([*args, url], capture_output=True, timeout=30)
        except (OSError, subprocess.TimeoutExpired):
            continue
        body, _, status = r.stdout.rpartition(b"\n")
        if r.returncode == 0:
            code = f"HTTP {status.decode(errors='replace')}"
            if status == b"200":
                return body
            if status in (b"401", b"403", b"404", b"429"):
                break
    raise Refused(f"cannot read {what} ({code})")


def ci(sha):
    """The same reading and the same judgement as eno-deploy.sh's, for both workflows."""
    spec = importlib.util.spec_from_file_location("gate", Path(__file__).resolve().parents[1] / "deploy-gate/eno-deploy-ci.py")
    gate = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gate)
    for workflow in ("ci.yml", "rust.yml"):
        gate.WORKFLOW = workflow
        for attempt in range(TRIES):
            if attempt:
                time.sleep(2)
            verdict, detail = gate.judge(*gate.fetch(sha), sha)
            if verdict != "unreadable":
                break
        if verdict != "green":
            raise Refused(f"{workflow} is not green for {sha}: {verdict} ({detail})")
        print(f"  [ok] {workflow} is green")


def evidence(sha, folder):
    token = json.loads(read("the registry's token", f"https://ghcr.io/token?scope=repository:{IMAGE}:pull"))["token"]
    def manifest(reference):
        return read(f"the manifest {reference}", f"https://ghcr.io/v2/{IMAGE}/manifests/{reference}", f"Authorization: Bearer {token}", f"Accept: {MANIFESTS}")
    # The tag only says which digest to ask about. Everything from here on, the pull too, is by that digest.
    digest = "sha256:" + hashlib.sha256(manifest(f"sha-{sha}")).hexdigest()
    body = manifest(digest)
    if "sha256:" + hashlib.sha256(body).hexdigest() != digest:
        raise Refused(f"the registry's manifest is not {digest}")
    answer = json.loads(read(f"the attestation of {digest}", f"{API}/attestations/{digest}", "Accept: application/vnd.github+json"))
    bundles = [a["bundle"] for a in answer["attestations"]]
    if not bundles or not all(isinstance(b, dict) and b for b in bundles):
        raise Refused(f"GitHub has no attestation for {digest}")
    (folder / "manifest").write_bytes(body)
    (folder / "bundle.jsonl").write_text("".join(json.dumps(b) + "\n" for b in bundles), encoding="utf-8")
    print(digest)


def main(args):
    if len(args) < 2 or not re.fullmatch(r"[0-9a-f]{40}", args[1]):
        raise Refused("usage: ci <commit> | evidence <commit> <dir>")
    if args[0] == "ci" and len(args) == 2:
        ci(args[1])
    elif args[0] == "evidence" and len(args) == 3:
        evidence(args[1], Path(args[2]))
    else:
        raise Refused("usage: ci <commit> | evidence <commit> <dir>")


try:
    main(sys.argv[1:])
except Refused as error:
    sys.exit(f"  [XX] {error}")
except (ValueError, KeyError, TypeError, AttributeError, OSError) as error:
    sys.exit(f"  [XX] an answer of GitHub is not what it should be ({type(error).__name__})")
