# 46. Rename Decisions to ADRs and prefer workspace ADRs

Date: 2026-12-25

## Status

Amended

Amended by [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): the standalone ADRs page and workspace precedence disappear, and Documentation browses workspace ADRs and Project ADRs together.

Amends [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md): the Decisions tab is the ADRs tab and shows workspace ADRs in preference to Project ADRs.

Amends [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md): Quick open labels workspace decision records ADRs and keeps Project ADR files selectable.

Amends [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md): the ADRs page shows workspace ADRs when the loaded workspace carries any, otherwise Project ADRs, and drops the separate Project ADRs group.

Amends [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md): the View menu holds *ADRs* in place of *Decisions*.

Amends [44. Replace the Dashboard workspace list with a workspace selector](0044-replace-dashboard-workspace-list-with-workspace-selector.md): the Workspace overview counts *ADRs*.

## Context

Repotics used *Decision* for Structurizr's decision records and for the page that shows them, while the record detail already carried an `ADR` badge. The industry name for the practice is architecture decision records, or ADRs. The page also showed workspace decisions and Markdown Project ADRs together, with Project ADRs in a separate group, mixing two sources that rarely need to appear side by side.

## Decision

- **Naming.** Title the page tab, View menu item and Application command *ADRs*. Rename every user-facing `Decision` or `Decisions` label to `ADR` or `ADRs`, including the page heading, empty state, Workspace overview count, Quick open workspace badge, activation target menu and documentation. Keep `--page adrs` as the command-line page name, keep `decisions` as an alias, and leave Structurizr's `decisions` JSON field, the cached index key `decision` and internal Rust identifiers unchanged.
- **Workspace precedence.** When the loaded Workspace carries ADRs, the ADRs page lists its ADRs and does not show Project ADRs. When the loaded Workspace carries no ADRs, or no workspace is loaded, the page lists Project ADRs discovered from the Project. Remove the separate **Project ADRs** group; the page shows one ADRs list for the active source. The workspace's documentation-scope filter applies only when workspace ADRs are active.
- **Quick open.** Keep Project ADR files in Quick open. Selecting a Project ADR from Quick open opens that ADR's detail even while the loaded Workspace carries ADRs; the ADRs tab's default source remains workspace ADRs.
- **Counts.** The Workspace overview still counts only the loaded Workspace's ADRs and labels the count *ADRs*. The Project overview continues to count Project ADRs.

## Consequences

- The ADRs page shows one source at a time: workspace ADRs when present, otherwise Project ADRs.
- Project ADRs do not appear beside workspace ADRs, and their separate group heading disappears.
- Quick open still finds every Project ADR file, and an explicit selection can open it despite workspace ADRs being active.
- `--page adrs` and `--page decisions` keep working, existing project indexes need no migration, and Structurizr workspaces keep their JSON shape.
- The Workspace overview's *ADRs* count can read zero while the ADRs page shows Project ADRs, because the overview remains scoped to the Workspace.

## Alternatives considered

- **Show both sources with a separate Project ADRs group:** repeats ADRs from two sources and makes the workspace source compete with project files.
- **Hide Project ADR files from Quick open while workspace ADRs are active:** protects one source but removes valid Project files from Quick open.
- **Rename only the tab and menu item:** leaves page headings, badges, counts and documentation using a different name from the tab.
- **Change the slug, Structurizr field, index key or Rust identifiers:** buys terminology consistency by breaking command-line compatibility, stored indexes and workspace parsing.
- **Count whichever source the ADRs page shows in the Workspace overview:** makes the Workspace overview count data outside the Workspace.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md)
- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md)
- [44. Replace the Dashboard workspace list with a workspace selector](0044-replace-dashboard-workspace-list-with-workspace-selector.md)
- [GLOSSARY.md](../../GLOSSARY.md)
