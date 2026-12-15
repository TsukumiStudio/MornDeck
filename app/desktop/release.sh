#!/usr/bin/env bash
# MornDeckApp の Mac 版を組み立て、署名・公証し、配る。
#   ./release.sh build    組み立て・署名・公証・確認まで (外には出さない)
#   ./release.sh publish  build で作ったものを Release・更新の配布口・Homebrew に出す
# 版は package.json。gh でログインしていて、MornNotary・MornDeck・homebrew-tap に書ける人が動かす。
# GitHub の Latest は MornDeck 本体のもの (mdeck が更新の確認に使う)。ここの Release は Latest にしない
set -euo pipefail
cd "$(dirname "$0")"
REPO=TsukumiStudio/MornDeck
VERSION=$(node -p "require('./package.json').version")
TAG="app-v$VERSION"
ZIP="release/MornDeckApp-$VERSION-mac.zip"

notes() { awk -v v="$VERSION" '$0 == "## " v {on=1; next} /^## /{on=0} on' CHANGELOG.md; }

check() {
  local out app assessed
  out=$(mktemp -d)
  ditto -x -k "$ZIP" "$out"
  app="$out/MornDeckApp.app"
  codesign --verify --strict --deep "$app"
  xcrun stapler validate "$app"
  assessed=$(spctl --assess --type execute -vv "$app" 2>&1) || true
  grep 'Notarized Developer ID' <<<"$assessed"
  test "$(lipo -archs "$app/Contents/MacOS/MornDeckApp" | tr ' ' '\n' | sort | xargs)" = 'arm64 x86_64'
  test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")" = "$VERSION"
  test -s "$app/Contents/Resources/app-update.yml"
  # 配るものそのものを動かす
  MORNDECKAPP="$app/Contents/MacOS/MornDeckApp" npx playwright test
  rm -rf "$out"
}

build() {
  notes | grep -q '[^[:space:]]' || { echo "CHANGELOG.md に ## $VERSION の節が無い" >&2; exit 1; }
  npm ci
  npm run typecheck
  npm run lint
  npm test
  rm -rf release
  npm run pack:mac
  local app=release/mac-universal/MornDeckApp.app key work
  # Electron のひな形が持つ、使わない機能の説明を落とす
  for key in NSCameraUsageDescription NSMicrophoneUsageDescription NSAudioCaptureUsageDescription \
    NSBluetoothAlwaysUsageDescription NSBluetoothPeripheralUsageDescription; do
    plutil -remove "$key" "$app/Contents/Info.plist" >/dev/null 2>&1 || true
  done
  work=$(mktemp -d)
  gh repo clone matsufriends/MornNotary "$work/MornNotary" -- --quiet --depth 1
  bash "$work/MornNotary/sign.sh" "$app"
  rm -rf "$work"
  mv release/mac-universal/MornDeckApp-signed.zip "$ZIP"
  check
  echo "できたもの: $ZIP"
}

publish() {
  local head sha sha512 size tap
  head=$(git rev-parse HEAD)
  [[ -z $(git status --porcelain -- . ../../api) ]] || { echo "コミットしていない変更がある" >&2; exit 1; }
  git fetch -q origin main
  git merge-base --is-ancestor "$head" origin/main || { echo "main に push していない" >&2; exit 1; }
  if gh release view "$TAG" -R "$REPO" >/dev/null 2>&1; then echo "$TAG はもうある" >&2; exit 1; fi
  check
  notes > release/notes.md
  gh release create "$TAG" "$ZIP" -R "$REPO" --target "$head" --latest=false \
    --title "MornDeckApp $VERSION" --notes-file release/notes.md

  # 更新の配布口は、いつも同じ URL の 1 つのファイル
  sha512=$(openssl dgst -sha512 -binary "$ZIP" | openssl base64 -A)
  size=$(stat -f %z "$ZIP")
  cat > release/latest-mac.yml <<YML
version: $VERSION
files:
  - url: https://github.com/$REPO/releases/download/$TAG/$(basename "$ZIP")
    sha512: $sha512
    size: $size
path: $(basename "$ZIP")
sha512: $sha512
releaseDate: '$(date -u +%Y-%m-%dT%H:%M:%S.000Z)'
YML
  gh release view app-feed -R "$REPO" >/dev/null 2>&1 ||
    gh release create app-feed -R "$REPO" --target "$head" --prerelease --latest=false \
      --title 'MornDeckApp update feed' --notes 'MornDeckApp reads this to find updates. Nothing to download here.'
  gh release upload app-feed release/latest-mac.yml -R "$REPO" --clobber

  tap=$(mktemp -d)
  gh repo clone TsukumiStudio/homebrew-tap "$tap" -- --quiet --depth 1
  sha=$(shasum -a 256 "$ZIP" | awk '{print $1}')
  sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHA256@/$sha/g" morndeckapp.rb.in > "$tap/Casks/morndeckapp.rb"
  ruby -c "$tap/Casks/morndeckapp.rb"
  git -C "$tap" add Casks/morndeckapp.rb
  git -C "$tap" commit -q -m "morndeckapp $VERSION"
  git -C "$tap" pull -q --rebase origin main
  git -C "$tap" push -q origin HEAD:main
  rm -rf "$tap"

  # 本体の更新の確認が壊れていないこと
  [[ $(gh api "repos/$REPO/releases/latest" --jq .tag_name) == v* ]] || { echo "Latest が本体の版ではない" >&2; exit 1; }
}

case "${1:-}" in
  build) build ;;
  publish) publish ;;
  *) sed -n 2,6p "$0"; exit 1 ;;
esac
