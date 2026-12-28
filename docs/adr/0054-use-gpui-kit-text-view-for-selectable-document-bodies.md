# 54. Use GPUI Kit TextView for selectable document bodies

Date: 2026-12-29

## Status

Accepted

## Context

Repotics renders the document body of Documentation and **Closable tab**s through `ely_documents::MarkdownRenderer`, which draws read-only text with GPUI `StyledText` and `InteractiveText`. That renderer has no text-selection API, and GPUI's plain text elements have no generic selection support either. Readers need to select and copy text from the rendered document body.

GPUI Kit's base `TextView` provides document-wide text selection, Markdown rendering, link and image hooks and custom Markdown plugins. Its `0.8.1` release is built on the same `gpui-pre 0.3.10` runtime as `ely-gpui-component 0.1.1`, so the two can share the window. Newer GPUI Kit releases use the separate official `gpui 0.3.0` crates and cannot interoperate with Ely's `gpui-pre` elements without migrating the whole application.

This dependency is deliberate and temporary: once Ely's `MarkdownRenderer` has sufficient text-selection support and feature parity, Repotics should switch back and drop GPUI Kit.

## Decision

- **Dependency.** Add `gpui-kit = { version = "=0.8.1", default-features = false }` alongside Ely, keeping `gpui-pre 0.3.10` and `ely-gpui-component 0.1.1` unchanged. Use only the `gpui_kit::base` layer: initialize it with `gpui_kit::init(cx)` and render one `TextSelectionLayer` in the window. Do not enable GPUI Kit's component library, assets or theme; Ely remains the component and theme system.
- **Rendered body.** Replace `ely_documents::MarkdownRenderer` with GPUI Kit's base `TextView` in the shared document pane for both Documentation and **Closable tab**s. Keep Ely's `ScrollArea` and `self.doc_scroll` with the existing padding, 860 px max width and scroll reset; render a non-scrollable `TextView` inside it. The **Document header** title, chips and badges, the sidebar, the table of contents, images, diagrams and math remain outside text selection.
- **Selection.** Use TextView's built-in document-wide selection: drag across blocks, double-click for a word, triple-click for a paragraph, Shift-click to extend, table-cell drags clamped to their cell, and `Ctrl/Cmd+A` to select all. Use `SelectionFormat::Plain` so copying produces the rendered text as displayed. Selection survives copying, scrolling and re-rendering; it clears on clicks outside selectable text, on Escape through a document-local handler, and when the displayed document, tab or page changes. `Ctrl/Cmd+C` and `Ctrl/Cmd+A` stay TextView-local keybindings; no Copy or Select All **Application command** is added to the Edit menu or command palette.
- **Theme and code highlighting.** Build a `TextViewStyle` from the active Ely theme — foreground, muted foreground, link, selection, code background, border, heading sizes and weights, monospace family and inline-code colors — and set it explicitly on the TextView. Use `colors.selection` for the selection highlight. Highlight fenced code blocks through `TextView::code_block_highlighter` using Ely's `syntax_fenced` language definitions and syntax palette; rebuild the highlighter when the theme mode changes.
- **Preserved document features.** Route links through `TextView::on_link_click` into the existing Markdown link handler. Resolve relative local images against the document directory through `TextView::image_source`. Register a block plugin that renders `mermaid` fences with Ely's `Diagram`, and inline and block plugins that render LaTeX math with Ely's `Latex`. Reveal headings for the table of contents and `#fragment` links through `TextViewState::reveal_range` and `TextView::on_reveal` moving `doc_scroll`. Accept TextView's defaults for rarer constructs such as the `[toc]` directive, GitHub alert callouts and exact footnote formatting.
- **Table of contents.** Keep the right-rail and narrow-screen popup "On this page" table of contents as small local lists styled from the Ely theme. Clicking an entry or following a heading fragment scrolls the corresponding heading into view. Drop live active-heading tracking and its animated marker for now, because TextView exposes no heading-anchor positions or active-section events.
- **Revisit condition.** Treat GPUI Kit as a stopgap. When Ely's `MarkdownRenderer` provides text selection with sufficient feature parity — links, relative images, code highlighting, Mermaid diagrams, math and heading navigation — replace the GPUI Kit TextView with `MarkdownRenderer` and remove the `gpui-kit` dependency. Upgrading GPUI Kit past the 0.8 series is a separate GPUI runtime migration, not part of this change.

## Consequences

- Readers can select and copy rendered text across the document body on Documentation and Closable tabs, including code blocks and table cells.
- The document area now uses an additional GPUI Kit dependency pinned to the `gpui-pre 0.3.10` generation, with Repotics-owned Markdown plugins and syntax highlighting to bridge feature gaps.
- The right-rail and popup table of contents remain clickable but no longer highlight the active heading while scrolling.
- Rare Markdown constructs and some visual details follow TextView's defaults instead of Ely's `MarkdownRenderer`; the document title and header chrome stay unselectable.
- Removing GPUI Kit later requires replacing the TextView setup, plugins and selection layer wiring once Ely's renderer can take over.

## Alternatives considered

- **Wait for Ely's `MarkdownRenderer` to gain selection:** avoids a second dependency, but blocks selection until the upstream renderer exposes selection; kept as the exit condition instead.
- **Implement a selectable Markdown renderer locally in Repotics:** reuses Ely's parsed blocks but duplicates layout, hit-testing and block rendering and drifts on Ely upgrades; rejected in favour of TextView.
- **Use GPUI Kit 1.2.0:** provides the same TextView, but requires official `gpui 0.3.0` crates that cannot mix with Ely's `gpui-pre 0.3.10` elements; would require migrating the whole application runtime.
- **Enable GPUI Kit's component library and assets:** adds a second theme, keybinding set and icon assets beside Ely; only the base layer is needed.
- **Restrict drag selection to one block:** GPUI Kit's selection is document-wide and exposes no per-block drag limit; standard document-wide selection was preferred over patching the library.
- **Add Copy and Select All Application commands:** would touch the command catalog, menu tests and platform menu placement; the document-local keybindings cover the need for now.
- **Keep Ely `TableOfContents` active tracking:** TextView exposes no heading-anchor positions or scroll events for it, so tracking would depend on internal layout details; dropped for now.
- **Use GPUI Kit's syntect or tree-sitter highlighting:** adds a separate highlighter stack and theme mapping; reusing Ely's syntax palette keeps code blocks consistent with the rest of the application.

## Reference links

- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [49. Browse workspace and project ADRs inside Documentation](0049-browse-workspace-and-project-adrs-inside-documentation.md)
- [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md)
- [52. Slim the document header with chips](0052-slim-the-document-header-with-chips.md)
- [GLOSSARY.md](../../GLOSSARY.md)
