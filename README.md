# Repotics

[![ci](https://img.shields.io/github/actions/workflow/status/akirak/repotics/ci.yml?branch=main&label=ci&style=flat-square)](https://github.com/akirak/repotics/actions/workflows/ci.yml) [![license](https://img.shields.io/github/license/akirak/repotics?style=flat-square)](LICENSE)

Bring engineering principles to indie projects. From onboarding to production. A software workbench for making the project sane. A kitchen sink for best practices.

A project companion for developers who want to build software properly, without having to become experts in every aspect of software engineering. A companion to your favorite editor or even Devin, and not a comprehensive ADE that you have to always keep running.

Repotics is a native desktop application in Rust built with GPUI. It opens a project directory, browses project documentation and architecture decisions, finds [Structurizr](https://structurizr.com/) workspace JSON or DSL files, draws their views on a GPUI canvas with [FerrumFlow](https://github.com/tu6ge/ferrum-flow), and edits stored layouts in JSON workspaces.

```bash
cargo run -- .
cargo run -- . --page docs --theme dark
cargo run -- . --view Container-001 --edit
```

## User settings

Repotics reads user settings from `$XDG_CONFIG_HOME/repotics/config.toml` at startup, falling back to `$HOME/.config/repotics/config.toml` when `XDG_CONFIG_HOME` is unset, empty or relative. Set the page theme with a top-level `theme` key:

```toml
theme = "dark"
```

`theme` accepts `light` or `dark`. The `--theme` flag overrides the file. A missing file uses the light default; an unreadable or invalid file logs a warning and uses the default. Unknown keys are rejected.

## Development

The crate builds with Cargo; a Nix flake pins the toolchain and the native libraries GPUI needs on Linux.

```bash
cargo test
cargo run -- .
```

To run the application straight from the flake without entering the dev shell (the first `--` separates Nix options from application arguments):

```bash
nix run . -- .
nix run . -- . --page docs --theme dark
```

## Contributing

Bug reports, feature requests and pull requests are all welcome. [SUPPORT.md](SUPPORT.md) says where each kind of question goes. Report a security problem privately through [GitHub Security Advisories](https://github.com/akirak/repotics/security/advisories/new), never as a public issue; [SECURITY.md](SECURITY.md) has the response timeline.

## License

MIT, see [LICENSE](LICENSE). Copyright (c) 2024-2026 Monks Tech Services; Copyright (c) 2026 Akira Komamura.

