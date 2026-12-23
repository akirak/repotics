# <img src="architecture/docs/assets/logo.svg" alt="Renderizr" height="48">

[![ci](https://img.shields.io/github/actions/workflow/status/FormulaMonks/renderizr/ci.yml?branch=main&label=ci&style=flat-square)](https://github.com/FormulaMonks/renderizr/actions/workflows/ci.yml) [![license](https://img.shields.io/github/license/FormulaMonks/renderizr?style=flat-square)](LICENSE)

Renderizr is a native desktop application in Rust for [Structurizr](https://structurizr.com/) workspaces. It opens a `workspace.json`, draws its views on a GPUI canvas with [FerrumFlow](https://github.com/tu6ge/ferrum-flow), and renders the workspace's documentation and architecture decisions. Edit mode moves a stored layout and saves it back to the file.

```bash
cargo run -- architecture/workspace.json
cargo run -- architecture/workspace.json --page docs --theme dark
cargo run -- architecture/workspace.json --view Container-001 --edit
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.png">
  <img alt="The Big Bank plc container view rendered by Renderizr: a list of views on the left, the diagram and its controls on the right." src="docs/screenshot-light.png">
</picture>

## Development

The crate builds with Cargo; a Nix flake pins the toolchain and the native libraries GPUI needs on Linux.

```bash
cargo test
cargo run -- architecture/workspace.json
```

## Contributing

Bug reports, feature requests and pull requests are all welcome. [CONTRIBUTING.md](CONTRIBUTING.md) has the workflow, and [SUPPORT.md](SUPPORT.md) says where each kind of question goes. Report a security problem privately through [GitHub Security Advisories](https://github.com/FormulaMonks/renderizr/security/advisories/new), never as a public issue; [SECURITY.md](SECURITY.md) has the response timeline.

## License

MIT, see [LICENSE](LICENSE). Copyright (c) 2024-2026 Monks Tech Services. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) lists the bundled components, and [NOTICE](NOTICE) is the short form.
