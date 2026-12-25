# 45. Rename the Diagrams tab to C4 and group views by type

Date: 2026-12-25

## Status

Accepted

Amends [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md): the Diagrams tab is the C4 tab.

Amends [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md): a View opens on the C4 page.

Amends [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md): the View menu holds *C4* in place of *Diagrams*.

## Context

The page formerly labeled *Diagrams* lists every **View** in the loaded **Workspace**, including types outside the C4 model such as **Dynamic**, **Deployment**, **Custom**, **Image** and **Filtered** views. A flat list mixes the C4 levels with those other types, and the label *Diagrams* clashes with the application's vocabulary for a drawn **View**.

## Decision

- **C4 tab.** Title the page tab, the View menu item and the Application command *C4*. The page keeps listing every View in the workspace. Keep `--page diagrams` as the command-line page name.
- **Views by type.** Group the view drawer into accordions by View type, in the order each type first appears in the workspace's View list. Label each accordion with its View type and count, and show each View's title and key as a row inside it.
- **Accordion state.** Open the first accordion when a workspace's views appear, and let several accordions stay open at once. Reset the accordion state when the author loads another workspace file.

## Consequences

- The C4 tab groups C4 levels and non-C4 view types without hiding any View.
- The View menu and Command palette name the page C4 alongside its tab.
- Existing `--page diagrams` invocations keep opening the C4 page.
- A workspace with several view types shows type counts and separates unrelated views in the drawer.

## Alternatives considered

- **Show only C4-level views on the C4 page:** hides valid workspace Views and breaks navigation to them.
- **Keep the flat list under the C4 name:** leaves a mixed list where the name suggests one category.
- **Group only into C4 and non-C4 accordions:** hides the individual view types and makes Deployment, Image and Custom views hard to find.
- **Label the tab Views:** describes the contents, but drops the C4 name the architecture reader expects.
- **Close every accordion on load:** hides the current View until the reader expands its type.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md)
- [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md)
- [GLOSSARY.md](../../GLOSSARY.md)
