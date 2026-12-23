# Examples

`renderizr/` is Renderizr's own architecture workspace, kept as the sample project. It is a project directory: `workspace.json` holds the system context, container, component and Mermaid image views, four documentation sections and 35 architecture decisions. `architecture/` holds the Markdown sources for those sections and decisions; `docs/` holds the supporting site documentation, screenshots and logo.

Open the project directory:

```bash
cargo run -- examples/renderizr
```

Open a specific page, view or color scheme, or start in layout edit mode:

```bash
cargo run -- examples/renderizr --page diagrams --theme dark
cargo run -- examples/renderizr --view Container-001 --edit
```

The workspace names three hosted Structurizr themes at `v3.6.0`, embeds its documentation images as data URIs and stores its three image views as `mermaid.ink` URLs.
