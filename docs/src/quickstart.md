# Quickstart

## 1. Open a project

Pass any repository or directory as a **Project**:

```bash
repotics /path/to/your-project
```

Run `repotics` with no arguments to open the startup wizard, pick a directory through the operating system's directory dialog, or reopen a **Recent project**.

To try Repotics on a complete sample workspace first, clone the repository and open the bundled example:

```bash
repotics examples/renderizr
```

## 2. Browse what Repotics finds

As soon as a **Project** opens, Repotics populates the views that match what is on disk:

- **Documentation**: every non-hidden, non-gitignored `.md` file in the Project appears in the Documentation selector at its directory **Documentation location** as a **Project document**, and Markdown files under the Project root's `docs/adr/` directory appear as **Project ADR**s. A loaded **Workspace** lists its explicit documentation sections under its workspace entry and its ADRs under that entry's *ADRs* child.
- **Workspace ADRs**: When a loaded **Workspace** carries ADRs, activate *Workspace ADRs* from the **View menu** or **Command palette** to open Documentation at the workspace entry's *ADRs* child and clear its documentation scope filter. Workspace ADRs and Project ADRs are both always browsable in Documentation, and Project ADRs have no scope filter.
- **Dashboard and C4**: Repotics recursively finds `workspace.json` and `*.dsl` **Workspace file**s. A single match loads automatically; when several exist, pick one from the **Dashboard** to open **C4** (and edit stored layouts in JSON workspaces).

## 3. Explore inside the app

From there, the workbench surfaces its own navigation and commands:

- **Quick open** (`Ctrl+P` on Linux, `Cmd+P` on macOS): jump to project files, **View**s, documentation sections and ADRs; workspace ADRs open in Documentation at the workspace entry's *ADRs* child and Project ADRs at their project directory location.
- **Command palette** (`Ctrl+Shift+P` on Linux, `Cmd+Shift+P` on macOS): search and run any available **Application command**.
- **New window** (`Ctrl+N` on Linux, `Cmd+N` on macOS): start a new Repotics instance at the startup wizard; opening a project already shown in another instance brings that window to the front instead.
- **Header tabs** (`Ctrl+Tab` / `Ctrl+Shift+Tab` on Linux, `Cmd+Option+Right` / `Cmd+Option+Left` on macOS): cycle through Dashboard, C4, Documentation, Linear when configured, and the open document tabs, wrapping at either end.
- **Close tab** (`Ctrl+W` on Linux, `Cmd+W` on macOS): close the active document tab.
- **Open with editor** (`Ctrl+E` on Linux, `Cmd+E` on macOS): the *Open with editor* icon button in the **Document header**, *Open with editor* in the **Edit menu** or the **Command palette** opens the displayed document's source file; *Open workspace file with editor* in the **File menu** opens the loaded **Workspace file** from any page. Repotics launches the configured editor and does not reload the file, so select the workspace file or reopen the project to see external changes.
- **Menu bar**: **File**, **Edit**, **View** (plus **Help** on Linux or **Repotics** on macOS) list every operation and its availability.
- **User settings**: create `$XDG_CONFIG_HOME/repotics/config.toml` (falling back to `~/.config/repotics/config.toml`) to configure defaults shared across all projects:

  ```toml
  theme = "dark" # "light" (default) or "dark"
  editor = "emacsclient" # Command used by Open with editor; defaults to $EDITOR
  ```

  The `editor` value may include flags, such as `emacsclient -c` or `code --wait`. If it is omitted, Repotics uses `$EDITOR`.

Run `repotics --help` to see startup flags such as `--page` (`adrs` and `decisions` open ADRs in Documentation, `linear` opens the Linear tab when configured), `--view`, `--edit`, `--theme`, and `-w`.
