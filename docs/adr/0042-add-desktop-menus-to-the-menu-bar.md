# 42. Add desktop menus to the menu bar

Date: 2026-12-25

## Status

Amended

Amended by [45. Rename the Diagrams tab to C4 and group views by type](0045-rename-diagrams-tab-to-c4-and-group-views-by-type.md): the View menu holds *C4* in place of *Diagrams*.

Amended by [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md): the View menu holds *ADRs* in place of *Decisions*.
Amended by [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): the View menu drops *ADRs* and adds *Workspace ADRs* after *Documentation*.

Amended by [53. Open files with an external editor](0053-open-files-with-an-external-editor.md): the Edit menu adds *Open with editor* first and binds it to `ctrl-e` on Linux and `cmd-e` on macOS; the File menu adds *Open workspace file with editor* after *Quick open* and before *Recent*.

Amended by [59. Open a new window as a new application instance](0059-open-a-new-window-as-a-new-application-instance.md): the File menu adds *New window* first, and the application is no longer single-window.

Amends [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md): Quit and the window close button refuse while edit mode has unsaved layout changes.

Amends [38. Use a menu bar with a File menu](0038-use-a-menu-bar-with-a-file-menu.md): the Menu bar holds more menus, with platform-specific definitions, and Quit and About are menu-only operations.

## Context

The Menu bar held only File, with *Open directory* and the Recent menu, while most Application commands appeared only in the Command palette. Authors expect typical desktop menus for mouse access, and the Command palette remains the keyboard path to the same Application commands. ADR 38 deliberately added no application, Edit, View, Window or Help menus and used one menu definition for both platforms. Closing the window quit without checking unsaved layout changes.

## Decision

- **Catalog.** Expose every Application command in the Menu bar, grouped by desktop menus and labeled by its stable title. Keep each command visible and disable it when `is_application_command_available` returns false. The Command palette lists the same available Application commands. Operations outside the catalog, namely *Quit*, *About* and opening the Command palette, never appear in the Command palette.
- **Linux menus.** *File* holds *Open directory*, *Quick open*, *Recent*, *Save layout*, *Discard changes* and *Quit*. *Edit* holds *Undo*, *Redo*, *Edit layout*, *Done editing*, *Calculate layout*, the *Align* submenu (*Align left*, *Align horizontal centers*, *Align right*, *Align top*, *Align vertical centers*, *Align bottom*) and the *Distribute* submenu (*Distribute horizontally*, *Distribute vertically*). *View* holds *Dashboard*, *Diagrams*, *Documentation*, *Decisions*, *Toggle theme* and *Command palette*. *Help* holds *About*. Separate groups with separators: project commands and Quit, Undo and Redo, edit-mode toggles and layout geometry, reader pages and tools.
- **macOS menus.** Start the Menu bar with the Repotics Application menu: *About Repotics*, a separator, *Services*, a separator and *Quit Repotics*. *File*, *Edit* and *View* carry the same items as Linux except *Quit* stays in the Application menu. macOS has no Help menu and no Window menu. Include *Services* through `SystemMenuType::Services`; omit *Hide*, *Hide Others* and *Show All* because GPUI exposes no OS actions for them.
- **Quit.** Bind Quit to `Cmd+Q` on macOS and `Ctrl+Q` on Linux. Refuse Quit with the existing unsaved-layout warning toast while edit mode has unsaved layout changes. Apply the same guard and toast to the window close button through `on_window_should_close`. Keep the rest of the key bindings unchanged; menu rows show the Shortcut bound to their operation.
- **About.** Open the in-window About dialog from *Help* > *About* on Linux and from the Application menu's *About Repotics* on macOS. The dialog shows the name Repotics, the version from `CARGO_PKG_VERSION`, the Cargo description, MIT license and copyright "© 2024–2026 Monks Tech Services; © 2026 Akira Komamura", with one *Close* action. Escape and the scrim close it, Tab stays inside, and focus returns on close. It works on the wizard, the application shell and startup errors.
- **Every screen.** Keep the Menu bar on the wizard, the application shell and startup errors as ADR 38 decided; commands unavailable there stay disabled.

## Consequences

- Mouse users reach every Application command, Quit, About and Command palette from the Menu bar; keyboard users keep the Command palette, existing Shortcuts and Quit.
- The Menu bar structure differs by platform: macOS has the Application menu and no Help menu; Linux has Help and no Application menu.
- Quit and About stay out of the Command palette, so the palette remains the catalog of Application commands.
- The macOS Application menu omits the Hide items that GPUI cannot express.
- Closing the window no longer discards unsaved layout edits; authors see the warning toast instead.

## Alternatives considered

- **Share one menu definition across platforms:** it keeps ADR 38's single definition but puts About and Quit in menus macOS users do not expect.
- **Treat Quit and About as Application commands:** it reuses the catalog and palette path, but adds window operations to the palette and forces availability rules where the operations are always available.
- **Add a Layout menu for edit-mode commands:** it groups layout tools at the top level, but adds a menu desktop users do not expect.
- **Use a flat Edit menu without Align and Distribute submenus:** it removes one level of nesting, but Edit carries thirteen rows.
- **Hide unavailable commands instead of disabling them:** menus shrink and change shape with editor state, hiding where commands live.
- **Guard Quit only and leave the window close button unguarded:** less code, but the close button bypasses the unsaved layout guard.
- **Open About in a separate window:** macOS conventions use a panel, but the application is single-window and already has an in-window dialog pattern.
- **Add standard Shortcuts for Undo, Redo and Save layout:** matches desktop habit, but global chords compete with text fields and the Command palette already covers keyboard access.
- **Show a Save, Discard and Cancel dialog on Quit:** asks the author to decide under a modal; the existing warning-toast guard keeps one convention for leaving a project and quitting.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [38. Use a menu bar with a File menu](0038-use-a-menu-bar-with-a-file-menu.md)
- [GLOSSARY.md](../../GLOSSARY.md)
