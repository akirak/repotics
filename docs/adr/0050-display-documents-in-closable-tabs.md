# 50. Display documents in closable tabs

Date: 2026-12-28

## Status

Amended

Amended by [51. Switch between Header tabs with shortcuts](0051-switch-between-header-tabs-with-shortcuts.md): *Next tab* and *Previous tab* Palette commands and platform Shortcuts cycle through every Header tab, and the Header reveals the active tab when it changes.

Amended by [52. Slim the document header with chips](0052-slim-the-document-header-with-chips.md): the document header's *Open in tab* text button becomes an external-link icon button in Documentation, and a workspace documentation section shows a chip naming its workspace file.

Amends [47. Select documentation locations with TreeSelect and remember per-project recent documents](0047-select-documentation-locations-with-tree-select-and-recent-documents.md): a document in a closable tab becomes a sticky entry recorded once instead of moving to the top on every open.
Amends [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): the Header adds a closable tab per open document after Documentation, and Recently visited pins sticky entries for those documents.

## Context

The Header has three fixed page tabs — Dashboard, C4 and Documentation — and every document is read inside Documentation beside its sidebar. Readers return frequently to a small set of reference documents, such as `README.md`, `GLOSSARY.md`, `CONTRIBUTING.md` or architecture notes, and currently have to find each one again through the selector, Quick open or Recently visited. Opening a document also moves it to the top of Recently visited every time, so a few frequently read documents crowd out the rest of the history.

A tab dedicated to one document gives often-read documents a direct reading surface without the Documentation sidebar, while Documentation remains the complete browsing surface. A hardcoded default set covers common reference documents until per-project configuration exists. Recently visited needs explicit sticky rules so a tabbed document has one entry that is recorded once and is not rewritten by later visits.

## Decision

- **Closable tabs in the Header.** Add a **Closable tab** after Documentation for each open document. A closable tab displays one document — a workspace documentation section, a **Project document**, a workspace ADR or a **Project ADR** — without the Documentation sidebar, keeping the document header, rendered body and *On this page* table of contents. The Header strip stays on one line and scrolls horizontally when it overflows; each closable tab has a maximum width with an ellipsized label and a full-label tooltip, and has no tab count cap. No dynamic **Application command**, **Shortcut** or command-line page slug is added for individual tabs.
- **Tab labels.** Project documents and Project ADRs use their file name, with the project-relative path as tooltip and when two labels collide. Workspace documents use their document title, with their workspace file and documentation scope as tooltip.
- **Opening and closing.** The document header inside Documentation gains an *Open in tab* button that opens or switches to the document's closable tab, creating it if needed; no open or close tab button appears in the document header inside a closable tab. Every closable tab has a close button. Closing the active tab returns to Documentation with that document selected; closing an inactive tab keeps the current page. Closing the last closable tab leaves the Dashboard, C4 and Documentation page tabs.
- **Navigation.** Documentation remains the browsing surface: documentation location rows, Quick open, Markdown links and activation targets still open documents in Documentation. Selecting a **Sticky entry** opens its closable tab. A closable tab for a workspace document belongs to its **Workspace file**; activating it loads that workspace file when needed, subject to the unsaved-layout guard. A closable tab is pruned when its document, **Workspace file**, **Workspace file** section or workspace ADR disappears.
- **Default tabs and order.** Root `README.md` and root `GLOSSARY.md` **Project document**s open in closable tabs by default, matching exact project-relative paths case-sensitively. Defaults appear first in the order `README.md`, `GLOSSARY.md`; tabs opened by the reader append in opening order, and a closed tab that is reopened appends at the end. Explicitly closing a default tab remembers it closed for that **Project**; a tab pruned because its file disappeared is not remembered closed and returns if the file reappears. Default tabs track project index refreshes. Per-project configuration of the default set is deferred.
- **Persistence.** Store each Project's open closable tabs, their order and its closed defaults as writable application state under `$XDG_DATA_HOME/repotics`, alongside Recently visited and the Documentation sidebar split, rather than in read-only **User settings**. Remove tabs whose documents no longer exist when persisted state loads or the project refreshes.
- **Sticky entries.** While a document is in a closable tab, its **Recently visited** row is a **Sticky entry**: one entry recorded when the document enters the tab, converting any existing entry in place without duplication. Sticky entries appear above the ordinary rows in closable-tab order, highlighted by color with a theme accent-tinted row background and thin accent left edge in both themes. Later visits never move, duplicate or update a sticky entry. Closing the tab keeps the row as an ordinary entry at its original position in the history. The existing 20-document cap applies to ordinary entries only; sticky entries remain as long as their tab exists.
- **Close tab command.** Add *Close tab* as a **Palette command** — it appears in the **Command palette** when a closable tab is active and never in the **Menu bar**. It closes the current closable tab exactly as its close button does and is unavailable on every other page. Bind it to `cmd-w` on macOS and `ctrl-w` elsewhere; the shortcut does nothing when the command is unavailable and is ignored while the Command palette, Quick open, About dialog or Overview dialog is open.

