# 44. Replace the Dashboard workspace list with a workspace selector

Date: 2026-12-25

## Status

Amended

Amended by [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md): the Workspace overview counts *ADRs*.

Amends [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md): the Dashboard shows a **Workspace overview** and a **Workspace selector** instead of the workspace file list.

## Context

ADR 36 made the Dashboard list a **Project**'s workspace files and rejected putting the workspace selector in the header. The Dashboard now shows the loaded **Workspace**'s overview under the **Header**: page tabs on the left, and the loaded **Workspace**'s name (or the **Project**'s directory name when no workspace is loaded), the overview button and the theme toggle on the right. A file list below the overview duplicates the selector and adds chrome.

## Decision

- **Workspace selector.** On the Dashboard, a combobox chooses the loaded **Workspace file**. Show it when the **Project** has more than one workspace file: inside the Dashboard overview header when a workspace is loaded, and inside the "No workspace selected" placeholder when none is loaded. Hide it when one file auto-loads or the project has no workspace file. Its choices are the project's discovered workspace files, including `!include` DSL fragments, labeled by project-relative path in discovery order. Selecting one loads that workspace and opens its initial page as before. Keep the selector reachable when a workspace load fails, so a reader can choose another file.
- **No file list.** Remove the Dashboard list of workspace files. With a loaded workspace, the Dashboard shows a **Workspace overview**: a header row with the workspace name, truncated description and the selector, then a body with the workspace file path and kind, last modified date, and counts of people, software systems, elements, relationships, **View**s, documentation sections and decisions. With no loaded workspace, show the placeholder and selector. With no workspace file, keep the empty state.
- **Overview dialog.** The **Header**'s overview button opens the **Overview dialog**: the **Workspace overview** when a workspace is loaded, otherwise the **Project overview** listing the project directory path, project document count, project ADR count, and workspace file paths. It keeps the existing single *Close* action and stays distinct from the **About dialog**.

## Consequences

- The Dashboard has one workspace selector instead of a list and a selector.
- Selecting a broken DSL fragment no longer strands the reader in the workspace error view.
- A project with one workspace file opens directly, with no selector.
- The Header no longer shows the workspace description, last modified date or page tabs from the shared title block; the Dashboard overview and page headers carry that information.

## Alternatives considered

- **Keep ADR 36's file list below the overview:** duplicates the selector and adds Dashboard chrome.
- **Put the selector in the application Header:** ADR 36 rejected this, and the Dashboard is the workspace overview page where the choice belongs.
- **Show the selector for a single auto-loaded file:** adds a control with nothing to choose.
- **Hide the selector on a workspace load error:** leaves the reader with no way to choose another file.
- **Keep workspace metadata in the shared Header:** the Header stays small and carries only navigation, identity, overview and theme controls.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [GLOSSARY.md](../../GLOSSARY.md)
