# 39. Read user settings from the XDG config home

Date: 2026-12-24

## Status

Amended

Amended by [53. Open files with an external editor](0053-open-files-with-an-external-editor.md): **User settings** add an `editor` key.

## Context

Renderizr selects the page theme from `--theme` at startup and remembers no choice between runs. The XDG Base Directory Specification gives per-user configuration its own directory, separate from the data directory where recent projects and recent workspace files live. Structurizr workspaces already carry a `configuration` object with `scope`, so a workspace file does not hold settings for the application.

## Decision

Read user settings from a TOML file under XDG config home at startup.

- **Path.** Read `$XDG_CONFIG_HOME/renderizr/config.toml`. Treat an unset, empty or relative `XDG_CONFIG_HOME` as unset and fall back to `$HOME/.config/renderizr/config.toml`. Add no path override flag or environment variable.
- **Schema.** The first version accepts a top-level `theme` key with `light` or `dark` and rejects unknown keys. A missing file or missing key uses the default light page theme.
- **Precedence.** `--theme` overrides the file, and the file overrides the default. Read the file only at startup.
- **Errors.** An unreadable or invalid file logs a warning to stderr and falls back to the default settings. The application still opens.
- **Read-only.** Renderizr creates no file and writes no changes back when the theme toggle changes the page theme.

## Consequences

- The author can pick a startup page theme once for every project, while the existing toggle stays a session choice.
- Recent projects and recent workspace files stay in `$XDG_DATA_HOME/renderizr/`, so moving them requires amending ADR 36 and ADR 38.
- A malformed file never prevents the application from opening, though its warning goes to stderr.
- Future settings join the same file and extend the schema without a new file location.

## Alternatives considered

- **Store settings under `$XDG_DATA_HOME`:** mixes user configuration with mutable recent lists, which the XDG specification keeps in separate directories.
- **Read settings from the workspace file:** each project would need its own theme, while the choice is per user and the workspace schema belongs to Structurizr.
- **Let the theme toggle write the file:** mutates a user-authored file and adds file creation, serialization and concurrent-edit handling for one toggle.
- **Fail startup on a bad file:** a typo would block opening any project; a warning and the default settings keep the application usable.
- **Ignore unknown keys:** a typo such as `them` would silently fall back to the default; rejecting unknown keys warns the author.
- **Accept a system theme:** the window starts with a light page theme, and a system mode adds platform theme tracking beyond this setting.
- **Add `--config` or `RENDERIZR_CONFIG`:** the XDG path is sufficient for this effort, and an override adds another precedence layer.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [38. Use a menu bar with a File menu](0038-use-a-menu-bar-with-a-file-menu.md)
- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/)
- [GLOSSARY.md](../../GLOSSARY.md)
