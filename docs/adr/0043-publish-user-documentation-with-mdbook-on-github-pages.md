# 43. Publish user documentation with mdBook on GitHub Pages

Date: 2026-12-25

## Status

Accepted

## Context

Repotics needs published user documentation so prospective users can install the application and open a first Project without reading the repository source. The repository already holds ADRs under `docs/adr/` and `GLOSSARY.md`, and [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md) renders every non-hidden Markdown file in a Project inside Repotics. Repotics exposes its commands, shortcuts and project documentation directly in the workbench, so the published site needs only installation and a quickstart.

## Decision

Publish user documentation to GitHub Pages with mdBook, built through the repository's Nix flake.

- **Generator and layout.** Store the mdBook configuration at `docs/book.toml` and its Markdown sources under `docs/src/`. Ignore generated output at `/docs/book/` in `.gitignore`. Keep `docs/adr/` and `GLOSSARY.md` outside `docs/src/` so they remain repo-internal while Repotics classifies `docs/adr/` as Project ADRs and `docs/src/` as Project documents.
- **Published scope.** Publish three pages (`Introduction`, `Installation` and `Quickstart`) using stock mdBook styling, the `light` default theme, the `coal` dark theme, built-in search and GitHub repository and edit links. Document only working installation paths (Nix flakes with `akirak.cachix.org` and building from source with Cargo, plus optional `structurizr-cli` for `*.dsl` Workspace files), with Linux as the documented platform and a short macOS source-build note. Limit the quickstart to launching a Project, browsing Project documents, Project ADRs and Workspace files, and discovering Quick open, Command palette, Menu bar and User settings.
- **Nix build and checks.** Add `mdbook` to `devShells.default`, expose `packages.docs` scoped to `docs/book.toml` and `docs/src/` via `lib.fileset`, and add `checks.docs = config.packages.docs` so `nix flake check` verifies the documentation build on every pull request.
- **GitHub Pages deployment.** Deploy to `https://akirak.github.io/repotics/` (`site-url = "/repotics/"`) from `.github/workflows/pages.yml` using SHA-pinned official GitHub Pages actions, building the site with `nix build .#docs` on `workflow_dispatch` and on pushes to `main` touching `docs/**`, `flake.nix`, `flake.lock` or `.github/workflows/pages.yml`.
- **Repository README.** Keep `README.md` concise and link to the published site for installation and quickstart instructions.

## Consequences

- Plain Markdown sources under `docs/src/` serve both mdBook and Repotics's own Documentation page when opening this repository.
- Scoping `packages.docs` with `lib.fileset` keeps documentation builds independent of Rust source edits and keeps Rust builds independent of documentation edits.
- Building with `nix build .#docs` shares one pinned `mdbook` version across local shells, pull-request checks and deployment without adding a Node.js toolchain or a third-party mdBook GitHub Action.
- Every installation command on the site works against the repository as published, and the three-page scope stays easy to keep accurate.
- GitHub Pages deployment requires the repository's Pages source to be configured as GitHub Actions.

## Alternatives considered

- **Plain Markdown with GitHub Pages Jekyll:** avoids a dedicated generator step, but provides minimal navigation and search and couples rendering to Jekyll themes.
- **Starlight, VitePress or MkDocs:** offers richer theming, but adds a Node.js or Python toolchain and lockfile for a three-page site.
- **Top-level `manual/` or `site/` directory:** isolates user documentation from `docs/adr/`, but splits repository documentation across two root directories.
- **Publish `docs/adr/` and `GLOSSARY.md` on the site:** exposes contributor records as public HTML, but mixes internal engineering history into user onboarding.
- **Write a full reference manual:** documents every command and Structurizr feature on the web, but duplicates surfaces that Repotics exposes directly through Quick open, Command palette, Menu bar and its documentation browser.
- **Download a standalone `mdbook` binary in `pages.yml`:** runs faster than installing Nix in GitHub Actions, but maintains a second `mdbook` version pin separate from `flake.nix` and `nix flake check`.

## Reference links

- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [GLOSSARY.md](../../GLOSSARY.md)
- [mdBook](https://rust-lang.github.io/mdBook/)
