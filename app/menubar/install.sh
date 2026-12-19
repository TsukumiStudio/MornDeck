#!/bin/bash
# ログイン中のユーザーだけに入れる。署名済みの MornDeck.app は変更しない。
set -euo pipefail
cd "$(dirname "$0")"
label=studio.tsukumi.MornDeck.menu
domain="gui/$(id -u)"
plist="$HOME/Library/LaunchAgents/$label.plist"
dir="$HOME/Library/Application Support/MornDeck"
bin="$dir/MornDeckMenu"

unload() {
    if launchctl print "$domain/$label" >/dev/null 2>&1; then
        launchctl bootout "$domain/$label"
        # bootout が戻った直後は、前のジョブがまだ登録されていることがある。
        for ((i = 0; i < 50; i++)); do
            launchctl print "$domain/$label" >/dev/null 2>&1 || return 0
            sleep 0.1
        done
        echo "MornDeckMenu is still stopping" >&2
        return 1
    fi
}
case "${1:-install}" in
    uninstall)
        unload
        rm -f "$plist" "$bin"
        exit 0 ;;
    install) ;;
    *) echo "usage: $0 [install|uninstall]" >&2; exit 2 ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
xcrun swiftc -O -target "$(uname -m)-apple-macos13.0" main.swift Monitor.swift Panel.swift -o "$tmp/MornDeckMenu"
agent="$tmp/menu.plist"
plutil -create xml1 "$agent"
plutil -insert Label -string "$label" "$agent"
plutil -insert ProgramArguments -array "$agent"
plutil -insert ProgramArguments.0 -string "$bin" "$agent"
plutil -insert KeepAlive -bool YES "$agent"
plutil -insert LimitLoadToSessionType -string Aqua "$agent"
plutil -lint "$agent" >/dev/null
mkdir -p "$dir" "$(dirname "$plist")"
unload
install -m 755 "$tmp/MornDeckMenu" "$bin"
install -m 644 "$agent" "$plist"
launchctl bootstrap "$domain" "$plist"
