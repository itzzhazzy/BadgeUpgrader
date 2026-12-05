#!/usr/bin/env sh
set -eu

OWNER="${BADGEMASTER_OWNER:-itzzhazzy}"
REPO="BadgeMaster"
TAG="${BADGEMASTER_TAG:-}"
DIR="${HOME}/.local/bin"
BIN="badgemaster-linux-x86_64"
TARGET="${DIR}/badgemaster"

if [ -z "$TAG" ]; then
  TAG="$(curl -fsSL -H 'User-Agent: BadgeMaster-installer' "https://api.github.com/repos/${OWNER}/${REPO}/releases/latest" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n1)"
fi
[ -n "$TAG" ] || { echo "Failed to resolve latest release tag" >&2; exit 1; }

BASE="https://github.com/${OWNER}/${REPO}/releases/download/${TAG}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

curl -fsSL "${BASE}/SHA256SUMS" -o "${TMP_DIR}/SHA256SUMS"
EXPECTED="$(awk -v f="$BIN" '$2 == f || $2 == "*" f { print tolower($1); exit }' "${TMP_DIR}/SHA256SUMS")"
[ -n "$EXPECTED" ] || { echo "Checksum for ${BIN} not found" >&2; exit 1; }

if [ -x "$TARGET" ]; then
  CURRENT="$(sha256sum "$TARGET" | awk '{ print tolower($1) }')"
  if [ "$CURRENT" = "$EXPECTED" ]; then
    echo "BadgeMaster ${TAG} is already installed and up to date."
    exec "$TARGET"
  fi
fi

curl -fsSL "${BASE}/${BIN}" -o "${TMP_DIR}/${BIN}"
ACTUAL="$(sha256sum "${TMP_DIR}/${BIN}" | awk '{ print tolower($1) }')"
[ "$ACTUAL" = "$EXPECTED" ] || { echo "Checksum mismatch: expected ${EXPECTED}, got ${ACTUAL}" >&2; exit 1; }

mkdir -p "$DIR"
mv "${TMP_DIR}/${BIN}" "$TARGET"
chmod +x "$TARGET"
echo "Installed to ${TARGET}"
exec "$TARGET"
