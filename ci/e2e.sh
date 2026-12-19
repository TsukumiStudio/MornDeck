#!/bin/bash
# 本物の mdeck で、サーバーの起動 → タブで偽の claude を動かす → フックが届く → send と get_answer →
# restart で会話 ID が保たれて再開する、までを通しで確かめる。HOME とソケットは一時フォルダに分ける (普段のサーバーには触れない)。
# 使い方: ci/e2e.sh <mdeck のパス>
set -euo pipefail
M=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
T=$(mktemp -d)
export HOME=$T MDECK_SOCK=$T/.mdeck/mdeck.sock SHELL=/bin/bash MDECK_BIN=$M PATH="$T/bin:$PATH"
unset MDECK_TAB CLAUDE_CONFIG_DIR CODEX_HOME TMUX
mkdir -p "$T/.mdeck" "$T/bin"
echo '{"usage": false}' > "$T/.mdeck/config.json"
# タブのシェルが (macOS のログインシェルの path_helper などで) PATH を並べ替えても、偽の claude が先に見つかるようにする
printf 'PS1="$ "\nexport PATH="$HOME/bin:$PATH"\n' | tee "$T/.bashrc" > "$T/.bash_profile"
trap '"$M" kill >/dev/null 2>&1 || true; [ -n "${KEEP:-}" ] || rm -rf "$T"' EXIT

# 偽の claude: 起動で SessionStart、1 行受けるたびに UserPromptSubmit と Stop (回答は「echo: 行」) をフックで送る。
# 「expire」はログイン切れ: claude と同じ文を画面に出すだけで、Stop は送らない (フックの無いときは画面から見つける)。
# 「expire-hook」は StopFailure (error: authentication_failed) を送る
cat > "$T/bin/claude" <<'S'
#!/bin/bash
sid="sess-$$"
# 本物と同じく、codex のオプションは知らないと言って終わる
case " $* " in *" --dangerously-bypass-approvals-and-sandbox "*) echo "error: unknown option"; exit 1;; esac
[ "${1:-}" = "--resume" ] && sid=$2
hook() { printf '{"hook_event_name":"%s","session_id":"%s"%s}' "$1" "$sid" "$2" | "$MDECK_BIN" hook-send claude; }
hook SessionStart ""
echo "fake claude ($sid)"
while IFS= read -r line; do
  hook UserPromptSubmit ",\"prompt\":\"$line\""
  if [ "$line" = expire ]; then echo "  ⎿  Login expired · Please run /login"; continue; fi
  if [ "$line" = expire-hook ]; then hook StopFailure ",\"error\":\"authentication_failed\",\"last_assistant_message\":\"Not logged in · Please run /login\""; continue; fi
  echo "answer: $line"
  hook Stop ",\"last_assistant_message\":\"echo: $line\""
done
S
# 偽の codex: すぐ終わってシェルに戻る
printf '#!/bin/bash\necho "fake codex ($*)"\n' > "$T/bin/codex"
chmod +x "$T/bin/claude" "$T/bin/codex"

api() { "$M" api "$1"; }
fail() {
  echo "FAIL: $*" >&2
  api '{"cmd":"get_screen","tab":"agent"}' 2>/dev/null | python3 -c 'import json,sys; print("\n".join(l for l in json.load(sys.stdin).get("lines", []) if l.strip()))' >&2 || true
  [ -f "$T/.mdeck/events.log" ] && grep -v list_tabs "$T/.mdeck/events.log" | tail -10 >&2
  [ -f "$T/.mdeck/hook.log" ] && tail -5 "$T/.mdeck/hook.log" >&2
  exit 1
}
state() { api '{"cmd":"list_tabs"}' | python3 -c 'import json,sys; t=[t for t in json.load(sys.stdin)["tabs"] if t["name"]=="agent"]; print(t[0]["state"] if t else "gone")'; }
# タブの一覧は 2 秒ごとに tabs.json に保存される。会話 ID が入るまで待って読む
session() {
  for _ in $(seq 1 50); do
    s=$(python3 -c 'import json,sys; print(next((t.get("session") or "") for t in json.load(open(sys.argv[1]))["tabs"] if t.get("name")=="agent"))' "$T/.mdeck/tabs.json" 2>/dev/null) && [ -n "$s" ] && { echo "$s"; return; }
    sleep 0.2
  done
}
wait_state() { for _ in $(seq 1 100); do [ "$(state)" = "$1" ] && return 0; sleep 0.1; done; fail "state is $(state), not $1"; }
answer() { api "{\"cmd\":\"get_answer\",\"tab\":\"agent\",\"timeout_ms\":10000}" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("answer"))'; }

