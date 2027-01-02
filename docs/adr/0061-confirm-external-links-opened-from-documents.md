# 61. Confirm external links opened from documents

Date: 2027-01-02

## Status

Accepted

Amends [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md): external URLs and `mailto:` links in documents no longer open directly.

## Context

Document bodies on the Documentation page and in **Closable tab**s render Markdown links through GPUI Kit's `TextView` and route them through `RepoticsApp::open_markdown_link`. `http://`, `https://` and `mailto:` links currently go straight to `App::open_url`, so a reader can leave Repotics without seeing where the link goes. Other document links stay in Repotics (fragments, relative `.md` files) or open a local file in the OS default application. Existing confirmations use a centered `Dialog`; this confirmation should stay close to the link the reader activated. Ely provides `feedback::ConfirmationCard`, an in-place card with title, body, detail and Cancel/confirm actions but no positioning, scrim, focus trap or Escape handling.

## Decision

- **Scope.** Prompt for every activation of an `http://`, `https://` or `mailto:` link in rendered document bodies on the Documentation page and in **Closable tab**s: workspace documentation sections, workspace ADRs, **Project document**s and **Project ADR**s. Leave fragment links, relative `.md` links, relative non-Markdown local files and non-document surfaces (such as C4 element links and image-view *Open source*) unchanged.
- **Prompt.** Show an Ely `ConfirmationCard` titled `Open external link?`, displaying the exact trimmed URL verbatim and wrapping long URLs, with `Cancel` and a primary `Open link` action. Prompt every time; keep no allowlist or remembered choice.
- **Placement and dismissal.** Render the card as a popup anchored at the activation point: just below the link with an 8 px gap, flipping above when there is not enough room, and clamping horizontally to an 8 px window margin. A full-window transparent click catcher blocks pointer interaction with the page underneath while allowing scroll events to pass through. Clicking outside consumes the click and dismisses the card without activating anything underneath or opening the link. The card also dismisses without opening when the document scrolls, the active document, closable tab or page changes, or the window resizes.
- **Keyboard and focus.** Focus starts on `Cancel`; Tab stays inside the card. Escape cancels, Enter or Space activates only the focused button, and focus returns to where it was before the prompt on every close. Only `Open link` calls `App::open_url`. Global Application commands, palette shortcuts and mode toggles are suppressed while the card is open, matching the existing modal dialogs.
- **ADR conflict.** Amend ADR 41's statement that external URLs and `mailto:` use existing browser behavior: that remains true only after the confirmation. This ADR records the confirmation rather than rewriting ADR 41 in place.

## Consequences

- Readers see the full destination before any external browser or mail client opens.
- Every external link activation takes one additional confirmation; there is no bypass for repeated links.
- A popup near the link can be dismissed by scrolling, resizing or changing documents, consistent with its anchor no longer matching the link.
- Relative local-file links and non-document external links keep their existing behavior.

## Alternatives considered

- **Centered modal dialog:** reuses `Dialog`, but separates the confirmation from the link being inspected; the reader wants the destination next to the link they clicked.
- **Inline message in the document body:** would shift the layout and complicate text selection/rendering; a floating card keeps the document untouched.
- **Use `ConfirmDialog`:** already provides a modal scrim and focus handling, but it is a centered dialog and not the requested `ConfirmationCard`.
- **Remember trusted hosts or URLs:** reduces prompts but silently weakens a safety confirmation; rejected for now.
- **Block scrolling while the popup is open:** keeps the popup anchored without dismissal logic, but readers naturally scroll to inspect or move past a link; dismissing on scroll is less surprising.

## Reference links

- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md)
- [54. Use GPUI Kit TextView for selectable document bodies](0054-use-gpui-kit-text-view-for-selectable-document-bodies.md)
- [GLOSSARY.md](../../GLOSSARY.md)
