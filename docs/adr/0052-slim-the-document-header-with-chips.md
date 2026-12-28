# 52. Slim the document header with chips

Date: 2026-12-28

## Status

Amended

Amended by [53. Open files with an external editor](0053-open-files-with-an-external-editor.md): the document header adds an *Open with editor* icon button on both Documentation and Closable tabs.

Amends [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md): the document header replaces its label row with chips for workspace documentation sections, workspace ADRs and Project ADRs, and drops the Project document caption.

Amends [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md): the document header's *Open in tab* text button becomes an external-link icon button in Documentation, and a workspace documentation section shows a chip naming its workspace file.

## Context

The document header shows a small label row above metadata badges and the title. The label repeats `Project document` for most Project files, and it adds a row of vertical chrome above every document. Long workspace scope labels also compete with the title for attention, and the *Open in tab* text button takes more horizontal space than a single icon.

A chip can carry the same distinguishing context in compact form: which workspace file a documentation section belongs to, which documentation scope a workspace ADR belongs to, or that a file is a Project ADR. A Project document needs no type chip. An icon button with a tooltip matches the other Header controls.

## Decision

- **Header layout.** Show an optional chip and metadata badge row above the title, with no label row. Use header padding of 16 px above and 12 px below while keeping the horizontal padding that aligns the title with the body and keeping the bottom border. Leave the body padding unchanged.
- **Chips.** Show a Neutral chip first in the badge row, before the ADR number, status and date badges: a workspace documentation section shows `workspace:` followed by the Workspace file basename (for example `workspace:myproject.dsl`); a workspace ADR shows its documentation scope label; a Project ADR shows `Project ADR`; a Project document shows no chip.
- **Open in tab control.** In the Documentation document view, show the *Open in tab* action as an external-link icon button with the tooltip `Open in tab`. A Closable tab shows no open control.
- **Surfaces.** Apply the same document header to the Documentation document view and Closable tabs.

## Consequences

- The document title sits closer to the top of the reading surface.
- Project documents carry no type caption, while workspace documentation sections, workspace ADRs and Project ADRs keep a compact identifier chip.
- The Documentation document view trades the *Open in tab* text button for an icon with a hover tooltip.
- The document header keeps one row for a chip and metadata badges and one row for the title.

## Alternatives considered

- **Keep the label row and remove only `Project document`:** leaves an inconsistent row across document types and keeps the extra vertical chrome.
- **Drop every label and chip:** removes useful context that distinguishes workspace documentation sections, workspace ADRs and Project ADRs.
- **Keep the *Open in tab* text button:** takes more header space than an icon button beside the other document controls.

## Reference links

- [49. Browse workspace and Project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md)
- [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md)
- [GLOSSARY.md](../../GLOSSARY.md)
