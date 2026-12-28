# 47. Select documentation locations with TreeSelect and remember per-project recent documents

Date: 2026-12-26

## Status

Amended

Amended by [48. Split the Documentation sidebar into stacked location and Recently visited panes](0048-split-the-documentation-sidebar-into-stacked-location-and-recently-visited-panes.md): the sidebar keeps one column, splits into a resizable location list pane and a Recently visited pane that stays visible when empty, and persists the split under the XDG data directory.
Amended by [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): a loaded workspace gains an `ADRs` child location, Project ADRs join directory locations, default landing includes ADRs, and Recently visited records ADRs.
Amended by [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md): a document in a closable tab becomes a sticky entry recorded once instead of moving to the top on every open.

Amends [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md): the Documentation sidebar replaces the flat Project files group with a location TreeSelect and per-project Recently visited history.

## Context

The Documentation sidebar lists workspace documentation sections and then a flat Project files group of every Project document. The sidebar offers no way to browse Project documents by directory, and its Project files group grows noisy in Projects with many Markdown files. The reader also needs a quick way back to documents already opened in the current Project, whether they come from the Workspace or the Project.

A TreeSelect can present workspace documents and project directories in one control, but it allows every rendered node to be picked and cannot render a description line. Folder selectability, duplicate labels, default landing and history scope need explicit rules so the selector, sidebar list and open document never disagree.

## Decision

- **Sidebar structure and toolbar.** Keep the Documentation header and its count, with the count describing the currently listed location only. Add a toolbar below the header with a full-width TreeSelect and an `Include subfolders` checkbox beneath it. Remove the flat **Project files** group.
- **TreeSelect contents.** List the Project's Structurizr workspace files as top-level nodes in discovery order, keeping a loaded explicit workspace file present, followed by the Project directory tree rooted at the Project root. Every directory that holds a Project document directly or in a descendant stays as a tree node so paths remain visible; directories with no Project documents are omitted. The Project-root node appears whenever the Documentation sidebar renders, even when the Project has no Project documents. Workspace files are listed without their documentation sections in the TreeSelect.
- **Selectability.** Every listed workspace file is selectable because it names a Workspace file. A project directory is selectable only when it directly contains at least one Project document, in both checkbox modes. Directories without a direct Project document stay rendered as structural parents and ignore picks, as does an empty Project root; TreeSelect has no disabled row state.
- **Labels.** Workspace-file nodes use their project-relative path, or the absolute path for a loaded file outside the Project. Project directories use the folder name, appending the project-relative path only when two folder labels collide. The Project root uses the Project directory name.
- **Location lists.** Selecting a workspace file loads that Workspace file when it is not current, subject to the unsaved-layout guard, and lists its explicit documentation sections with the open document highlighted. It keeps the current workspace document when that document belongs to the selected Workspace, otherwise opens its first explicit documentation section; a Workspace file with no explicit documentation leaves the location list empty and shows `No explicit documentation in this workspace` in the pane. Selecting a selectable project directory lists the Project documents directly inside it, or inside it and its subdirectories when `Include subfolders` is checked, in project-relative path order. Rows keep their existing text: workspace title and scope description; Project project-relative path and title description. The open document is highlighted in both its location list and history.
- **Folder selection and `Include subfolders`.** Choosing a folder keeps the open document when the folder contains it under the active mode; otherwise it opens the first listed document. `Include subfolders` defaults unchecked, holds one in-memory session-wide value, is visible but disabled while a workspace-file location is selected, and is never stored on disk. Unchecking it moves the selector to the open Project document's immediate parent directory when the document would otherwise leave the list.
- **Default landing.** Opening Documentation with no current document selects the loaded workspace file and its first explicit documentation section when the loaded Workspace carries documentation. Otherwise it selects the Project root and opens its first direct Project document, or, when the root has no direct document, selects the immediate parent directory of the first Project document in project-relative path order and opens that document. A Project with neither workspace documentation nor Project documents keeps the full-page `No documentation in this project` empty state without a sidebar.
- **Navigation synchronization.** Opening a document outside the sidebar list — from Quick open, a Markdown link, an activation target or a history entry — updates the selector: a workspace document selects its loaded workspace file; a Project document keeps the current directory when it contains the document under the active mode, otherwise selects its immediate parent directory.
- **Recently visited.** Replace the removed Project files group with a **Recently visited** section beneath the location list, hidden while empty. It is scoped to the current Project, persisted under `XDG_DATA_HOME/repotics` keyed by canonical Project path, capped at 20 unique documents, and ordered newest first. Every document shown in the Documentation pane is recorded, including default and folder auto-opens, deduplicated by target: a Workspace section by its Workspace file relative to the Project plus section key, a Project document by its project-relative path. Workspace entries never include **Project ADR**s; selecting one while another Workspace file is loaded loads the recorded Workspace file and then shows that section. Entries whose Workspace file, section or Project document no longer exists are dropped. The open document is always the newest entry.
- **History presentation.** Each row shows the document title with its source detail: the documentation scope for a Workspace section, the project-relative path for a Project document. History is per Project, not app-wide, and does not affect the Documentation header count.

## Consequences

- Readers can switch between Structurizr Workspace files and directories of Project documents from one control, browse deeply nested Project documents with an explicit subfolder option, and see the explicit documentation sections of the selected Workspace file in the sidebar.
- Selecting a Workspace file that has no explicit documentation sections leaves the location list empty and shows an in-pane empty state rather than borrowing Project documents.
- Directories without a direct Project document are visible path nodes but take no selection; picking them does nothing.
- Default Documentation landing records the first displayed document in that Project's history.
- Selecting a Workspace file or Workspace history entry can switch the loaded Workspace file; unsaved layout edits still block the switch.
- Deleting the derived SQLite Project index does not delete Recently visited; deleting a Project document or Workspace file removes its history entries when the Project or history is loaded.
- ADRs are not part of Documentation history; they remain on the ADRs page.

## Alternatives considered

- **Keep the flat Project files group beside a selector:** duplicates Project documents in the sidebar and leaves directory browsing unexplained.
- **Make History app-wide:** conflicts with Project scoping; every entry would need cross-Project navigation and stale-project handling.
- **List workspace documentation sections directly in TreeSelect:** mixes document targets with directory locations and duplicates the sidebar list; selecting a Workspace file and listing its explicit sections in the sidebar keeps both sides of the selector as locations.
- **Always list project directory subtrees:** removes the explicit `Include subfolders` choice and lets a selectable directory disagree with its listed documents.
- **Allow selecting empty directories or the empty Project root:** the selector could show a location with no documents, making the open document disagree with the sidebar location.
- **Flatten intermediate directories without direct documents:** hides Project paths and contradicts staying aligned with the directory tree.

## Reference links

- [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md)
- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md)
- [GLOSSARY.md](../../GLOSSARY.md)
