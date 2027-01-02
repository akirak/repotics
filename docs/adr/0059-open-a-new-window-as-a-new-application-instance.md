# 59. Open a new window as a new application instance

Date: 2027-01-02

## Status

Accepted

Amends [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md): the File menu adds *New window* first, and the application is no longer single-window.

## Context

Repotics had one window per process and no command to open another window. ADR 42 recorded the application as single-window and gave macOS no Window menu. The command catalog feeds both the Command palette and the Menu bar, so a new window operation available in both places belongs in the **Application command** catalog and the File menu.

GPUI can open another top-level window in the same process, but one process has one app-wide menu bar (`cx.set_menus`) and one Quit scope (`cx.quit`), and all per-user state — recent lists, closable tabs, documentation split and Linear associations — is loaded once at construction and saved as whole files. Starting a separate process for *New window* gives each window its own menus and starts it on the wizard instead.

A project can be opened from several launch paths — `repotics <dir>`, *Open directory*, and the Recent menu — so one project directory must be open in at most one instance at a time.

## Decision

- **Command and Shortcut.** Add *New window* as an Application command, always available on every screen, listed in the Command palette and as the first row of the File menu before a separator and *Open directory*. Bind it to `Cmd+N` on macOS and `Ctrl+N` on Linux.
- **New instance.** *New window* spawns the current executable with no arguments, inheriting the environment and working directory with null standard streams, and reaps the child in a background thread. The new process starts like `repotics` without arguments: the wizard, no project, no lock. Spawn failure shows a danger toast in the current window and leaves it unchanged.
- **One instance per project root.** Key the guard by the canonical project directory. Hold an OS advisory lock (`std::fs::File::try_lock`) on a lock file under `<data_dir>/repotics/locks/`, acquired on every project acquisition: CLI startup before any window opens, and in-app *Open directory*, Recent project and Recent workspace opens. Hold it while the project is displayed; switching projects acquires the new lock before releasing the old one. Wizard instances hold no lock. Without a data directory the guard degrades to none with a warning.
- **Focus handoff.** A locked project hands off to its holder through a per-project Unix-domain socket alongside the lock file (short hashed name, mode `0600`, std only): the requester sends a fixed `focus` line and retries briefly while the holder binds; the holder's listener wakes a foreground task that calls `App::activate(true)` and `Window::activate_window()` on its window. The handoff raises the existing window only, ignores the requester's `-w`, `--page`, `--view` and `--edit` flags, and leaves an in-app current window unchanged apart from a warning toast naming the project; a CLI requester exits `0` without opening a window. Activation is best effort — Wayland and X11 compositors may refuse to raise the window. The handoff check runs before the unsaved-layout guard. If the holder is unreachable, a CLI launch prints an error and exits nonzero without opening a window; an in-app open shows a danger toast and keeps the current state.
- **Shared state.** Concurrent instances keep the existing load-once whole-file stores, accepting last-writer-wins for the global JSON files.

## Consequences

- Authors can open several projects side by side in separate instances, and a project root cannot be displayed by two instances at once.
- A second launch of an already open project brings that project's window to the front instead of opening another window, without applying its navigation flags.
- The File menu changes on both platforms; the application is no longer single-window, superseding that assumption in ADR 42.
- Wayland compositors may show only an attention hint instead of raising the window; the handoff still succeeds.
- Concurrent instances can lose updates in the shared recent, tab, sidebar and Linear association JSON files.

## Alternatives considered

- **Open a second window in the same process:** reuses GPUI windows, but one process has one menu bar and one Quit scope, and every per-window state store would need sharing; rejected.
- **Refuse a second instance for a locked project:** simpler than IPC, but an author launching the same project expects the existing window; rejected.
- **Add an IPC crate or D-Bus:** adds a dependency for one fixed one-way message; std Unix-domain sockets suffice; rejected.
- **PID file for the lock:** needs stale-PID checks and races; OS advisory locks release on exit and crash; rejected.
- **Forward the requester's flags to the existing instance:** mutates another instance's state and needs its unsaved-edit guard; the handoff only focuses; rejected.
- **Request attention when activation is refused:** bounces the macOS Dock icon and needs fallback notifications; activation is best effort; rejected.

## Reference links

- [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md)
- [GLOSSARY.md](../../GLOSSARY.md)
