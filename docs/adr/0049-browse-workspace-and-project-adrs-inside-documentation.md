# 49. Browse workspace and Project ADRs inside Documentation

Date: 2026-12-26

## Status

Amended

Amended by [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md): the Header adds a closable tab per open document after Documentation, and Recently visited pins sticky entries for those documents.

Amended by [52. Slim the document header with chips](0052-slim-the-document-header-with-chips.md): the document header replaces its label row with chips for workspace documentation sections, workspace ADRs and Project ADRs, and drops the Project document caption.

Amends [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md): the Header tabs are Dashboard, C4 and Documentation, with Documentation covering ADRs.

Amends [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md): Quick open opens workspace and Project ADRs in Documentation at their location.

Amends [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md): Project ADRs use the project-root `docs/adr/` convention, render inside Documentation with document headers and front matter metadata, and omit the table of contents.

Amends [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md): the View menu drops *ADRs* and adds *Workspace ADRs* after *Documentation*.

Amends [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md): the standalone ADRs page and workspace precedence disappear, and Documentation browses workspace ADRs and Project ADRs together.

Amends [47. Select documentation locations with TreeSelect and remember per-project recent documents](0047-select-documentation-locations-with-tree-select-and-recent-documents.md): a loaded workspace gains an `ADRs` child location, Project ADRs join directory locations, default landing includes ADRs, and Recently visited records ADRs.

Amends [48. Split the Documentation sidebar into stacked location and Recently visited panes](0048-split-the-documentation-sidebar-into-stacked-location-and-recently-visited-panes.md): the Documentation header count follows the workspace ADRs scope filter, and the standalone ADRs page and its sidebar disappear.

## Context

ADRs live behind their own page and Header tab, separate from Documentation. The ADRs page shows workspace ADRs in preference to Project ADRs, so a loaded workspace hides valid Project ADR files, and Project ADRs are discovered under any directory named `adr`. Readers move between documents through the Documentation selector, Quick open and links, and ADRs belong in that same navigation flow.

Workspace ADRs still need their documentation scope and rich metadata, while Project ADRs are Markdown files with directory locations. Both sources also benefit from one document header and front matter rules, and ADRs need consistent metadata and reading behavior wherever they appear.

## Decision

- **Navigation.** Remove the standalone ADRs page, its Header tab and the *ADRs* View menu and Command palette command. Add no ADRs overview page.
- **Workspace ADRs command.** Add the Application command *Workspace ADRs* in the View menu after *Documentation* and in the Command palette, with no Shortcut. Enable it only when the loaded workspace carries at least one ADR and the loaded workspace entry's *ADRs* child is not the active Documentation location. Disable it when no workspace is loaded or the loaded workspace carries no ADRs. Activating it switches to Documentation, selects the loaded workspace entry's *ADRs* child, selects the previously selected ADR when it is still valid and otherwise the first ADR, and clears the scope filter.
- **Header tabs.** Show Dashboard, C4 and Documentation tabs in the Header. Show Documentation when the Project has documentation sections, Project documents, workspace ADRs or Project ADRs.
- **Command line.** Make `--page adrs` and `--page decisions` behave like *Workspace ADRs* when workspace ADRs exist. Otherwise, when Project ADRs exist, open Documentation at the first Project ADR's directory and first ADR. Otherwise, land on Documentation's default page.
- **Quick open and links.** Opening a workspace ADR from Quick open or a Markdown ADR link loads or selects the workspace entry's *ADRs* child. Opening a Project ADR file or link selects its project directory location. Both open Documentation.
- **Default landing.** Land Documentation in the first available of workspace documentation sections, Project documents, workspace ADRs and Project ADRs. When only ADRs exist, prefer the loaded workspace's *ADRs* child and first ADR, then Project ADRs when the workspace carries none or no workspace is loaded.
- **Selector contents.** Keep workspace files as top-level selector entries. An unloaded workspace entry shows no *ADRs* child. Once loaded, the workspace entry always has an *ADRs* child, even with zero ADRs, and shows `No ADRs in this workspace` when the child has no rows. Selecting the workspace entry still lists its explicit documentation sections.
- **Project ADR classification.** Give Project ADRs no dedicated node. Read Project ADRs from the Project root's `docs/adr/` directory by default, matching path components case-insensitively and Markdown files at any depth below. Replace the any-directory-named-`adr` rule, and defer configuring the directory.
- **Project ADR locations.** Treat Project ADRs as documents in their directory locations, with directory selection and `Include subfolders` matching Project documents. Keep ADR row treatment: an `ADR n` badge when available, the title and the path description. Keep `docs/adr` selectable, and keep directories that contain only ADRs in descendants structural.
- **Both sources browsable.** Browse workspace ADRs and Project ADRs always, and remove workspace precedence hiding.
- **Workspace ADR list and scope filter.** Keep workspace ADR rich rows (`ADR n Title`, scope description and status badge) and add a documentation scope filter Select above the ADR rows in the sidebar top pane when the loaded workspace carries more than one documentation scope. Treat the filter as location state for the loaded workspace: persist it across locations and back, reset it on another workspace load, and clear it on navigation to a specific ADR. When the filter hides the selected ADR, select the first visible ADR. Report filtered rows in the Documentation header count. Give Project ADRs no scope filter.
- **Recently visited.** Include workspace ADRs and Project ADRs in Recently visited, deduplicated and pruned by the existing rules. Show the title with its workspace scope or project path, and reopen the matching location and ADR.
- **Document types.** Recognize four document types: workspace documentation sections, Project documents, workspace ADRs and Project ADRs.
- **Front matter.** Parse a leading YAML-style `---` fenced block of flat scalar `key: value` pairs for the keys `title`, `status`, `date` and `adr`. Ignore unknown keys, apply front matter to Project and workspace-embedded Markdown, remove the block from the rendered body, and support no nested YAML.
- **Titles.** For workspace types, prefer the raw workspace title, then front matter `title`, then the first `#` H1 anywhere, then the filename stem. For Project types, prefer front matter `title`, then the first H1 anywhere, then the filename stem. Keep the workspace-provided title separate from the derived fallback. Remove the first H1 from the rendered body whenever it is present, even when a higher-priority title wins.
- **Document header.** Show a label row, an optional metadata badge row and then the title. The label row uses the workspace documentation scope label for workspace types, or `Project document` or `Project ADR` for Project types.
- **Metadata.** Merge each field separately from the workspace, then front matter, then the filename numeric prefix for the ADR number. Show badges for the available ADR number, status and date. A workspace ADR without a status still shows `Draft`; a Project ADR shows a status only when supplied. Front matter status and date may show on any document type.
- **Table of contents.** Show no `On this page` table of contents for workspace ADRs or Project ADRs at any width, with no right rail and no narrow popup. Keep the table of contents for documentation sections and Project documents.