# 0. mdeck running はサーバーを起動しない
if "$M" running >/dev/null 2>&1; then fail "running said a server runs before starting one"; fi
[ ! -e "$MDECK_SOCK" ] || fail "running created the socket"

# 1. サーバー
(cd "$T" && nohup "$M" server >/dev/null 2>"$T/server.log" &)
for _ in $(seq 1 50); do api '{"cmd":"version"}' >/dev/null 2>&1 && break; sleep 0.1; done
api '{"cmd":"version"}' >/dev/null || fail "the server did not start"
[ "$("$M" running)" = "$("$M" --version | cut -d' ' -f2)" ] || fail "running did not print the server version"
echo "ok: server"

# 2. タブで偽の claude を起動し、SessionStart のフックで idle になる
api "{\"cmd\":\"open_tab\",\"name\":\"agent\",\"cwd\":\"$T\",\"run\":\"claude\"}" >/dev/null
wait_state idle
echo "ok: hook reached the server (idle)"

# 3. send して回答を待つ
api '{"cmd":"send","tab":"agent","text":"hello","wait":false}' >/dev/null
[ "$(answer)" = "echo: hello" ] || fail "answer: $(answer)"
wait_state done
echo "ok: send and get_answer"
before=$(session)
[ -n "$before" ] || fail "no session saved"

# 3b. ログイン切れ: 画面の文で auth_required になり、回答が届けば戻る。フックの StopFailure でも auth_required になる
api '{"cmd":"send","tab":"agent","text":"expire","wait":false}' >/dev/null
wait_state auth_required
api '{"cmd":"send","tab":"agent","text":"back","wait":false}' >/dev/null
[ "$(answer)" = "echo: back" ] || fail "answer after login: $(answer)"
api '{"cmd":"send","tab":"agent","text":"expire-hook","force":true,"wait":false}' >/dev/null
wait_state auth_required
api '{"cmd":"send","tab":"agent","text":"hello","force":true,"wait":false}' >/dev/null
wait_state done
echo "ok: login expiry is auth_required"

# 4. restart: 同じ会話 ID で再開し、また答える
"$M" restart >/dev/null
for _ in $(seq 1 100); do api '{"cmd":"version"}' >/dev/null 2>&1 && break; sleep 0.1; done
wait_state idle
after=$(session)
[ "$after" = "$before" ] || fail "session changed: $before -> $after"
# 再開したタブでは、偽の claude が同じ会話 ID の --resume で起動している
api '{"cmd":"get_screen","tab":"agent"}' | grep -q "fake claude ($before)" || fail "the tab did not resume $before"
api '{"cmd":"send","tab":"agent","text":"again","wait":false}' >/dev/null
[ "$(answer)" = "echo: again" ] || fail "answer after restart: $(answer)"
echo "ok: restart kept the session ($after)"

