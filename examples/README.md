# Examples

`big-bank-plc.json` is the Big Bank plc example workspace from the Renderizr documentation. It is a self-contained Structurizr workspace with system landscape, context, container, component, dynamic, deployment and image views.

Open it with the native application:

```bash
cargo run -- examples/big-bank-plc.json
```

Open a specific view, page or color scheme, or start in layout edit mode:

```bash
cargo run -- examples/big-bank-plc.json --view Containers --edit
cargo run -- examples/big-bank-plc.json --page diagrams --theme dark
```

The workspace carries its own element styles and includes a remote image for the image view.

## Archived documentation

`documentation/` holds the documentation and architecture decisions checked out from `e637718` (`v3.6.0`).
