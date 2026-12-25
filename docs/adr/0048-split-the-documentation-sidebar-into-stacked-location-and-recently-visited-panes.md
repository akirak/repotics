# 48. Split the Documentation sidebar into stacked location and Recently visited panes

Date: 2026-12-26

## Status

Amended

Amended by [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): the Documentation header count follows the workspace ADRs scope filter, and the standalone ADRs page and its sidebar disappear.

Amends [47. Select documentation locations with TreeSelect and remember per-project recent documents](0047-select-documentation-locations-with-tree-select-and-recent-documents.md): the Documentation sidebar's location list and Recently visited list sit in stacked panes with a persisted resizable split, and Recently visited stays visible when empty.

## Context

ADR 47 made the Documentation sidebar one column: the location selector and its list above a **Recently visited** section under a divider, both sharing one scroll area, with the section hidden while empty. Long location lists make the history disappear below the fold, and the two lists cannot be browsed independently.

The glossary's **Documentation location** and **Recently visited** terms cover the two lists. The reader keeps the existing terminology and the single narrow sidebar column; dedicated pane headers would add chrome. Writable application state already lives in `$XDG_DATA_HOME/repotics/` beside `recently-visited.json`, while `config.toml` is read-only **User settings** (ADR 39) and rejects unknown keys.

## Decision

- **Sidebar layout.** Keep the Documentation sidebar one fixed-width column (310px) with the *Documentation* header and its location count, the full-width **TreeSelect** and `Include subfolders` checkbox fixed at the top. Below the toolbar, split the remaining height into two stacked panes: the top pane lists the selected **Documentation location**'s documents, the bottom pane lists **Recently visited**. Each pane scrolls independently. Add no dedicated headers: the top *Documentation* header stays as before, and the bottom pane keeps the existing divider and *Recently visited* header styling.
- **Resize handle.** The divider line above *Recently visited* is the vertical drag handle across the sidebar width, with a row-resize cursor and a wide grab area. Dragging moves the boundary. Add no reset action or double-click affordance.
- **Default, limits and scaling.** On first run the top pane takes 70% and the bottom pane 30% of the area below the toolbar. Persist a ratio so both panes scale with window height. While dragging, each pane stays at least 120px tall; when the sidebar area is shorter than both minima, the divider sits at 50/50.
- **Empty history.** *Recently visited* stays visible when the current **Project** has no visited documents, showing its header and the muted line `No recently visited documents yet`. The pane and resize handle stay present. This reverses ADR 47's hidden-while-empty rule.
- **Persistence.** Store the bottom pane's share application-wide as `recently_visited_share` in `$XDG_DATA_HOME/repotics/documentation-sidebar.json`, falling back to `$HOME/.local/share/repotics/`. A missing, unreadable or invalid file (non-finite or outside 0..1) falls back to 30%; the page writes the file when the reader resizes the panes. It is writable app state, not **User settings**, so `config.toml` stays read-only.
- **Unchanged behavior.** Location selection, the unsaved-layout guard when switching **Workspace file**s, `Include subfolders`, selection highlighting in both panes, **Recently visited** ordering, recording, cap, **Project** scoping and navigation synchronization, the Documentation empty states, the *Documentation* header count (still counting only listed location rows), and the Views and ADRs sidebars stay unchanged.

## Consequences

- The location list and *Recently visited* stay reachable at the same time and scroll independently, with the reader choosing how much of the sidebar each list gets.
- *Recently visited* no longer disappears on first open of a Project, so the sidebar layout stays stable as documents are visited.
- The split position is shared by every Project and survives restarts; deleting the state file restores the 30% default without touching the Project or **Project index**.
- A sidebar area shorter than 240px keeps equal panes rather than collapsing either list.

## Alternatives considered

- **Two side-by-side panes:** would widen the 310px sidebar or squeeze the document, and dedicated pane headers add chrome; stacked panes keep the selector → location list → history reading order inside the single column.
- **Separate headers for both panes:** duplicates the *Documentation* header and count; only *Recently visited* keeps its divider header.
- **Keep the ADR 47 single scroll area:** avoids a resize handle, but long location lists bury history and the two lists cannot scroll independently.
- **Hide *Recently visited* while empty:** avoids an empty pane, but the sidebar jumps when the first document is visited and the pane has to be discovered later.
- **Fixed pixel split or fixed ratio without persistence:** simpler, but panes do not scale with window height and the reader loses the chosen split across Projects and runs.
- **Store the split in `config.toml`:** that file is user-authored, read-only **User settings** (ADR 39) that rejects unknown keys; runtime layout state belongs with writable app state under `$XDG_DATA_HOME`.
- **Store the split per Project beside Recently visited:** contradicts application-wide persistence and duplicates the same visual preference per Project.

## Reference links

- [39. Read user settings from the XDG config home](0039-read-user-settings-from-xdg-config-home.md)
- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [47. Select documentation locations with TreeSelect and remember per-project recent documents](0047-select-documentation-locations-with-tree-select-and-recent-documents.md)
- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/)
- [GLOSSARY.md](../../GLOSSARY.md)