# 4b. codex を権限フラグ付きで開いたタブで claude に替えても、restart でその claude が再開する (codex のフラグを付けない)
shows() { for _ in $(seq 1 100); do api '{"cmd":"get_screen","tab":"switched"}' | grep -qF "$1" && return; sleep 0.1; done; api '{"cmd":"get_screen","tab":"switched"}' >&2; fail "not on the switched tab: $1"; }
api "{\"cmd\":\"open_tab\",\"name\":\"switched\",\"cwd\":\"$T\",\"agent\":\"codex\",\"yolo\":true,\"wait\":false}" >/dev/null
shows "fake codex (--dangerously-bypass-approvals-and-sandbox)"
api '{"cmd":"press_keys","tab":"switched","keys":"clear; claude\r"}' >/dev/null
shows "fake claude (sess-"
switched=
for _ in $(seq 1 50); do
  switched=$(python3 -c 'import json,sys; print(next((t.get("session") or "") for t in json.load(open(sys.argv[1]))["tabs"] if t.get("name")=="switched"))' "$T/.mdeck/tabs.json" 2>/dev/null) || true
  [ -n "$switched" ] && break
  sleep 0.2
done
[ -n "$switched" ] || fail "no session saved for the switched tab"
"$M" restart >/dev/null
for _ in $(seq 1 100); do api '{"cmd":"version"}' >/dev/null 2>&1 && break; sleep 0.1; done
shows "claude --resume $switched"
shows "fake claude ($switched)"
echo "ok: a tab switched from codex to claude resumes claude"

# 5. 補完のプレビュー: zsh のタブで途中まで打つと候補が出て、→ か Tab で確定し、.zshrc は今までどおり読まれる。出ているだけの候補は実行しない
if ! command -v zsh >/dev/null; then echo "skip: completion preview (no zsh)"; exit 0; fi
"$M" kill >/dev/null
rm -f "$T/.mdeck/tabs.json"
export SHELL=$(command -v zsh)
unset ZDOTDIR
mkdir "$T/work"; touch "$T/work/Alpha_one.txt" "$T/work/Alpha_two.txt"
printf 'PS1="> "\nFROM_ZSHRC=yes\n' > "$T/.zshrc"
screen() { api '{"cmd":"get_screen","tab":"zsh"}' | python3 -c 'import json,sys; print("\n".join(json.load(sys.stdin).get("lines", [])))'; }
keys() { api "{\"cmd\":\"press_keys\",\"tab\":\"zsh\",\"keys\":\"$1\"}" >/dev/null; }
see() { for _ in $(seq 1 100); do screen | grep -qE "$1" && return; sleep 0.1; done; screen >&2; echo "FAIL: not on screen: $1" >&2; exit 1; }
api '{"cmd":"version"}' >/dev/null 2>&1 || "$M" tabs >/dev/null
api "{\"cmd\":\"open_tab\",\"name\":\"zsh\",\"run\":\"\",\"cwd\":\"$T/work\"}" >/dev/null
see '^> *$'
keys 'echo al'
see '^> echo alpha_one\.txt'
see '^Alpha_one\.txt  Alpha_two\.txt'
keys '\r'
see '^al *$'
keys 'echo al'
see '^> echo alpha_one\.txt'
keys '\u001b[C'
see '^> echo Alpha_one\.txt'
keys '\r'
see '^Alpha_one\.txt *$'
# Tab でも確定する。続きの文字が無く一覧だけのときの Tab は zsh の補完のまま (連打で候補を順に入れる)
keys 'clear\r'
sleep 1
see '^> *$'
keys 'echo al'
see '^> echo alpha_one\.txt'
keys '\t'
see '^> echo Alpha_one\.txt'
keys '\r'
see '^Alpha_one\.txt *$'
touch "$T/work/Beta.txt"
keys 'clear\r'
see '^> *$'
keys 'ls '
see '^Alpha_one\.txt  Alpha_two\.txt  Beta\.txt'
keys '\t'
sleep 1
keys '\t'
see '^> ls Alpha_one\.txt'
sleep 1
keys '\t'
see '^> ls Alpha_two\.txt'
keys '\u0003'
keys 'echo $FROM_ZSHRC-${ZDOTDIR-unset}\r'
see '^yes-unset'
# 設定でオフにしたタブでは、Tab も zsh のまま (共通の頭までしか入らない)
"$M" kill >/dev/null
rm -f "$T/.mdeck/tabs.json"
echo '{"usage": false, "completion": false}' > "$T/.mdeck/config.json"
printf 'PS1="> "\nautoload -Uz compinit && compinit -i\n' > "$T/.zshrc"
"$M" tabs >/dev/null
api "{\"cmd\":\"open_tab\",\"name\":\"zsh\",\"run\":\"\",\"cwd\":\"$T/work\"}" >/dev/null
see '^> *$'
keys 'echo Al'
sleep 2
see '^> echo Al *$'
keys '\t'
see '^> echo Alpha_ *$'
echo "ok: completion preview"

