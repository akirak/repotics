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

- **Documentation**: every non-hidden, non-gitignored `.md` file in the project appears as a **Project document**, alongside any documentation sections embedded in a loaded **Workspace**.
- **ADRs**: When a loaded **Workspace** carries ADRs, the ADRs page shows them. Otherwise, Markdown files under any `adr` directory (such as `docs/adr/`) appear as **Project ADR**s.
- **Dashboard and C4**: Repotics recursively finds `workspace.json` and `*.dsl` **Workspace file**s. A single match loads automatically; when several exist, pick one from the **Dashboard** to open **C4** (and edit stored layouts in JSON workspaces).

## 3. Explore inside the app

From there, the workbench surfaces its own navigation and commands:

- **Quick open** (`Ctrl+P` on Linux, `Cmd+P` on macOS): jump to project files, **View**s, documentation sections and ADRs.
- **Command palette** (`Ctrl+Shift+P` on Linux, `Cmd+Shift+P` on macOS): search and run any available **Application command**.
- **Menu bar**: **File**, **Edit**, **View** (plus **Help** on Linux or **Repotics** on macOS) list every operation and its availability.
- **User settings**: create `$XDG_CONFIG_HOME/repotics/config.toml` (falling back to `~/.config/repotics/config.toml`) to configure defaults shared across all projects:

  ```toml
  theme = "dark" # "light" (default) or "dark"
  ```

Run `repotics --help` to see startup flags such as `--page`, `--view`, `--edit`, `--theme`, and `-w`.
