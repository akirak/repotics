# 36. Open a project before a workspace

Date: 2026-12-24

## Status

Amended

Amended by [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md): Project documents and Project ADRs appear without a selected workspace.

Amended by [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md): Quit and the window close button refuse while edit mode has unsaved layout changes.

Amended by [44. Replace the Dashboard workspace list with a workspace selector](0044-replace-dashboard-workspace-list-with-workspace-selector.md): the Dashboard shows a **Workspace overview** and a **Workspace selector** instead of the workspace file list.

Amended by [45. Rename the Diagrams tab to C4 and group views by type](0045-rename-diagrams-tab-to-c4-and-group-views-by-type.md): the Diagrams tab is the C4 tab.

Amended by [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md): the Decisions tab is the ADRs tab and shows workspace ADRs in preference to Project ADRs.
Amended by [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): the Header tabs are Dashboard, C4 and Documentation, with Documentation covering ADRs.

## Context

Renderizr opened one `workspace.json` named on the command line or found at a default path, so it could not open a directory with no workspace or choose among several workspace files. Authors organize code in a project directory holding zero or more workspace files, and Structurizr authors commonly write `workspace.dsl` rather than `workspace.json`. The Dashboard gives the application a project-level starting page for workspace selection and, later, suggested manual actions.

## Decision

Start the application from a project: a directory containing source code that holds zero or more workspace files.

- **Command line.** `renderizr [PROJECT_DIR] [-w|--structurizr-workspace FILE]`. `-w` resolves relative to the project directory, must exist as a JSON or DSL workspace file, and bypasses discovery. An invalid project path shows the startup error view. An omitted project opens the wizard. `--page dashboard` opens the Dashboard.
- **Wizard.** A single-step startup screen in the main window lists recent projects and offers `Open folder` through the operating system's folder picker. Choosing a folder replaces the wizard with the application shell. Closing the window quits.
- **Recent projects.** Store the list in `$XDG_DATA_HOME/renderizr/recent-projects.json`, falling back to `$HOME/.local/share/renderizr/`, newest first, deduplicated by canonical path, capped at ten, with missing directories pruned on load. Record every successfully opened project. Selecting a missing recent removes it and stays in the wizard.
- **Discovery.** Search the project directory recursively for `workspace.json` and `*.dsl`, skipping hidden directories, `.git`, `target`, and `node_modules`. List every `*.dsl` match, including `!include` fragments. Sort `workspace.json` and `workspace.dsl` first.
- **Selection.** Load exactly one match automatically. With other counts, the Dashboard lists the project's workspace files, and Diagrams, Documentation, and Decisions stay absent until the author selects one from the list. The Dashboard marks the loaded file and switches to another without a restart. Selection is session-only.
- **No workspace selected.** Show only the Dashboard tab and title the header with the project directory name. A project with no workspace file is read-only: no creation control, no reload control, and an empty state on the Dashboard saying the project has no workspace file yet.
- **Blank projects.** The author creates a workspace file outside Renderizr and restarts.

## Consequences

- An author can start from a blank directory and see the Dashboard instead of a load error.
- A project with one workspace file opens directly; a project with several asks the author to pick one each session.
- The Dashboard is the project's home for workspace files and later for suggested manual actions.
- A `!include` fragment appears among workspace matches and shows the workspace error view when selected.
- The recent list is shared across projects in the user's data directory, and a removed project disappears on the next wizard load.
- Discovery ignores generated and dependency directories, so workspace files inside `target` or `node_modules` stay invisible.

## Alternatives considered

- **Keep a workspace file as the only positional argument:** it cannot represent a blank project or a directory holding several workspaces.
- **Default to the current directory when no project is given:** the wizard lets the author open a folder without typing a shell path, while the command line stays explicit.
- **Put the workspace selector in the header:** the Dashboard is already the project-level page and lists matches before one is selected.
- **Open a modal picker for multiple matches:** the Dashboard keeps the list visible and lets the author switch files without a restart.
- **Persist the selected workspace:** a stored path can outlive a renamed or deleted file; a session selection always matches the files on disk.
- **Load the first match when several exist:** it would silently choose among different System Context views or workspaces.
- **Create `workspace.json` from a blank project:** that needs a workspace authoring flow outside this decision.

## Reference links

- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/)
- [GLOSSARY.md](../../GLOSSARY.md)
