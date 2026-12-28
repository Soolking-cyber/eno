#!/usr/bin/env bash
# Runs a built image the way the server does (read-only, no capabilities, no extra rights) and checks what the deploy relies on.
#   bash rust/image-smoke.sh <image> <commit>
set -euo pipefail
IMAGE=${1:?image} SHA=${2:?commit}
NAME=eno-rs-smoke-$$
trap 'docker rm -f "$NAME" >/dev/null 2>&1 || true' EXIT
fail(){ echo "smoke: $*" >&2; docker logs "$NAME" >&2 || true; exit 1; }

[ "$(docker image inspect --format '{{.Config.User}}' "$IMAGE")" = 65532:65532 ] || fail "the image does not run as 65532"
[ "$(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$IMAGE")" = "$SHA" ] || fail "the revision label is not $SHA"

docker run -d --name "$NAME" --read-only --cap-drop ALL --security-opt no-new-privileges --memory 1g \
  -e EDGE_SECRET=smoke -e NEXT_PUBLIC_APP_REVIEW_GATES= -p 127.0.0.1::8080 "$IMAGE" >/dev/null
PORT=$(docker port "$NAME" 8080/tcp | sed 's/.*://')
health=
for _ in $(seq 1 30); do
  health=$(docker inspect --format '{{.State.Health.Status}}' "$NAME")
  [ "$health" = healthy ] && break
  sleep 1
done
[ "$health" = healthy ] || fail "the image's own health check says ${health:-nothing}"
[ "$(curl -fsS -m 5 "http://127.0.0.1:$PORT/readyz")" = "{\"ok\":true,\"sha\":\"$SHA\",\"failing\":[]}" ] || fail "/readyz does not name $SHA"
[ "$(curl -fsS -m 5 -H 'x-eno-edge: smoke' "http://127.0.0.1:$PORT/api/rs/healthz")" = '{"ok":true}' ] || fail "/api/rs/healthz is not the plain answer"
[ "$(curl -sS -m 5 -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/api/rs/healthz")" = 403 ] || fail "it answers without the edge secret"
# One drawing through the photo process, by hand and with what the server gives it: the library loads and the sandbox holds in this image.
job='{"most_pixels":100,"fail_on":"Warning","task":{"Draw":{"turn":false,"cut":null,"resize":null,"on_white":false,"grey":false,"drop_alpha":false,"density":72,"to":{"Webp":80}}}}'
svg='<svg xmlns="http://www.w3.org/2000/svg" width="9" height="7"><path d="M1 1h5v5z"/></svg>'
# The length of the job in front: below 256, so its other three bytes are zero.
photo=$({ printf "\\x$(printf %x ${#job})\\0\\0\\0"; printf '%s%s' "$job" "$svg"; } | docker exec -i -e VIPS_DISC_THRESHOLD=4g -e MALLOC_ARENA_MAX=1 "$NAME" /eno-photo | tr -d '\0' || true)
[[ $photo == *'{"Drawn":{"width":9,"height":7,"channels":4}}RIFF'*WEBP* ]] || fail "the photo process does not draw: ${photo:-nothing}"
# A start that succeeds would run on, so it is cut off after 20 seconds, and the reason must be the secret.
refusal=$(timeout 20 docker run --rm -e NEXT_PUBLIC_APP_REVIEW_GATES= "$IMAGE" 2>&1 || true)
[[ $refusal == *'EDGE_SECRET is not set'* ]] || fail "it does not refuse to start without EDGE_SECRET"
docker stop -t 30 "$NAME" >/dev/null
[ "$(docker inspect --format '{{.State.ExitCode}}' "$NAME")" = 0 ] || fail "it did not stop cleanly on SIGTERM"
echo "smoke: ok ($(docker image inspect --format '{{.Size}}' "$IMAGE") bytes)"
