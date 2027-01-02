# 62. Add find in document to documents

Date: 2027-01-02

## Status

Accepted

## Context

Document bodies on the Documentation page and in **Closable tab**s render Markdown through GPUI Kit's `TextView` (ADR 54), inside one shared document pane backed by a single `TextViewState` and scroll handle. Long documentation sections, ADRs and project documents have no way to locate a phrase except scrolling.

Neither `TextView` nor GPUI offers a built-in find bar, and no global binding intercepts `Ctrl/Cmd+F`. `TextViewState` does expose the primitives for an application-driven search: `rendered_text()`, the string plain copy produces (headings and list markers omitted, escapes resolved, blocks separated by newlines), `set_range_highlights()` with `RangeHighlight` backgrounds that paint behind glyphs without changing layout, `reveal_range()` for scrolling a range into view through the existing `on_reveal` hook, and `selected_text()` for prefilling from the document selection. Its documentation states that an application searches `rendered_text` and hands the ranges it finds back.

Repotics's command catalog separates **Application command**s in the Menu bar and **Command palette** from **Palette command**s, platform shortcuts use `cmd-` on macOS and `ctrl-` elsewhere, and the read-only document selection clears when the displayed document, **Closable tab** or page changes. The glossary defines **Collapsed section**s, but the current document renderer does not implement them: GPUI Kit parses `<details>` and `<summary>` as ordinary block containers with no open or closed state, so everything renders expanded.

## Decision

- **Scope.** Add in-page find to rendered document bodies on the Documentation page and in **Closable tab**s, covering workspace documentation sections, workspace ADRs, **Project document**s and **Project ADR**s, one displayed document at a time. Search the visible rendered text of the body: headings, paragraphs, lists, table cells, code block text and visible link labels. **Document header** chrome, the Documentation sidebar, *On this page* TOCs, the copy button, the code language label and hidden source (Mermaid and LaTeX source, Markdown syntax, undisplayed link URLs) stay outside search. Leave the mdBook site under `docs/` untouched.
- **Command and shortcut.** Add *Find in document* as an **Application command**: in the **View menu** after *Workspace ADRs*, in the **Command palette**, bound to `cmd-f` on macOS and `ctrl-f` elsewhere. It is available only while a document is displayed; the Menu bar shows it disabled otherwise and the palette omits it. Add no *Find next* or *Find previous* commands or Shortcuts. The shortcut is ignored while the Command palette, Quick open, a modal dialog or the external-link confirmation is open.
- **Find bar.** Show the **Find bar** as a full-width strip directly below the **Document header** inside the document pane on both surfaces, pushing the document body down while open; closing it restores the layout. The strip holds, left to right: a search icon, a single-line Ely `Input` (clearable; placeholder *Find in document*), the count text (`N of M`, or `No results` for zero matches), previous and next `IconButton`s (`ChevronUp`, `ChevronDown`) disabled when there are no matches, and a close `IconButton` (`X`). Clearing the query keeps the bar open and removes highlights.
- **Matching.** Match case-insensitive literal substrings, live as the reader types, with no regex, whole-word or case toggles; every occurrence in the rendered text counts. Highlight every **Match** through `TextViewState::set_range_highlights` using the active theme's `warning_subtle` background, then paint the current match last with a translucent `warning` background so it reads as current while staying distinct from text selection and the focus ring. On each query change the current match starts at the first match in document order, scrolls into view through the existing reveal path, and Enter or Shift-Enter moves to the next or previous match with wrap-around.
- **Opening, focus and selection.** Opening the bar focuses the query field with its text selected. When the document body has a non-empty single-line selection, prefill the query with it and clear the body selection; otherwise start empty. Escape closes the bar and returns focus to the document; Enter and Shift-Enter cycle matches from the field; clicking or scrolling in the document leaves the bar open, and there is no focus trap. While the query field has focus, suppress the *Command palette*, *Quick open*, *Find in document* (which instead refocuses and selects the query), *Open with editor*, *Close tab*, *Next tab* and *Previous tab* Shortcuts; *Quit*, *New window* and *Open directory* keep their current behavior.
- **Overlays and lifecycle.** Other overlays (Command palette, Quick open, About and Overview dialogs, external-link confirmation, narrow-screen *On this page* popup) leave the Find bar open with its query and highlights: they take focus and restore it on close. Opening the Find bar closes the narrow-screen *On this page* popup. The bar closes on Escape, its close button, or when the displayed document, **Closable tab** or page changes, clearing the query and highlights with no per-document memory. If the displayed document's rendered text changes while the bar is open, re-run the query against the new text and keep the bar open, resetting the current match to the first match when the previous one disappeared.
- **Collapsed sections.** Because the current renderer renders `<details>` content expanded, find searches all rendered text with no collapsed-section handling. If collapsed sections are ever implemented, jumping to a match inside one must open every collapsed section around it, as a heading link already promises in the glossary.

