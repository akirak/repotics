# 37. Convert DSL workspace files through structurizr-cli

Date: 2026-12-24

## Status

Accepted

## Context

Structurizr authors write workspaces in the DSL, while Renderizr's model reads workspace JSON. The DSL has no layout syntax, and a second DSL parser in Rust would drift from Structurizr's grammar and interpretations. Structurizr's CLI already exports a DSL workspace as JSON.

## Decision

Convert a DSL workspace file to JSON when Renderizr loads it.

- **Tool selection.** Use the command in `STRUCTURIZR_CLI` when set, otherwise `structurizr-cli` on `PATH`. Run `STRUCTURIZR_CLI` as a whole shell command because it may name a wrapper such as `java -jar ...` or a container command.
- **Export.** Run `export -f json -o <temporary directory> -w <DSL file>` from the DSL file's directory so relative `!include` targets resolve. Read the exported `workspace.json`, parse it into the workspace model, and remove the temporary directory after reading.
- **Errors.** A missing tool, nonzero exit, or missing export shows the existing workspace error view with the command's stderr. Do not fall back to a native parser or a previous export.
- **Read-only editing.** Disable edit mode for a DSL-sourced workspace. Saving a layout into a DSL file needs Structurizr's merge behavior and is outside this decision.
- **On demand.** Run the tool only for the selected workspace file, never during project discovery. Discovery lists `.dsl` files without validating them.

## Consequences

- Authors can open DSL workspaces from the Dashboard; JSON workspaces need no Structurizr tools.
- A DSL workspace needs `structurizr-cli` and its runtime on the machine; without it, opening the workspace shows the error view.
- Relative includes resolve because the command runs in the DSL file's directory.
- Every load runs a fresh export, so no converted copy goes stale.
- Layout edits in a DSL workspace cannot be saved.
- A `!include` fragment listed as a workspace match fails conversion when selected, and the error view carries the CLI stderr.

## Alternatives considered

- **Parse DSL natively in Rust:** it would avoid the external tool and its runtime, but duplicate Structurizr's grammar, includes, and plugin behavior.
- **Accept only JSON workspace files:** DSL workspaces would need a manual `structurizr-cli export` step before opening.
- **Require a `workspace.json` beside the DSL:** edit mode could save layouts, but a DSL-only project could not open.
- **Merge layout with `structurizr-cli merge` and save it back:** needed for DSL edit mode, deferred until layout merging and write-back have a design.
- **Cache converted JSON:** stale caches for changed includes would add invalidation work for little benefit when loading happens once per selection.

## Reference links

- [Structurizr CLI](https://docs.structurizr.com/cli/index)
