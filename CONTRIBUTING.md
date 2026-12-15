# Contributing

- Issues and pull requests are welcome, in English or Japanese.
- Folders: `backend/` is MornDeck (terminal, server, API; Rust), `app/` is MornDeckApp (front ends only; `app/desktop` for Mac, Electron; `app/ios` for iPhone), `api/` describes the HTTP API between them, `packaging/` and `ci/` hold release and test scripts. `backend/ios-web/` is the page the current iPhone app loads; it goes away when that app carries its own.
- MornDeckApp has its own version, [change log](app/desktop/CHANGELOG.md) and `app-v…` tags, and its releases are never marked Latest: `mdeck` looks at the latest release to find its own updates. To release it, run `app/desktop/release.sh build`, then `publish`.
- Before a pull request, run what CI runs: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`.
- After changing dependencies, run `python3 packaging/licenses.py` and commit `THIRD_PARTY_LICENSES`.
- Keep public text (READMEs, CHANGELOG, docs, landing page, Homebrew description, UI text, help, code comments) short and direct. Cut filler and generic AI-sounding phrasing; keep steps, numbers, commands and file names.
- MornDeck is released into the public domain under the [Unlicense](LICENSE). By contributing, you dedicate your contribution to the public domain under the same terms.
