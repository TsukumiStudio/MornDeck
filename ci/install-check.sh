#!/usr/bin/env bash
# 配った cask を入れて、起動できることを確かめる: ci/install-check.sh 0.5.44
# 使い捨ての Homebrew と HOME で行う。人が使っている Mac で動かしても、入っている mdeck と ~/.mdeck には触らない
set -euo pipefail
version=$1
T=$(mktemp -d "${TMPDIR:-/tmp}/mdeck-install.XXXXXX")
trap 'rm -rf "$T"' EXIT
mkdir "$T/home" "$T/tmp"
# 呼んだ側の Homebrew と mdeck の設定を持ち込まない
for v in $(compgen -e | grep -E '^(HOMEBREW|MDECK)_' || true); do unset "$v"; done
export HOME="$T/home" HOMEBREW_CACHE="$T/cache" HOMEBREW_TEMP="$T/tmp" HOMEBREW_LOGS="$T/logs"
export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_ANALYTICS=1 HOMEBREW_NO_ASK=1 HOMEBREW_NO_ENV_HINTS=1
git clone -q --depth 1 https://github.com/Homebrew/brew "$T/brew"
brew="$T/brew/bin/brew"
mdeck="$T/brew/bin/mdeck"
# ここより後で、ふだんの Homebrew に触ることが無いように
test "$("$brew" --prefix)" = "$(cd "$T/brew" && pwd -P)"

"$brew" install --cask tsukumistudio/tap/morndeck
test "$("$mdeck" --version)" = "mdeck $version"
# Intel 側も動くこと (Rosetta)
test "$(arch -x86_64 "$mdeck" --version)" = "mdeck $version"
"$mdeck" --licenses | grep -q 'Third-party software'
"$brew" uninstall --cask --zap tsukumistudio/tap/morndeck
test ! -e "$mdeck"
echo "ok: morndeck $version installs, runs and uninstalls"
