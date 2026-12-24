# Installation

Run or install Repotics with Nix, or build it from source with Cargo. Linux is the primary supported platform.

## Nix

If you have Nix with flakes enabled, run Repotics directly without installing it:

```bash
nix run github:akirak/repotics -- /path/to/project
```

To install `repotics` into your profile:

```bash
nix profile install github:akirak/repotics
```

> **Binary cache:** `flake.nix` declares `https://akirak.cachix.org` in `nixConfig`. Pass `--accept-flake-config` (or add `akirak.cachix.org` to your trusted substituters) to pull prebuilt binaries instead of compiling locally.

## From source with Cargo

Building from source requires Rust **1.95** or newer.

### Linux (Debian / Ubuntu)

Install the native libraries required by GPUI:

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  libasound2-dev \
  libfontconfig1-dev \
  libfreetype6-dev \
  libx11-dev \
  libxcb1-dev \
  libxcb-render0-dev \
  libxcb-shape0-dev \
  libxcb-xkb-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  libwayland-dev \
  pkg-config
```

Then install directly from Git:

```bash
cargo install --git https://github.com/akirak/repotics --locked
```

Or clone the repository and build locally:

```bash
git clone https://github.com/akirak/repotics.git
cd repotics
cargo build --release --locked
```

Cargo writes the binary to `target/release/repotics`.

### macOS

CI tests Linux builds only. To build from source on macOS, install Rust 1.95 or newer and the Xcode Command Line Tools (`xcode-select --install`), then run the Cargo commands above.

## Optional: Structurizr CLI for `.dsl` workspaces

JSON **Workspace file**s (`workspace.json`) open with no external tools.

To open Structurizr DSL files (`*.dsl`), install [`structurizr-cli`](https://docs.structurizr.com/cli/index) and make it available on `PATH` (or point the `STRUCTURIZR_CLI` environment variable at your wrapper command). The Nix development shell (`nix develop`) already includes `structurizr-cli`.
