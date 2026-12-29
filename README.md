# Repotics

[![ci](https://img.shields.io/github/actions/workflow/status/akirak/repotics/ci.yml?branch=main&label=ci&style=flat-square)](https://github.com/akirak/repotics/actions/workflows/ci.yml) [![license](https://img.shields.io/github/license/akirak/repotics?style=flat-square)](LICENSE)

Bring engineering principles to indie projects. From onboarding to production. A software workbench for making the project sane. A kitchen sink for best practices. **Understand your system before you ship it.** Everyone on the same page.

A project companion for developers who want to build software properly, without having to become experts in every aspect of software engineering. A companion to your favorite editor or even Devin, and not a comprehensive ADE that you always have to keep running.

Repotics is a native desktop application in Rust. It opens a project directory, browses project documentation and ADRs, finds [Structurizr](https://structurizr.com/) workspace JSON or DSL files, draws their views on a native canvas, and edits stored layouts in JSON workspaces.

## Documentation

Read the [user documentation](https://akirak.github.io/repotics/) for [installation](https://akirak.github.io/repotics/installation.html) and [quickstart](https://akirak.github.io/repotics/quickstart.html) instructions.

## Development

The crate builds with Cargo; a Nix flake pins the toolchain and the native libraries GPUI needs on Linux.

```bash
cargo test
cargo run -- .
```

To run the application or build the documentation straight from the flake without entering the dev shell (the first `--` separates Nix options from application arguments):

```bash
nix run . -- .
nix build .#docs
```

## Contributing

Bug reports, feature requests and pull requests are all welcome. Report a security problem privately through [GitHub Security Advisories](https://github.com/akirak/repotics/security/advisories/new), never as a public issue.

## Credits

Repotics is based on [Renderizr](https://github.com/FormulaMonks/renderizr).

It builds on [GPUI](https://gpui.rs/) with [Ely](https://elygpui.com/) components and [FerrumFlow](https://github.com/tu6ge/ferrum-flow) for the diagram canvas.

## License

MIT, see [LICENSE](LICENSE). Copyright (c) 2024-2026 Monks Tech Services; Copyright (c) 2026 Akira Komamura.

