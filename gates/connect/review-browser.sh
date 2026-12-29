#!/usr/bin/env bash
# Use Cargo's reviewed example target. Keep the fixture out of release packages.
set -euo pipefail
export CARGO_TARGET_DIR="$PWD/target/ci-connect" CARGO_PROFILE_DEV_DEBUG=0
review=$(cargo build --locked -p mesh-connect --features native-account,mesh-protocols,update-host \
    --example review-browser --message-format=json-render-diagnostics |
    python3 -c 'import sys,json
[exe] = [r["executable"] for r in map(json.loads,sys.stdin)
         if r.get("executable") and r["target"]["name"] == "review-browser"]
print(exe)')
node gates/connect/browser-membership.mjs "$1" chromium "$review"
if [[ -n ${BLUEFIN_WEBKIT_BROWSERS:-} ]]; then
    export PLAYWRIGHT_BROWSERS_PATH="$BLUEFIN_WEBKIT_BROWSERS"
fi
node gates/connect/browser-membership.mjs "$1" webkit "$review"
