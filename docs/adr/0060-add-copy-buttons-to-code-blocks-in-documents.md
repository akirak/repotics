# 60. Add copy buttons to code blocks in documents

Date: 2027-01-02

## Status

Accepted

## Context

Document bodies render Markdown through GPUI Kit's `TextView`, which supports selecting text and copying the selection with `Ctrl/Cmd+C`. Copying one whole code block by hand means dragging a selection that starts and ends exactly on the code, and the result includes only the rendered lines. Readers often want to copy a block's source code without the Markdown fences, language label or surrounding prose.

`TextView` exposes `code_block_actions` for per-block controls, and Ely provides `CopyButton`, which writes to the clipboard and shows a temporary confirmation. Repotics owns the TextView integration on the Documentation page and in **Closable tab**s.

## Decision

- Render an always-visible action row at the top-right of every block-level code block in document bodies on the Documentation page and in **Closable tab**s, covering workspace documentation sections, workspace ADRs, **Project document**s and **Project ADR**s. The row shows the language label when present, followed by Ely's `CopyButton`, and code block styling reserves top padding for the row.
- Clicking the button copies `CodeBlock::code()` to the system clipboard: the code text without fences, language label or added trailing newline, keeping indentation and internal line breaks. The button copies the whole block whether or not text is selected. Clicking it clears any active text selection through the shared window text selection layer, as other clicks outside selectable text do, and starts no new selection.
- Apply the controls only to block-level code blocks rendered by `TextView`, including blocks without a language and empty blocks. Inline code spans, Mermaid diagrams and LaTeX blocks carry no copy button. Add no Application command, menu entry or keyboard shortcut.

## Consequences

- Every code block gets a copy button with independent copied feedback per block for about 1.4 seconds.
- Code blocks gain top padding so the action row stays clear of the first code line.
- Clicking a copy button clears any active selection; copying a selection continues to use `Ctrl/Cmd+C`.

## Alternatives considered

- **Copy the selection when one exists inside the block:** makes the button's result depend on selection state, so readers cannot predict whether they get a line or the whole block.
- **Reveal the button only on hover:** `TextView` renders code block actions continuously, so hover-only reveal would require replacing its built-in code block renderer with a custom Markdown block renderer.
- **Copy the raw Markdown with fences:** readers usually paste source code into an editor, where fences are unwanted syntax.
- **Preserve the selection across the button click:** the window text selection layer clears selection on every left press before the button receives the click, and GPUI Kit exposes no API to restore a selection; avoiding the clear would require a fragile capture-phase workaround outside the normal button path.

## Reference links

- [54. Use GPUI Kit TextView for selectable document bodies](0054-use-gpui-kit-text-view-for-selectable-document-bodies.md)
- [GLOSSARY.md](../../GLOSSARY.md)
