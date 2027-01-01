#!/usr/bin/env bash
# Package and exercise the same bytes. No deployment or browser credentials.
set -euo pipefail
receipts=${BLUEFIN_RECEIPTS:?}
site="$receipts/site"
(
    if [[ -n ${BLUEFIN_WEB_RUSTUP:-} ]]; then
        export RUSTUP_HOME="$BLUEFIN_WEB_RUSTUP"
    fi
    CARGO_TARGET_DIR="$PWD/target/ci-site" bash apps/bluefin-gpui/build-web.sh "$site" --static-site
)
python3 -I -B gates/connect/artifacts.py site "$site"
bash gates/connect/review-browser.sh "$site"
node apps/bluefin-gpui/tests/static-browser.mjs "$site"
node apps/bluefin-gpui/tests/connect-settings.mjs chromium
node apps/bluefin-gpui/tests/browser-custody.mjs chromium "$site"/assets/*
node apps/bluefin-gpui/tests/library-access-browser.mjs chromium "$site"/assets/*
if [[ -n ${BLUEFIN_WEBKIT_BROWSERS:-} ]]; then
    export PLAYWRIGHT_BROWSERS_PATH="$BLUEFIN_WEBKIT_BROWSERS"
fi
node apps/bluefin-gpui/tests/connect-settings.mjs webkit
node apps/bluefin-gpui/tests/browser-custody.mjs webkit "$site"/assets/*
node apps/bluefin-gpui/tests/library-access-browser.mjs webkit "$site"/assets/*
python3 -I -B gates/connect/artifacts.py site "$site"
