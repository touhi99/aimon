# Contributing

1. Build with `./build.sh`. It builds the `aimon` binary and `AIMon.app` and restarts the LaunchAgent when one is
   installed.
2. Run `./scripts/check` before opening a pull request. It runs rustfmt, clippy, the Rust tests, the Swift build, ruff
   and mypy on the proxy, and a shell syntax check. CI runs the same script.
3. Keep one change per pull request. Code carries no comments; the reason behind a non-obvious rule goes to
   [docs/design.md](docs/design.md).
4. Screenshots use demo data. `docs/development.md` explains how to render them.
