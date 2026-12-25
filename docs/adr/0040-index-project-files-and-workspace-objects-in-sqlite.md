# 40. Index project files and loaded workspace objects in SQLite

Date: 2026-12-25

## Status

Amended

Amended by [45. Rename the Diagrams tab to C4 and group views by type](0045-rename-diagrams-tab-to-c4-and-group-views-by-type.md): a View opens on the C4 page.

Amended by [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md): Quick open labels workspace decision records ADRs and keeps Project ADR files selectable.
Amended by [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): Quick open opens workspace ADRs at the workspace's ADRs child location and Project ADRs at their project directory location, all in Documentation.

## Context

Authors navigate a **Project** from its Dashboard, but cannot jump directly to a file, **View**, documentation section or decision from the keyboard. VS Code's quick open suggests a `Ctrl-P`/`Cmd-P` surface for project files, while Renderizr also has workspace objects worth finding.

Renderizr currently discovers only workspace files, has no generic project-file walker and keeps no persistent project index. [ADR 37](0037-convert-dsl-through-structurizr-cli.md) converts a DSL workspace only on demand and rejects caching converted JSON.

## Decision

Introduce **Quick open** and a per-project **Project index**.

- **Quick open.** Add a `Quick open` application command bound to `Ctrl-P` on Linux and `Cmd-P` on macOS. It is distinct from the **Command palette**, which stays bound to `Ctrl-Shift-P`/`Cmd-Shift-P`, and operates only on the current Project; it is unavailable on the wizard. Reuse the Command palette's overlay conventions: fuzzy query, arrow selection, Enter, Escape, click and backdrop dismissal.
- **Results.** Show project files and workspace objects in one flat fuzzy-ranked list, with type labels and relative path or owning workspace file. Match filenames, relative paths, object titles, keys and workspace file names. Use no tabs, sections or VS Code-style query prefixes. An empty query lists all indexed results—files by path, then objects by workspace and title. Selecting a Markdown document opens the Documentation or Decisions page according to its kind; a View opens the Diagrams page on that view; a documentation section or decision opens its page on that item; a non-renderable file opens in the operating system's default application.
- **Project files.** Include every regular file under the Project that is not hidden and not ignored. Skip hidden files and directories always, and skip `.git`, `target` and `node_modules` even if a rule negates them. Read `.gitignore` files inside the Project and apply Git's ignore semantics: nested files, pattern order, negation and directory-only rules. Require no Git repository and read no parent-directory `.gitignore`, `.git/info/exclude` or global Git excludes. This filter governs Quick open, Project documents and the Project index. Workspace-file discovery keeps ADR 36's filter, and a discovered workspace file stays in Quick open and the index even when gitignored.
- **Workspace objects.** Index Views, documentation sections and decisions from every workspace file Renderizr has loaded at least once. Do not index elements or relationships, which have no single destination. An unopened workspace file appears as a file result only; selecting an object from another workspace file loads that workspace first, subject to the existing unsaved-layout guard. Hide cached objects while their workspace file no longer matches the indexed size and modification time; refresh them only after a successful load. Never run `structurizr-cli` or parse unopened workspaces just to build the index, preserving ADR 37.
- **Activation.** Selecting a workspace file loads it and preserves the current content page (Documentation, Decisions or Diagrams) when the new workspace supports it; otherwise it chooses the existing initial-page fallback. Selecting the already-loaded workspace file only dismisses Quick open. Switching remains subject to the unsaved-layout guard.
- **Storage.** Keep one SQLite database per Project at `$XDG_DATA_HOME/renderizr/project-cache/<stable hash of canonical project path>.sqlite`, using ADR 36's fallback to `$HOME/.local/share/renderizr/` when XDG data home is unset, empty or relative. Store the canonical Project path in the database. Create no path override flag or environment variable.
- **Index contents.** Store file metadata (relative path, kind, size and modification time) and workspace-object metadata (type, title, key, owning workspace file and destination). Store no Markdown bodies, full workspace JSON, converted DSL output, layouts or rendered diagrams. Project files remain the source of truth; deleting the Project index loses no project data.
- **Refresh.** Do not watch the filesystem continuously. Refresh incrementally by size and modification time in the background when a Project opens, whenever Quick open opens and after a workspace loads. Show cached results immediately and update them live when refresh completes; a cold or missing index shows an indexing state until the first file walk completes. Refresh workspace-object entries only after a successful workspace load.
- **Failures and cleanup.** Rebuild silently when the database schema mismatches or corruption is recoverable. If the index cannot be opened or written, or a rebuild fails, continue with an in-memory index, log to stderr and show one warning toast per session. Prune databases whose recorded Project directory no longer exists at application startup; moving or renaming a Project creates a new index and leaves the old one to be pruned.

## Consequences

- Authors can reach project files and loaded workspace objects from one keyboard surface without changing the Command palette.
- A generated `workspace.json` remains reachable even when it is gitignored, while ignored build output and hidden files stay out of Quick open.
- A Project with unopened DSL workspaces gains object entries only after those workspaces have loaded once, so Quick open never triggers external conversion.
- The SQLite database is disposable derived data under the XDG data directory, consistent with recent project and workspace stores.
- Workspace-file discovery and selection remain governed by ADR 36.

## Alternatives considered

- **Reuse the Command palette:** it lists Application commands; mixing files and workspace objects would blur two distinct surfaces and overload `Ctrl-Shift-P`.
- **Index every workspace file eagerly:** this would require running `structurizr-cli` during project open, contradict ADR 37, and fail when the tool is absent.
- **Include Elements and Relationships:** neither has a single destination page to open.
- **Prefix modes or separate tabs:** a unified ranked list is simpler and matches the single `Ctrl-P` surface.
- **Cache source files or parsed workspaces:** duplicating project content creates stale data and revives the converted-JSON cache ADR 37 rejects.
- **Store the index in JSON or one global database:** JSON needs full rewrites; one database couples unrelated projects and complicates pruning and concurrent writes.
- **Store under XDG config or cache home:** recent stores already live under XDG data home, and user settings are read-only configuration.
- **Watch the filesystem or refresh synchronously:** a watcher adds lifecycle complexity for little benefit, while synchronous rescans delay Quick open.
- **Keep stale workspace objects visible:** they would point to views, sections or decisions that no longer exist in the workspace file.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [37. Convert DSL workspace files through structurizr-cli](0037-convert-dsl-through-structurizr-cli.md)
- [GLOSSARY.md](../../GLOSSARY.md)