## Consequences

- Readers reach frequently read documents in one click from the Header and keep Documentation for browsing and MD links.
- Tabbed documents stop churning Recently visited: each has one color-highlighted sticky entry until its tab closes.
- Root `README.md` and `GLOSSARY.md` are available in closable tabs immediately, and closing them stays closed for that Project.
- Open tabs and closed defaults survive restarts and Project switches; deleting the tab state file removes them without changing the Project or its **Project index**.
- Closable tabs for workspace documents can switch the loaded **Workspace file** under the existing unsaved-layout guard, and disappear when their source document disappears.
- *Close tab* is reachable from the Command palette and `cmd-w`/`ctrl-w` without adding menu chrome.

## Alternatives considered

- **Limit closable tabs to Project documents:** workspace documentation sections and ADRs share the same document header and Recently visited history, so supporting all four document types keeps the behavior uniform.
- **Label tabs with the document title:** titles can collide and a document's H1 may name the project rather than the document, so file names identify Project tabs more reliably.
- **Always open a tabbed document in its tab from every navigation path:** would remove Documentation as the universal browsing and sidebar surface and make Location rows, Quick open and links disagree.
- **Put the tab strip inside Documentation:** the Header already owns page switching and a closable tab hides the entire Documentation sidebar.
- **No sticky entries, refreshing history on every visit:** frequent tabbed documents would keep moving to the top and crowd out other documents.
- **Remove the history row when a tab closes:** closing a reading surface should not erase the reader's history; keeping the ordinary row preserves it.
- **Use a pin icon instead of color for sticky entries:** the design marking is color highlighting, so the row uses the theme accent instead of an extra glyph.
- **Make *Close tab* an Application command with a View menu item:** the design keeps the Menu bar unchanged and uses the Command palette as the only command surface for it, hence the **Palette command** term.
- **Bind literal Ctrl-W on every platform:** macOS follows the repo's platform shortcut convention with `cmd-w`.
- **Configure Default tabs per Project now:** defaults cover common reference documents for now and configuration is deferred to a later setting.
- **Wrap the tab strip or cap the number of tabs:** a single-line scrolling strip keeps the Header height stable and preserves tab order without an arbitrary cap.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [39. Read user settings from the XDG config home](0039-read-user-settings-from-xdg-config-home.md)
- [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md)
- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [47. Select documentation locations with TreeSelect and remember per-project recent documents](0047-select-documentation-locations-with-tree-select-and-recent-documents.md)
- [48. Split the Documentation sidebar into stacked location and Recently visited panes](0048-split-the-documentation-sidebar-into-stacked-location-and-recently-visited-panes.md)
- [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md)
- [GLOSSARY.md](../../GLOSSARY.md)
