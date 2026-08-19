#!/usr/bin/env bash
# Builds the Lingarr.Server image locally with podman, ships it to the home
# server over SSH, and recreates the running container via docker compose.
set -euo pipefail

REMOTE_USER="${REMOTE_USER:-matias}"
REMOTE_HOST="${REMOTE_HOST:-192.168.1.137}"
REMOTE_COMPOSE_DIR="${REMOTE_COMPOSE_DIR:-/home/matias/home-server/lingarr}"
REMOTE_SERVICE="${REMOTE_SERVICE:-lingarr}"
REMOTE_CONTAINER="${REMOTE_CONTAINER:-lingarr}"
IMAGE_TAG="${IMAGE_TAG:-home.arpa/lingarrserver:latest}"
PLATFORM="${PLATFORM:-linux/amd64}"
BUILD_CONFIGURATION="${BUILD_CONFIGURATION:-Release}"
HEALTH_PORT="${HEALTH_PORT:-9876}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REMOTE="${REMOTE_USER}@${REMOTE_HOST}"
# The server's docker is snap-confined and can't see /tmp, so the tar has to
# land under the remote user's home directory.
REMOTE_TAR="/home/${REMOTE_USER}/lingarrserver-deploy.tar"
LOCAL_TAR="$(mktemp -t lingarrserver-deploy.tar)"

cleanup() {
    rm -f "$LOCAL_TAR"
    ssh "$REMOTE" "rm -f '$REMOTE_TAR'" || true
}
trap cleanup EXIT

echo "==> Ensuring podman machine is running"
if ! podman info >/dev/null 2>&1; then
    podman machine start
fi

echo "==> Building ${IMAGE_TAG} for ${PLATFORM}"
podman build \
    --platform "$PLATFORM" \
    --build-arg "BUILD_CONFIGURATION=${BUILD_CONFIGURATION}" \
    -t "$IMAGE_TAG" \
    -f "${REPO_ROOT}/Lingarr.Server/Dockerfile" \
    "$REPO_ROOT"

echo "==> Saving image to ${LOCAL_TAR}"
podman save --format docker-archive -o "$LOCAL_TAR" "$IMAGE_TAG"

echo "==> Copying image to ${REMOTE}:${REMOTE_TAR}"
scp "$LOCAL_TAR" "${REMOTE}:${REMOTE_TAR}"

# Capture the currently running image ID so it can be removed once the new
# one is confirmed healthy, instead of a blanket prune that would also touch
# unrelated containers' dangling images on this shared host.
OLD_IMAGE_ID="$(ssh "$REMOTE" "docker inspect --format='{{.Image}}' '$REMOTE_CONTAINER' 2>/dev/null" || true)"

echo "==> Loading image on ${REMOTE_HOST}"
ssh "$REMOTE" "docker load -i '$REMOTE_TAR'"

echo "==> Recreating '${REMOTE_SERVICE}' via docker compose"
ssh "$REMOTE" "cd '$REMOTE_COMPOSE_DIR' && docker compose up -d --force-recreate '$REMOTE_SERVICE'"

echo "==> Verifying container health"
sleep 5
ssh "$REMOTE" "docker ps --filter name='$REMOTE_CONTAINER' --format '{{.Names}}\t{{.Status}}'"

HTTP_CODE="$(ssh "$REMOTE" "curl -s -o /dev/null -w '%{http_code}' http://localhost:${HEALTH_PORT}")"
if [ "$HTTP_CODE" != "200" ]; then
    echo "Health check failed: got HTTP ${HTTP_CODE} from port ${HEALTH_PORT}" >&2
    exit 1
fi
echo "Health check OK (HTTP ${HTTP_CODE})"

NEW_IMAGE_ID="$(ssh "$REMOTE" "docker inspect --format='{{.Image}}' '$REMOTE_CONTAINER'")"
if [ -n "$OLD_IMAGE_ID" ] && [ "$OLD_IMAGE_ID" != "$NEW_IMAGE_ID" ]; then
    echo "==> Removing superseded image ${OLD_IMAGE_ID}"
    ssh "$REMOTE" "docker rmi '$OLD_IMAGE_ID'" || echo "Could not remove old image (may still be referenced); leaving it in place."
fi

echo "==> Deploy complete"
