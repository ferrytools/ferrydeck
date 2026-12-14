# Contributing to FerryDeck

Thanks for your interest! FerryDeck is in early development, so the best way to start is to open an issue describing what you would like to change before sending a large pull request.

## Development setup

See [Getting started](README.md#getting-started-development) in the README. In short:

```sh
npm install
npm run tauri dev
```

## Before you open a pull request

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run build
```

CI runs the same checks.

## Guidelines

- **Logic goes into `crates/ferrydeck-core`**, with unit tests. The Tauri layer (`src-tauri`) and the UI (`src`) should stay thin.
- **Never store a secret in plaintext** in the connection model or workspace files. Use the `vault` module or a provider referenced by `Credential`. Do not roll your own crypto.
- **No real infrastructure data** in code, tests, fixtures, screenshots or issues: use `example.com`, `example.org` and the documentation IP ranges `192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`.
- Keep pull requests focused; one topic per PR.
- Code, comments and docs are written in English.

## License

By contributing you agree that your contributions are licensed under the [Apache License 2.0](LICENSE).

## CI runners

Linux and Windows jobs run on GitHub-hosted runners. The macOS job runs on a self-hosted Mac of the ferrytools organization for pushes to `main` and for pull requests from branches of this repository. Pull requests from forks run the macOS job on a GitHub-hosted Mac instead, so code from outside never executes on our own hardware. Workflow runs from first-time and outside contributors additionally require approval by a maintainer.