# 7. サーバーと一緒に Web 画面の待ち受けが動き、tailscale serve の身元で持ち主だけを通す (tailscale は偽物)
"$M" kill >/dev/null
P=$((20000 + RANDOM % 20000))
cat > "$T/bin/tailscale" <<S
#!/bin/bash
case "\$*" in
"status --json") echo '{"Self":{"UserID":7,"DNSName":"e2e.t.ts.net."},"User":{"7":{"LoginName":"me@example.com"}}}';;
"serve status --json") cat "$T/serve.json" 2>/dev/null || echo '{}';;
"serve --bg --set-path /mdeck "*) echo "{\"TCP\":{\"443\":{\"HTTPS\":true}},\"Web\":{\"e2e.t.ts.net:443\":{\"Handlers\":{\"/mdeck\":{\"Proxy\":\"\$5\"}}}}}" > "$T/serve.json";;
"serve --set-path /mdeck off") rm -f "$T/serve.json";;
*) exit 1;;
esac
S
chmod +x "$T/bin/tailscale"
export MDECK_WEB_PORT=$P
"$M" tabs >/dev/null
for _ in $(seq 50); do curl -s -o /dev/null "http://127.0.0.1:$P/" && break; sleep 0.2; done
for old in on off pair; do
  if "$M" app "$old" >/dev/null 2>&1; then exit 1; fi
done
"$M" web on > "$T/app-output"
curl -fsS -H 'X-MornDeck-Web: 1' "http://127.0.0.1:$P/mdeck/api/tabs" > "$T/tabs"
grep -q '"tabs"' "$T/tabs"
grep -q 'https://e2e.t.ts.net/mdeck' "$T/app-output"
if grep -q '#token=' "$T/app-output"; then exit 1; fi
read -r S < "$T/.mdeck/app/serve-path"
code() { curl -s -o /dev/null -w '%{http_code}' -H 'Host: e2e.t.ts.net' "$@"; }
me=(-H 'X-MornDeck-Web: 1' -H 'Tailscale-User-Login: me@example.com')
test "$(code "${me[@]}" "http://127.0.0.1:$P/$S/api/tabs")" = 200
test "$(code "${me[@]}" "http://127.0.0.1:$P/api/tabs")" = 403
test "$(code "${me[@]}" -H 'Origin: https://evil.example' "http://127.0.0.1:$P/$S/api/tabs")" = 403
test "$(code -H 'X-MornDeck-Web: 1' -H 'Tailscale-User-Login: you@example.com' "http://127.0.0.1:$P/$S/api/tabs")" = 403
# 再起動しても待ち受けが戻り、サーバーを止めると一緒に止まる
"$M" restart >/dev/null
for _ in $(seq 50); do [ "$(code "${me[@]}" "http://127.0.0.1:$P/$S/api/info")" = 200 ] && break; sleep 0.2; done
test "$(code "${me[@]}" "http://127.0.0.1:$P/$S/api/info")" = 200
"$M" web > "$T/app-again"
cmp "$T/app-output" "$T/app-again"
"$M" kill >/dev/null
for _ in $(seq 50); do curl -s -o /dev/null "http://127.0.0.1:$P/" || break; sleep 0.2; done
if curl -s -o /dev/null "http://127.0.0.1:$P/"; then echo "the gateway outlived the server"; exit 1; fi
unset MDECK_WEB_PORT
echo "ok: Web gateway"
