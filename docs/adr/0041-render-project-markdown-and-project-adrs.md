# 41. Render project Markdown and project ADRs

Date: 2026-12-25

## Status

Amended

Amended by [46. Rename Decisions to ADRs and prefer workspace ADRs](0046-rename-decisions-to-adrs-and-prefer-workspace-adrs.md): the ADRs page shows workspace ADRs when the loaded workspace carries any, otherwise Project ADRs, and drops the separate Project ADRs group.
Amended by [47. Select documentation locations with TreeSelect and remember per-project recent documents](0047-select-documentation-locations-with-tree-select-and-recent-documents.md): the Documentation sidebar replaces the flat Project files group with a location TreeSelect and per-project Recently visited history.
Amended by [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): Project ADRs use the project-root `docs/adr/` convention, render inside Documentation with document headers and front matter metadata, and omit the table of contents.
Amended by [61. Confirm external links opened from documents](0061-confirm-external-links-opened-from-documents.md): External URLs and `mailto:` links in documents show a near-link confirmation with the URL before opening; relative local links keep their existing behavior.
Amends [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md): Project documents and Project ADRs appear without a selected workspace.

## Context

Documentation and Decisions currently contain only the sections and decision records embedded in a loaded **Workspace**. The author also keeps Markdown documents in the **Project**, including architecture decision records under `docs/adr/`. Renderizr should render any Markdown document in the Project, but a document that is an ADR should appear on the Decisions page rather than among documentation sections.

ADR 36 says a Project with no selected workspace file shows only the Dashboard. Project Markdown and project ADRs exist independently of a workspace, so that restriction conflicts with browsing project documents before a workspace loads.

## Decision

Add **Project document**s and **Project ADR**s, independent of a loaded workspace.

- **Project documents.** Every `.md` file under the Project that passes the Project file filter—not hidden, not gitignored under ADR 40's rules, and not inside `.git`, `target` or `node_modules`—is a Project document. Ignore `.markdown` and `.mdx` files. Classify by path only; ignore content and frontmatter. A Project document under any directory named `adr` (case-insensitive, anywhere in the Project, so `docs/adr/` qualifies) is a Project ADR. All other Project documents go to Documentation.
- **Availability.** Amend ADR 36: Documentation and Decisions appear as soon as a Project opens when Project documents or Project ADRs exist, even with no workspace selected or a blank Project. The Dashboard remains available, and workspace documentation sections and workspace decisions are additional when a workspace loads.
- **Documentation page.** Keep the workspace documentation tree unchanged and add a separate **Project files** group after it, listing non-ADR Project documents by project-relative path in a flat sorted list. When no workspace documentation exists, the page shows Project files alone. Render each document with the existing Markdown renderer; use its first H1 as the page title and strip that heading from the body, falling back to the filename when no H1 exists.
- **Decisions page.** Show Project ADRs in a separate **Project ADRs** group rather than merging them into workspace decisions or their scope filter, decision-link resolution or decision graph. Show the page when only Project ADRs exist. Use the same title and heading-stripping rule; show an `ADR N` badge only when the filename begins with a numeric prefix. Render Status and Date metadata as ordinary Markdown body text rather than parsing it into decision fields. Sort numbered Project ADRs by descending number, otherwise by relative path.
- **Links and assets.** Resolve relative images and attachments in Project Markdown against that document's own directory. Resolve relative links to other Markdown files in the app, opening Documentation or Decisions according to the target's classification; heading fragments scroll inside the document. External URLs and `mailto:` use existing browser behavior. Relative links to non-Markdown project files open in the operating system's default application, matching a non-renderable Quick open result. Unresolvable local targets do nothing. Existing workspace-document and workspace-decision links continue to work.
- **Quick open and Project index.** Project documents and Project ADRs are project files in the Project index from ADR 40 and appear in Quick open; activating one opens its Documentation or Decisions page, and ADRs open Decisions.

## Consequences

- Authors can read READMEs, guides and other Markdown files without adding them to the Structurizr workspace.
- Path-based classification puts `docs/adr/` records on Decisions without guessing from titles or metadata; Markdown elsewhere remains Documentation.
- Project ADRs do not participate in workspace decision scope filtering, links or the decision graph, because they are Markdown files, not Structurizr decisions.
- Hidden and gitignored Markdown files stay out of Documentation, Decisions and Quick open.
- Project documents are browsable before any workspace file is selected, amending part of ADR 36.

## Alternatives considered

- **Keep documentation workspace-only:** the author could not read arbitrary project Markdown in Renderizr.
- **Classify only `docs/adr/`:** projects commonly use a top-level `adr/` directory; any `adr` directory is a clearer project convention.
- **Require a numbered filename or frontmatter:** classification would reject valid ADRs that use another naming convention.
- **Merge Project ADRs into workspace decisions:** they lack Structurizr scope, links and decision status, so they would corrupt filtering and decision-graph semantics.
- **Merge Project files into the workspace documentation tree:** the tree follows the workspace model; a separate group keeps project files distinct.
- **Mirror directories as a tree:** a flat relative-path list is sufficient while Quick open handles scale.
- **Keep ADR 36's Dashboard-only rule:** a blank Project with project Markdown would still hide readable documents.

## Reference links

- [36. Open a project before a workspace](0036-open-a-project-before-a-workspace.md)
- [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md)
- [GLOSSARY.md](../../GLOSSARY.md)
