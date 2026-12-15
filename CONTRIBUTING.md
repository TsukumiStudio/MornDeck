# Contributing

- Issues and pull requests are welcome, in English or Japanese.
- Before a pull request, run what CI runs: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`.
- After changing dependencies, run `python3 packaging/licenses.py` and commit `THIRD_PARTY_LICENSES`.
- Keep public text (READMEs, CHANGELOG, docs, landing page, Homebrew description, UI text, help, code comments) short and direct. Cut filler and generic AI-sounding phrasing; keep steps, numbers, commands and file names.
- MornDeck is released into the public domain under the [Unlicense](LICENSE). By contributing, you dedicate your contribution to the public domain under the same terms.
