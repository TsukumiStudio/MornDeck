# ネイティブ Windows 版の実機確認

WSL を使わずに Windows で直接動く `mdeck.exe` を、配る前に実機で確かめる手順です。

## 今の進み具合 (2026-12-15、0.5.42)

- 0.5.24 から、配る Windows の zip はネイティブ版 (x64・arm64、署名済み)。WSL 版 (`win/`) は消した。
- 動くように作ってあるもの: PowerShell のタブ (ConPTY)、`cd` の追跡 (OSC 7)、claude・codex・copilot のフック、トースト通知、使用量、`restart` での会話の再開、Install update での自動更新、ssh から起動したサーバーの継続。
- CI (windows-latest と windows-11-arm) は clippy とテスト、リリース時は zip の exe でのタブの起動と `cd` の追跡を確かめる。通しテスト (`ci/e2e.sh`) は Windows では動かしていない。
- Windows に無いもの: 補完のプレビュー (zsh だけ)、完了音、ファイルのパスのリンク (macOS だけ)、`mdeck recover install` (macOS の LaunchAgent)。
- 下の「確かめること」を全部通した記録は、このリポジトリには無い。

0.5.58 から、入力ログは Enter 前に画面で確認できた同じ画面行の手入力だけ本文を残す。伏せ字や表示の遅れなどで確認できないときと、API の入力は `hidden: true` で本文を残さない。

## 用意

- Windows 10 1803 以降か Windows 11 (x64 か ARM)
- 試したいエージェント (Claude Code・Codex・Copilot) を Windows に直接入れておく (WSL の中ではなく)
- ユーザーのフォルダ (`%USERPROFILE%`) の名前に空白が無いこと (フックのコマンドに exe のパスをそのまま書くため)

## 入手

1. [最新のリリース](https://github.com/TsukumiStudio/MornDeck/releases/latest)から `MornDeck-<版>-windows-x64.zip` (ARM の PC は `-arm64.zip`) を落とす
2. 中の `mdeck.exe` を `C:\mdeck-native\` に置く

リリース前の main を試すときは、[Actions → Test](https://github.com/TsukumiStudio/MornDeck/actions/workflows/test.yml) の一番新しい成功した実行の Artifacts から `mdeck-native-X64` (ARM は `mdeck-native-ARM64`) を落とします (署名なし)。

以下のコマンドは PowerShell で、このフォルダの exe をフルパスで呼びます (WSL 版の `mdeck` と取り違えないため)。

```powershell
C:\mdeck-native\mdeck.exe --version
```

版が出れば入手できています。

## 確かめること

| # | やること | 期待 |
| --- | --- | --- |
| 1 | `C:\mdeck-native\mdeck.exe` を起動する | 画面が出て、左にサイドバー、右に PowerShell のタブ |
| 2 | タブで文字を打つ・矢印キー・Ctrl+C | そのまま PowerShell に届く |
| 3 | 窓の大きさを変える | 1 秒以内に中身が新しい大きさで描き直される |
| 4 | F12 → `+` で新しいタブ、タブで `exit` | 新しいタブが開き、`exit` したタブは消える |
| 5 | 下の「フック」の手順のあと、タブで `claude` を起動して何か頼む | サイドバーの状態が working → done と変わる |
| 6 | 同じく `codex` と `copilot` | 5 と同じ |
| 7 | F12 → Config → Test sound and popup | 右下に MornDeck の名前のトーストが出る |
| 8 | サイドバーの下の使用量 | Claude と Copilot (入れていれば Codex も) に数字が出る |
| 9 | 別の PowerShell で下の「起動し直し」を実行 | 数秒で画面がつながり直し、claude・codex のタブは同じ会話に戻る |
| 10 | 画面の窓を閉じて、もう一度 `C:\mdeck-native\mdeck.exe` | タブが残っている (サーバーは裏で動き続ける) |
| 11 | タブで `cd` してから、別の PowerShell で下の「タブのフォルダ」を実行 | そのタブの `cwd` が `cd` した先になっている |
| 12 | 新しい版が出ているとき、F12 → Config → Install update | 新しいタブで zip を落として入れ替え、数秒で画面がつながり直す。`mdeck.exe --version` が新しい版 |
| 13 | タブで `codex` を `cd` した先で起動して何か頼む | サイドバーの状態が working → done と変わる (フォルダで codex をタブに結び付けている) |
| 14 | PowerShell で `Read-Host -AsSecureString` を実行し、テスト用の文字列を打って Enter。通常のコマンドもゆっくり打って Enter | `%USERPROFILE%\.mdeck\logs\inputs-*.jsonl` で、伏せられた入力は `hidden: true` で本文なし。表示を確認できたコマンドは本文あり |

### フック (5・6 の前に)

```powershell
C:\mdeck-native\mdeck.exe hooks install
```

codex と copilot を入れているなら、それぞれ下も実行します (`hooks install` だけでは claude の分しか入りません)。

```powershell
C:\mdeck-native\mdeck.exe hooks install codex
```

```powershell
C:\mdeck-native\mdeck.exe hooks install copilot
```

```powershell
C:\mdeck-native\mdeck.exe doctor
```

`doctor` の `hooks` の行が、入れているエージェントの分だけ `installed` になれば入っています。codex は初回の起動でフックの確認画面 (`hooks need review`) を出すので、`t` で信頼してから頼みます。5・6 のあとにもう一度実行し、`received` の行に数が出ればフックが届いています。

### タブのフォルダ (11)

```powershell
C:\mdeck-native\mdeck.exe tabs
```

### 起動し直し (9)

```powershell
C:\mdeck-native\mdeck.exe restart
```

## 片付け

フックを外してサーバーを止めます。WSL 版のフック (WSL の中の設定) には触りません。

```powershell
C:\mdeck-native\mdeck.exe uninstall
```

そのあと `C:\mdeck-native` と `%USERPROFILE%\.mdeck` を消します。

## 報告してほしいもの

- 期待どおりでなかった番号と、そのときの画面 (スクリーンショット)
- `mdeck.exe doctor` の出力
- `%USERPROFILE%\.mdeck\events.log` の最後の 50 行程度。webhook の URL が入ることがあるので、送る前に見て消してください

```powershell
Get-Content $env:USERPROFILE\.mdeck\events.log -Tail 50
```

## 分かっている制限

- Copilot を npm で入れたもの (中身が node.exe) は、フックが届くまで Copilot のタブだと分かりません
- Copilot の使用量のトークンは、資格情報マネージャーの `copilot-cli` で始まる名前のものを読みます。名前の付け方は推測なので、8 で Copilot に数字が出なければ教えてください

## winget (メンテナー用)

- 初回の登録は [microsoft/winget-pkgs#483023](https://github.com/microsoft/winget-pkgs/pull/483023) (2026-11-18 提出、WSL 版の 0.5.8)。2026-12-15 の時点で未マージ。自動検証は通り (`Validation-Completed`)、11-21 からモデレーターの承認待ち。
- 新規パッケージの PR は、提出からマージまでの中央値が約 38.7 日。
- 審査中は、この PR とマニフェストを触らない。ネイティブ版に書き換えず、マージ後に更新として出す。
- マージ後の手順:
  1. リポジトリの secret に `WINGET_TOKEN` を設定する (今は未設定)。
  2. 次のリリースから、`release.yml` の「Submit the winget update」が `wingetcreate` で更新の PR を出す。ネイティブ版はここで初めて winget に入る。
  3. README と説明書の「審査中」を直す。
