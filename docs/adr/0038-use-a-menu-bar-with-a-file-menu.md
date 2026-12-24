# 38. Use a menu bar with a File menu

Date: 2026-12-24

## Status

Amended

Amended by [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md): the Menu bar holds more menus, with platform-specific definitions, and Quit and About are menu-only operations.

## Context

Renderizr's desktop window has no menu bar. Commands that replace the project live only on the wizard, and the author cannot return to a workspace file without selecting its project again. Desktop applications expose these commands in a menu bar. GPUI draws a native menu bar on macOS through `cx.set_menus`, while on Linux it stores the same menus without drawing them; `ely_gpui_component::menus::MenuBar` draws them inside the window.

The glossary defines a **Project** as a directory, while the wizard and ADR 36 say "Open folder". Recent state holds only projects, so a workspace file inside a multi-workspace project is not directly reachable from the recent entry.

## Decision

Put a **Menu bar** at the top of the application with an initial **File menu**.

- **Menus.** Define the menus once with `cx.set_menus`. macOS shows them in the native menu bar; Linux draws them in a `MenuBar` at the top of the window. Show the menu bar on the wizard, the application shell and startup errors. Initially the only menu is File, with *Open directory* and a **Recent menu**. Add no application, Edit, View, Window or Help menus.
- **Open directory.** Reuse the system directory picker the wizard uses. Any chosen directory opens as a **Project**, including a blank project. When another project is open, the chosen project replaces it. If edit mode has unsaved layout changes, refuse the open with the existing "Save or discard layout changes" warning toast instead of a dialog. Name the command and the wizard button *Open directory*, and name the picker's prompt after a project directory. Add the `Cmd+O` (macOS) or `Ctrl+O` (Linux) accelerator for the same action.
- **Recent menu.** List **Recent project**s first, then **Recent workspace file**s, separated by a menu separator. Show no headings, omit an empty section, and disable the submenu when both sections are empty. Each entry shows the canonical absolute path. Selecting a recent project follows the wizard's recent-project behavior: it opens the project and loads its lone workspace file, if it has one. Selecting a recent workspace file opens the project it was recorded with and loads that file on its default page.
- **Recent workspace files.** Record a workspace file after it loads successfully, whether a project auto-selected a lone file, the Dashboard selected it or the command line named it with `-w`. Store the canonical workspace file paired with the canonical project directory in `$XDG_DATA_HOME/renderizr/recent-workspace-files.json`, falling back to `$HOME/.local/share/renderizr/`. Keep entries newest first, deduplicate by canonical workspace file and cap them at ten, like recent projects. Selecting a missing directory or file removes the entry and shows a warning toast. Prune entries whose project directory or workspace file no longer exists on load.

## Consequences

- Authors reach *Open directory* and recent workspace files from every screen, including before a project opens.
- On macOS the native menu bar contains only File until an application menu is added later.
- A workspace file inside a project with several workspace files opens directly from the Recent menu without returning to the Dashboard.
- Recent workspace files and recent projects remain separate stores and lists, so a removed project also disappears from Recent workspace files once its entries are pruned.
- Refusing to replace a project with unsaved layout changes keeps the existing toast convention and adds no modal dialog.

## Alternatives considered

- **Use only `cx.set_menus`:** the menu bar would be invisible on Linux. Combined with the in-window bar, one menu definition serves both platforms.
- **Draw an in-window menu bar on macOS too:** the native menu bar would also appear, duplicating every command. macOS keeps its native bar.
- **Use section headings:** GPUI's menu model supports actions, separators and submenus only, so headings would require a second menu definition for Linux. A separator keeps the menus identical across platforms.
- **Record only files explicitly chosen from the Dashboard or `-w`:** a project with one workspace file never shows that file in Recent, though opening the project loaded it. Record every successful load.
- **Store only the workspace file path:** reopening needs the project directory the author opened it under, and the file's parent directory may not be that project. Store both paths.
- **Show a Save, Discard and Cancel dialog:** the application already refuses leaving unsaved layout edits with a warning toast. Reusing it avoids a new modal surface.
- **Show only base names:** menus have one line per entry and no description, so base names collide between projects. Canonical paths stay unambiguous.
- **Keep the wizard's "Open folder" wording:** the glossary calls a project a directory, and the requested menu command is *Open directory*. Use one term in the UI.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [37. Convert DSL workspace files through structurizr-cli](0037-convert-dsl-through-structurizr-cli.md)
- [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir-spec/latest/)
- [GLOSSARY.md](../../GLOSSARY.md)
