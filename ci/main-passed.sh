#!/usr/bin/env bash
# このコミットの macOS の検査 (Test の test ジョブ) が main で合格していれば 0、記録が無い・途中・失敗・調べられないときは 1: ci/main-passed.sh <commit>
# main への push で動いた実行だけを見る。やり直した実行は最後の結果を見る
set -euo pipefail
repo=${GITHUB_REPOSITORY:-TsukumiStudio/MornDeck}
state=$(
  run=$(gh api "repos/$repo/actions/workflows/test.yml/runs?head_sha=$1&branch=main&event=push&per_page=1" --jq '.workflow_runs[0].id // empty') || exit 1
  [ -n "$run" ] || { echo none; exit 0; }
  gh api "repos/$repo/actions/runs/$run/jobs" --jq '[.jobs[] | select(.name == "test")][0].conclusion // "running"'
) || state=unknown
echo "main での macOS の検査: $state"
[ "$state" = success ]
