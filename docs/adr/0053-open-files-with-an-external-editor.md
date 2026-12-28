# 53. Open files with an external editor

Date: 2026-12-28

## Status

Accepted

Amends [39. Read user settings from the XDG config home](0039-read-user-settings-from-xdg-config-home.md): **User settings** add an `editor` command-string key.

Amends [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md): the **Edit menu** adds *Open with editor* first and binds it to `ctrl-e` on Linux and `cmd-e` on macOS; the **File menu** adds *Open workspace file with editor* after *Quick open* and before the **Recent menu**.

Amends [52. Slim the document header with chips](0052-slim-the-document-header-with-chips.md): the **Document header** adds an *Open with editor* icon button in both Documentation and **Closable tab**s.

## Context

Repotics renders documents and workspace files without editing them, while authors write their **Project document**s, Markdown ADRs and Structurizr DSL or JSON **Workspace file**s in their own editor. Opening the displayed file from the application avoids copying paths by hand, and desktop users expect the editor command to be configurable once for every **Project**.

Workspace documentation sections and workspace ADRs are embedded in a **Workspace file**, so their source file is the workspace file itself. The loaded workspace is held in memory and Repotics has no file watcher; external edits do not appear until the file is loaded again.

## Decision

- **Editor setting.** Add a top-level `editor` string to **User settings**, loaded at startup alongside `theme`. The value is a command line that may include flags and shell-style quoting, such as `emacsclient -c` or `code --wait`. Precedence is the `editor` setting, then the `EDITOR` environment variable, then none; do not consult `VISUAL` or fall back to the operating system's default application. Treat an empty or whitespace-only value as unset.
- **Launch.** Append the canonical file path as the final argument to the configured command, pass it through the shell on Unix like `STRUCTURIZR_CLI`, set the file's parent directory as cwd, and spawn the editor without blocking the UI. Support no placeholder syntax such as `%s`. The editor runs detached with no terminal, so the command should name a GUI or server-backed editor.
- **Missing editor.** Keep both commands available when a target file exists even with no editor configured; invoking either shows an error **Toast** explaining that `editor` in `config.toml` or `EDITOR` must be set. A nonzero editor exit also shows an error Toast.
- **Current-file command.** Add *Open with editor* as an **Application command** first in the **Edit menu** and in the **Command palette**, bound to `ctrl-e` on Linux and `cmd-e` on macOS. Enable it only while Documentation or a **Closable tab** displays a document; open the Markdown file for a **Project document** or **Project ADR**, and the loaded **Workspace file** for a workspace documentation section or workspace ADR. Disable it on Dashboard and C4.
- **Workspace-file command.** Add *Open workspace file with editor* as an **Application command** in the **File menu** after *Quick open* and before the **Recent menu**, and in the **Command palette**, with no **Shortcut**. Enable it whenever a **Workspace** is loaded, on every page, and open the loaded **Workspace file**. Refuse it with the existing unsaved-layout warning Toast while **Edit mode** has unsaved changes.
- **Document header control.** Add an *Open with editor* icon button using `IconName::Pencil` to the **Document header** controls on both Documentation and Closable tabs. It opens the same source file as *Open with editor* and appears wherever the header renders a document with a source file.
- **No reload.** Launching the external editor is launch-only. Repotics adds no file watcher or automatic reload; external changes apply after the author opens the project or selects the workspace file again. For a DSL workspace, that load runs `structurizr-cli` again as decided by ADR 37.

## Consequences

- Authors edit Markdown, JSON and DSL sources in their preferred external editor from the document header, **Edit menu**, **File menu** or **Command palette**, with *Open with editor* bound to `Ctrl+E` on Linux and `Cmd+E` on macOS.
- The same application command opens a Project Markdown file or its loaded Workspace file, while *Open workspace file with editor* reaches the Workspace file from any page.
- External edits do not update diagrams, documentation or the loaded layout until the project or workspace is loaded again.
- A missing editor configuration is visible as an error Toast rather than silently opening another application.
- `editor` joins `theme` in the read-only user settings file, the **Edit menu** gains *Open with editor* with a **Shortcut**, and the **File menu** gains *Open workspace file with editor*.

## Alternatives considered

- **Fall back to `$VISUAL` or the OS default application:** removes an error path, but hides which editor Repotics will launch and may open a non-editing viewer.
- **Support `%s` placeholders:** allows unusual editor command shapes, but duplicates the path semantics every command already receives as its final argument.
- **Run a terminal editor inside Repotics:** would need an embedded terminal and conflict with the detached launch, while server-backed editors such as `emacsclient` already cover terminal-editor users.
- **Wait for the editor and reload changed files on exit:** gives a tighter round trip, but adds file watching, DSL re-export and unsaved-layout conflict handling beyond this change.
- **One command only:** *Open with editor* cannot reach the Workspace file from C4 or the Dashboard, so a separate globally available Workspace-file command keeps that common action direct.
- **Keep *Open with editor* in the File menu:** groups file commands together, but editing actions belong in the **Edit menu** and the user expects *Open with editor* there with `Ctrl+E`/`Cmd+E`.
- **Name the command *Edit workspace file*:** collides with *Edit layout* and **Edit mode**, which are in-application layout editing, not external file editing.
- **Show the header button only in Closable tabs:** Documentation uses the same **Document header**, so offering the control in both surfaces keeps document actions consistent.
- **Disable the commands when no editor is configured:** hides the action and leaves no pointer to the `editor` setting; an error Toast explains how to configure it.

## Reference links

- [37. Convert DSL workspace files through structurizr-cli](0037-convert-dsl-through-structurizr-cli.md)
- [39. Read user settings from the XDG config home](0039-read-user-settings-from-xdg-config-home.md)
- [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md)
- [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md)
- [52. Slim the document header with chips](0052-slim-the-document-header-with-chips.md)
- [GLOSSARY.md](../../GLOSSARY.md)
