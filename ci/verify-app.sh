#!/usr/bin/env bash
# build.sh が作った .app (署名済みのものも) を確かめる: ci/verify-app.sh dist/MornDeck.app 0.5.50
set -euo pipefail
app=$1 version=$2
test "$(lipo -archs "$app/Contents/MacOS/mdeck" | tr ' ' '\n' | sort | xargs)" = "arm64 x86_64"
codesign --verify --strict -vv "$app"
test -s "$app/Contents/Resources/THIRD_PARTY_LICENSES"
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")" = studio.tsukumi.MornDeck
test "$("$app/Contents/MacOS/mdeck" --version)" = "mdeck $version"
echo "ok: $app ($version)"
