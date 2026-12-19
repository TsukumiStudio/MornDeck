# Contributing

- Issues and pull requests are welcome, in English or Japanese.
- The Rust backend embeds `app/web/` at build time. Rebuild mdeck after editing the page. The terminal client is in `app/terminal/`, the optional macOS menu in `app/menubar/` and the HTTP protocol in `api/`.
- Before a pull request, run `node --experimental-default-type=module --test app/web/*.test.mjs` (Node 22+), `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`.
- After changing dependencies, run `python3 packaging/licenses.py` and commit `THIRD_PARTY_LICENSES`.
- Keep public text (READMEs, CHANGELOG, docs, landing page, Homebrew description, UI text, help, code comments) short and direct. Cut filler and generic AI-sounding phrasing; keep steps, numbers, commands and file names.
- MornDeck is released into the public domain under the [Unlicense](LICENSE). By contributing, you dedicate your contribution to the public domain under the same terms.