## Consequences

- Readers can locate and step through text in every rendered document on both surfaces without changing the slim **Document header** (ADR 52) or covering document text.
- Find depends on GPUI Kit's `TextViewState` range-highlight and reveal API. GPUI Kit remains a temporary dependency under ADR 54's revisit condition, so replacing `TextView` with Ely's `MarkdownRenderer` must reimplement find or port it to Ely's equivalent.
- A new **Application command** must join the title-ordered catalog, appear once in each platform's menus, and join the catalog's shortcut list; existing catalog and menu invariant tests cover this.
- The glossary gains **Find bar** and **Match**, and the **View menu** entry lists *Find in document*.
- Content inside `<details>` is searchable today because nothing is collapsed; the glossary's **Collapsed section** entry remains ahead of the code.

## Alternatives considered

- **Search the Markdown source instead of rendered text:** matches syntax and hidden sources the reader cannot see, disagrees with what is displayed, and makes highlighting and count confusing.
- **Wait for a built-in TextView find:** GPUI Kit 0.8.1 exposes search primitives but no find bar; building the bar in Repotics avoids a dependency bump and keeps Ely components and theme.
- **Place *Find in document* in the Edit menu:** matches desktop convention, but the glossary frames the Edit menu as file and layout editing and the View menu as reader pages and tools.
- **Floating overlay find bar:** keeps document height fixed, but covers top-right text on narrow layouts and competes with the narrow *On this page* popup; the inline strip never covers text.
- **Highlight matches in the selection/focus blue:** conflicts visually with the existing text-selection wash; warm warning tokens keep find highlights and selection distinguishable in both themes.
- **Start from the nearest match to the current scroll position:** `TextView` exposes no cheap scroll-offset-to-text mapping, and results would depend on where the reader happened to be.
- **Separate Find next/previous Application commands and shortcuts:** Enter and Shift-Enter inside the bar suffice and keep the command catalog small.
- **Regex, whole-word or case-sensitivity toggles:** adds controls and failure modes beyond the reader's need; case-insensitive literal matching covers ordinary lookups.
- **Implement collapsed sections first:** out of scope for search; the rule for matches inside them is recorded above for when they exist.
- **Close the bar when overlays open or the document text changes:** loses the reader's query unnecessarily; keeping it open with re-search is less disruptive.
- **Remember the query per document or across document switches:** selection already clears on document, tab and page changes; resetting find matches that lifecycle.

## Reference links

- [41. Render project Markdown and project ADRs](0041-render-project-markdown-and-project-adrs.md)
- [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md)
- [52. Slim the document header with chips](0052-slim-the-document-header-with-chips.md)
- [54. Use GPUI Kit TextView for selectable document bodies](0054-use-gpui-kit-text-view-for-selectable-document-bodies.md)
- [60. Add copy buttons to code blocks in documents](0060-add-copy-buttons-to-code-blocks-in-documents.md)
- [GLOSSARY.md](../../GLOSSARY.md)
