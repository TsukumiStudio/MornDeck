#!/usr/bin/env bash
# このコミットが main の Jenkins で合格していれば 0、記録が無い・途中・失敗・調べられないときは 1: ci/main-passed.sh <commit>
# タグのビルドも同じ名前 (context) で記録を書くので、main のビルドを指すものだけを見る。新しい順に並ぶので、先頭が最後の結果
set -euo pipefail
state=$(gh api "repos/TsukumiStudio/MornDeck/commits/$1/statuses?per_page=100" --jq '[.[]
  | select(.context == "continuous-integration/jenkins/branch")
  | select(.creator.login == "TsukumiStudioDev")
  | select(.target_url | startswith("https://jenkins.tsukumistudio.com/job/TsukumiStudio/job/MornDeck/job/main/"))
  ][0].state // "none"') || state=unknown
echo "main での Jenkins の結果: $state"
[ "$state" = success ]
