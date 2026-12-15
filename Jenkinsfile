// macOS の検査と mac 版のリリースは Jenkins (TsukumiStudio/MornJenkins) で動かす。Linux・Windows は Actions
// main・同じリポジトリの PR は検査と組み立て。v1.2.3 形式のタグでは、MornNotary の署名・GitHub Release・Homebrew tap 更新まで進む。
// Jenkins 全体の MORN_RELEASE_DRY_RUN が false でないときは、外に出る処理をせずやることを表示するだけ
@Library('MornJenkins') _
pipeline {
  agent { label 'built-in' }
  options {
    timestamps()
    timeout(time: 60, unit: 'MINUTES')
    disableConcurrentBuilds()
    buildDiscarder(logRotator(numToKeepStr: '20', artifactNumToKeepStr: '3'))
  }
  environment {
    DRY_RUN = "${env.MORN_RELEASE_DRY_RUN == 'false' ? 'false' : 'true'}"
    // rustup は jenkins の ~/.cargo に入れる (下の Rust で無ければ入れる)。版は rust-toolchain.toml
    PATH = "${env.HOME}/.cargo/bin:${env.PATH}"
  }
  stages {
    stage('Rust') {
      steps {
        sh '''
          if ! command -v rustup >/dev/null; then
            curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --default-toolchain none
          fi
          rustup toolchain install
          rustup --version
          cargo --version
          rustc --version
        '''
        mornToolVersions(['sw_vers', 'xcodebuild -version', 'git --version', 'gh --version', 'python3 --version'])
      }
    }
    // 同じコミットが main で合格していれば、タグでは検査・テスト・E2E を繰り返さない。記録が無ければ全部通す
    stage('Passed on main?') {
      when { buildingTag() }
      steps {
        withCredentials([usernamePassword(credentialsId: 'github-app-tsukumistudio', usernameVariable: 'GH_APP', passwordVariable: 'GH_TOKEN')]) {
          script {
            env.PASSED_ON_MAIN = sh(script: 'ci/main-passed.sh "$(git rev-parse HEAD)"', returnStatus: true) == 0 ? 'true' : 'false'
          }
        }
      }
    }
    stage('Lint') {
      when { not { environment name: 'PASSED_ON_MAIN', value: 'true' } }
      steps {
        sh 'python3 packaging/licenses.py --check'
        sh 'cargo fmt --check'
        sh 'cargo clippy --locked --all-targets -- -D warnings'
        sh 'cargo check --locked --target x86_64-apple-darwin'
        sh 'ruby -c packaging/morndeck.rb.in'
      }
    }
    stage('Test') {
      when { not { environment name: 'PASSED_ON_MAIN', value: 'true' } }
      steps {
        sh 'cargo test --locked'
      }
    }
    stage('E2E') {
      when { not { environment name: 'PASSED_ON_MAIN', value: 'true' } }
      steps {
        sh 'cargo build --locked && ci/e2e.sh target/debug/mdeck'
      }
    }
    // 配るものと同じ組み立て (両アーキテクチャ・アドホック署名) を毎回通す。タグでは Release で署名し直したものを配る
    stage('Build') {
      steps {
        sh 'zsh build.sh'
        sh '''
          app=dist/MornDeck.app
          version=$(cargo pkgid -p mdeck | sed 's/.*[#@]//')
          test "$(lipo -archs "$app/Contents/MacOS/mdeck" | tr ' ' '\\n' | sort | xargs)" = "arm64 x86_64"
          codesign --verify --strict -vv "$app"
          test -s "$app/Contents/Resources/THIRD_PARTY_LICENSES"
          test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")" = studio.tsukumi.MornDeck
          test "$("$app/Contents/MacOS/mdeck" --version)" = "mdeck $version"
        '''
        archiveArtifacts artifacts: 'dist/MornDeck.app.zip', fingerprint: true
      }
    }
    stage('Release') {
      when { tag pattern: 'v\\d+\\.\\d+\\.\\d+', comparator: 'REGEXP' }
      environment {
        VERSION = "${env.TAG_NAME.substring(1)}"
        // GitHub への git push (MornNotary への依頼、tap) は、その段の GH_TOKEN を gh から渡す。
        // Homebrew の git の既定 (/opt/homebrew/etc/gitconfig の osxkeychain) は読まない (キーチェーンが読めないと「could not read Username」で止まるため)。
        // 空の値で helper を消す書き方は、Jenkins が空の環境変数を落とすので使えない
        GIT_CONFIG_NOSYSTEM = '1'
        GIT_CONFIG_COUNT = '1'
        GIT_CONFIG_KEY_0 = 'credential.https://github.com.helper'
        GIT_CONFIG_VALUE_0 = '!gh auth git-credential'
      }
      stages {
        stage('Release: Check') {
          steps {
            sh '''
              test "$(cargo pkgid -p mdeck | sed 's/.*[#@]//')" = "$VERSION"
              awk -v v="$VERSION" '$0 == "## " v {on=1; next} /^## /{on=0} on' CHANGELOG.md > dist/notes.md
              if ! grep -q '[^[:space:]]' dist/notes.md; then echo "CHANGELOG.md に ## ${VERSION} の節が無い"; exit 1; fi
              cat dist/notes.md
            '''
          }
        }
        // MornNotary の sign.sh が段階呼び出し (request/wait/fetch) に対応していなければ、Request で一括して行う
        stage('Sign: Request') {
          steps {
            script {
              if (env.DRY_RUN == 'true') {
                echo 'DRY RUN: matsufriends/MornNotary に dist/MornDeck.app の署名・公証を依頼する'
                return
              }
              withCredentials([string(credentialsId: 'morn-notary-token', variable: 'GH_TOKEN')]) {
                sh '''
                  rm -rf notary
                  mkdir -p notary/state
                  gh repo clone matsufriends/MornNotary notary/MornNotary -- --depth 1
                  if grep -q '^  request)' notary/MornNotary/sign.sh; then
                    bash notary/MornNotary/sign.sh request dist/MornDeck.app notary/state
                  else
                    bash notary/MornNotary/sign.sh dist/MornDeck.app
                  fi
                '''
              }
            }
          }
        }
        stage('Sign: Wait') {
          steps {
            script {
              if (env.DRY_RUN == 'true') {
                echo 'DRY RUN: MornNotary の署名 run が署名済みの Artifact を上げるまで待つ'
                return
              }
              withCredentials([string(credentialsId: 'morn-notary-token', variable: 'GH_TOKEN')]) {
                sh 'if [ -f notary/state/request.env ]; then bash notary/MornNotary/sign.sh wait notary/state; fi'
              }
            }
          }
        }
        stage('Sign: Fetch') {
          steps {
            script {
              if (env.DRY_RUN == 'true') {
                echo 'DRY RUN: 署名済みの ZIP を取り出し、MornNotary の依頼ブランチと Artifact を消す'
                return
              }
              withCredentials([string(credentialsId: 'morn-notary-token', variable: 'GH_TOKEN')]) {
                sh '''
                  if [ -f notary/state/request.env ]; then bash notary/MornNotary/sign.sh fetch notary/state; fi
                  mv dist/MornDeck-signed.zip dist/MornDeck.app.zip
                  rm -rf notary
                '''
              }
            }
          }
        }
        stage('Verify signed') {
          when { environment name: 'DRY_RUN', value: 'false' }
          steps {
            sh '''
              out=$(mktemp -d)
              trap 'rm -rf "$out"' EXIT
              ditto -x -k dist/MornDeck.app.zip "$out"
              app="$out/MornDeck.app"
              codesign --verify --strict --deep -vv "$app"
              assessed=$(spctl --assess --type execute -vv "$app" 2>&1) || true
              echo "$assessed"
              grep -q 'Notarized Developer ID' <<<"$assessed"
              xcrun stapler validate "$app"
              test "$(lipo -archs "$app/Contents/MacOS/mdeck" | tr ' ' '\\n' | sort | xargs)" = "arm64 x86_64"
              test -s "$app/Contents/Resources/THIRD_PARTY_LICENSES"
              test "$("$app/Contents/MacOS/mdeck" --version)" = "mdeck $VERSION"
            '''
            archiveArtifacts artifacts: 'dist/MornDeck.app.zip', fingerprint: true
          }
        }
        // homebrew-tap の main への push が MornRunner のリリースとぶつからないよう、MornRunner と同じロックで1本ずつ
        // Actions の windows-publish・linux-publish は、ここで作る Release と tap を待ってから動く
        stage('Publish') {
          options { lock('mornrunner-publish') }
          stages {
            stage('Publish: GitHub Release') {
              steps {
                script {
                  if (env.DRY_RUN == 'true') {
                    echo "DRY RUN: TsukumiStudio/MornDeck に ${env.TAG_NAME} の Release を作り、MornDeck.app.zip と THIRD_PARTY_LICENSES を載せる"
                    return
                  }
                  withCredentials([usernamePassword(credentialsId: 'github-app-tsukumistudio', usernameVariable: 'GH_APP', passwordVariable: 'GH_TOKEN')]) {
                    sh '''
                      if gh release view "$TAG_NAME" -R TsukumiStudio/MornDeck >/dev/null 2>&1; then
                        gh release upload "$TAG_NAME" dist/MornDeck.app.zip THIRD_PARTY_LICENSES --clobber -R TsukumiStudio/MornDeck
                      else
                        gh release create "$TAG_NAME" dist/MornDeck.app.zip THIRD_PARTY_LICENSES --notes-file dist/notes.md --verify-tag -R TsukumiStudio/MornDeck
                      fi
                    '''
                  }
                }
              }
            }
            stage('Publish: Homebrew') {
              steps {
                withCredentials([usernamePassword(credentialsId: 'github-app-tsukumistudio', usernameVariable: 'GH_APP', passwordVariable: 'GH_TOKEN')]) {
                  sh '''
                    rm -rf tap
                    gh repo clone TsukumiStudio/homebrew-tap tap -- --depth 1
                    sha=$(shasum -a 256 dist/MornDeck.app.zip | awk '{print $1}')
                    mkdir -p tap/Casks
                    sed -e "s/@VERSION@/${VERSION}/g" -e "s/@SHA256@/${sha}/g" packaging/morndeck.rb.in > tap/Casks/morndeck.rb
                    ruby -c tap/Casks/morndeck.rb
                    git -C tap diff
                    if [ "$DRY_RUN" = true ]; then
                      echo 'DRY RUN: 上の差分を TsukumiStudio/homebrew-tap の main に push する'
                      exit 0
                    fi
                    cd tap
                    git config user.name 'TsukumiStudioDev'
                    git config user.email '323561628+TsukumiStudioDev@users.noreply.github.com'
                    git add Casks/morndeck.rb
                    if ! git diff --cached --quiet; then
                      git commit -m "morndeck ${VERSION}"
                      git pull --rebase origin main
                      git push origin HEAD:main
                    fi
                  '''
                }
              }
            }
          }
        }
        // 配った cask を使い捨ての Homebrew に入れて、起動できることを確かめる。
        // Actions の macOS ランナーは空きを待って取り消されることがあるので、ここで行う。fork の PR は Jenkins が拾わず、ここはタグでしか動かない
        stage('Install check') {
          when { environment name: 'DRY_RUN', value: 'false' }
          options { timeout(time: 10, unit: 'MINUTES') }
          steps {
            sh 'ci/install-check.sh "$VERSION"'
          }
        }
      }
    }
  }
}