## Consequences

- Documentation holds workspace documentation sections, Project documents, workspace ADRs and Project ADRs, and the Header carries no ADRs tab.
- Workspace ADRs and Project ADRs stay browsable together, so a loaded workspace no longer hides Project ADR files.
- Project ADR discovery uses one predictable `docs/adr/` convention, and Markdown files under other directories become Project documents.
- Front matter supplies titles, status, dates and ADR numbers for both Project and workspace-embedded Markdown, and ADR headers gain consistent metadata badges.
- Workspace ADRs keep their scope filter and rich rows, while Project ADRs follow directory selection and `Include subfolders`.
- ADRs have no table of contents, while documentation sections and Project documents keep theirs.
- `--page adrs` and `--page decisions` keep working and open ADRs in Documentation.
- Readers reach ADRs through the Documentation selector, Quick open, Markdown links and *Workspace ADRs*; there is no separate ADRs overview.
- A loaded workspace with no ADRs shows its *ADRs* child with the `No ADRs in this workspace` empty state, and an unloaded workspace shows no *ADRs* child.

## Alternatives considered

- **Keep the standalone ADRs page and Header tab:** splits ADR reading from Documentation and keeps two navigation surfaces for documents that belong in one selector.
- **Replace the ADRs page with an ADRs overview:** adds another page for now, while the Documentation selector and *Workspace ADRs* already give ADRs a home.
- **Keep workspace precedence over Project ADRs:** hides valid Project ADR files whenever the workspace carries ADRs and contradicts browsing both sources together.
- **Keep any directory named `adr` as a Project ADR:** catches unrelated directories and conflicts with one predictable default convention.
- **Add a Project ADRs selector node:** duplicates Project ADR directory locations that already list Project ADRs.
- **Apply a scope filter to Project ADRs:** Project ADRs have no workspace documentation scope to filter by.
- **Parse nested YAML front matter:** adds a general YAML parser for metadata that needs only flat scalar keys.
- **Keep a table of contents for ADRs:** ADR records are short and the right rail or narrow popup competes with the header metadata.
- **Make the ADR directory configurable now:** defers a setting while the project-root `docs/adr/` convention covers the common layout.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md)
- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md)
- [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md)
- [47. Select documentation locations with TreeSelect and remember per-project recent documents](0047-select-documentation-locations-with-tree-select-and-recent-documents.md)
- [48. Split the Documentation sidebar into stacked location and Recently visited panes](0048-split-the-documentation-sidebar-into-stacked-location-and-recently-visited-panes.md)
- [GLOSSARY.md](../../GLOSSARY.md)
