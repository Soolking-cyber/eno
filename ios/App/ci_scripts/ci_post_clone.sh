#!/bin/sh
# Xcode Cloud: runs after the clone, before Swift packages resolve (owner 2026-11-24: from April 2027 App Store uploads
# need Xcode 27, which needs Apple silicon; the build Mac is Intel, so Apple's machines build the app).
# The project needs two things the repo does not hold: node_modules/@capacitor/* (CapApp-SPM/Package.swift points
# there) and ios/App/App/capacitor.config.json + public/ (written by `cap sync`, gitignored). The same release checks as
# scripts/ios-release.sh follow, so a cloud binary can never boot anything but https://eno.vn.
set -eu
cd "$CI_PRIMARY_REPOSITORY_PATH"

# Node 24 (package.json engines). Xcode Cloud images ship Homebrew; a machine that already has Node 24 skips it.
if ! command -v node >/dev/null 2>&1 || ! node -e 'process.exit(+process.versions.node.split(".")[0] >= 24 ? 0 : 1)'; then
  export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1
  brew install node@24
  PATH="$(brew --prefix node@24)/bin:$PATH"
  export PATH
fi
echo "node $(node -v)"

# Bun installs the packages (owner 2026-12-19: Bun replaces npm; bun.lock is the lockfile). Node above stays for
# Capacitor's CLI (`cap sync`), which has no Bun support. Bun's official release zip, checked against the SHA-256 Bun
# published for this exact version (Homebrew would first need its third-party tap trusted).
BUN_VERSION=1.5.0
case "$(uname -m)" in
  arm64) BUN_ZIP=bun-darwin-aarch64.zip; BUN_SHA256=f194c2c97c18cf3b1e55b5be86bcc6f31d8fb614e196da266986df44027e6e67 ;;
  x86_64) BUN_ZIP=bun-darwin-x64.zip; BUN_SHA256=02fc11bf84ae4fc0ff8b63e744f4e25599a277109e144f65b0e2f491bc9e29d5 ;;
  *) echo "no Bun build for $(uname -m)" >&2; exit 1 ;;
esac
BUN_DIR="${TMPDIR:-/tmp}/eno-bun-$BUN_VERSION"
mkdir -p "$BUN_DIR"
curl -fsSL --retry 3 -o "$BUN_DIR/bun.zip" "https://github.com/oven-sh/bun/releases/download/bun-v$BUN_VERSION/$BUN_ZIP"
echo "$BUN_SHA256  $BUN_DIR/bun.zip" | shasum -a 256 -c -
unzip -q -o -j "$BUN_DIR/bun.zip" '*/bun' -d "$BUN_DIR"
PATH="$BUN_DIR:$PATH"
export PATH
echo "bun $(bun --version)"

# --ignore-scripts: postinstall generates the Prisma client and icon set, which the app binary never uses.
bun install --frozen-lockfile --ignore-scripts
# Plugin Swift that Xcode 27 warns about and upstream has not fixed (scripts/patch-native-plugins.mjs; never fails).
bun --no-env-file scripts/patch-native-plugins.mjs

[ -z "${ENO_LOCAL_SHELL:-}" ] || { echo "ENO_LOCAL_SHELL is set — the binary would boot the local shell" >&2; exit 1; }
# Capacitor's CLI stays on Node (no Bun support for it), which is why Node is checked above.
npx cap sync ios
URL=$(plutil -extract server.url raw ios/App/App/capacitor.config.json)
[ "$URL" = "https://eno.vn" ] || { echo "server.url is $URL, expected https://eno.vn" >&2; exit 1; }
# ⛔ The app renders eno.vn only (owner, 2026-10-06): the navigable hosts are exactly these two — no eno.forum, no wildcard.
NAV=$(plutil -extract server.allowNavigation json -o - ios/App/App/capacitor.config.json)
[ "$NAV" = '["eno.vn","www.eno.vn"]' ] || { echo "allowNavigation is $NAV, expected [\"eno.vn\",\"www.eno.vn\"]" >&2; exit 1; }
# One app identity: the bundle id ios-release.sh checks (a corrupted one reached main once, 2026-07-27).
[ "$(grep -c 'PRODUCT_BUNDLE_IDENTIFIER = vn.eno.app;' ios/App/App.xcodeproj/project.pbxproj)" = "2" ] \
  || { echo "the App target's bundle id is not vn.eno.app in both configurations" >&2; exit 1; }
# cap sync must leave the committed plugin list as it is: a change means node_modules drifted from what was committed.
git diff --exit-code -- ios/App/CapApp-SPM/Package.swift
