# Renderizr

[![ci](https://img.shields.io/github/actions/workflow/status/FormulaMonks/renderizr/ci.yml?branch=main&label=ci&style=flat-square)](https://github.com/FormulaMonks/renderizr/actions/workflows/ci.yml) [![license](https://img.shields.io/github/license/FormulaMonks/renderizr?style=flat-square)](LICENSE)

Renderizr is a native desktop application in Rust for [Structurizr](https://structurizr.com/) workspaces. It opens a project directory, finds its workspace JSON or DSL files, draws their views on a GPUI canvas with [FerrumFlow](https://github.com/tu6ge/ferrum-flow), and renders the workspaces' documentation and architecture decisions. Edit mode moves a stored layout in a JSON workspace and saves it back to the file.

```bash
cargo run -- .
cargo run -- . --page docs --theme dark
cargo run -- . --view Container-001 --edit
```

## User settings

Renderizr reads user settings from `$XDG_CONFIG_HOME/renderizr/config.toml` at startup, falling back to `$HOME/.config/renderizr/config.toml` when `XDG_CONFIG_HOME` is unset, empty or relative. Set the page theme with a top-level `theme` key:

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

Bug reports, feature requests and pull requests are all welcome. [SUPPORT.md](SUPPORT.md) says where each kind of question goes. Report a security problem privately through [GitHub Security Advisories](https://github.com/FormulaMonks/renderizr/security/advisories/new), never as a public issue; [SECURITY.md](SECURITY.md) has the response timeline.

## License

MIT, see [LICENSE](LICENSE). Copyright (c) 2024-2026 Monks Tech Services.
