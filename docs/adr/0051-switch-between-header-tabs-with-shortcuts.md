# 51. Switch between Header tabs with shortcuts

Date: 2026-12-28

## Status

Accepted

Amends [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md): adds *Next tab* and *Previous tab* as Palette commands and platform Shortcuts that cycle through every Header tab, and reveals the active tab when it changes.

## Context

The Header holds the Dashboard, C4 and Documentation page tabs followed by the open closable document tabs, all in one horizontal tab strip. Moving between them currently requires clicking a tab or running a page command, and reading several documents side by side means repeated pointer trips to the strip. *Close tab* already mirrors its close button through a Palette command and a platform Shortcut, so tab navigation needs matching keyboard behavior.

Tab switching has standard conventions: `ctrl-tab` moves right and `ctrl-shift-tab` moves left on Windows and Linux, while macOS applications use Cmd modifiers. The Safari and Terminal style `Cmd+Shift+]` / `Cmd+Shift+[` arrives in `gpui-pre` as layout-dependent shifted punctuation with Shift cleared, while `Cmd+Option+Right` / `Cmd+Option+Left` is the Chrome and VS Code convention and binds reliably as `cmd-alt-right` / `cmd-alt-left`.

The shortcut also needs explicit rules for which tabs participate, wrapping, overlay gating, the unsaved-layout guard, stale tabs and revealing a tab beyond the visible strip.

## Decision

- **Scope and order.** Cycle through every tab in the Header strip: Dashboard, C4 when shown, Documentation when shown, then every open closable tab in Header order. With no Project open or fewer than two switchable tabs, the operation is unavailable and the shortcut does nothing.
- **Cycle behavior.** *Next tab* moves one position to the right in Header order and *Previous tab* moves one position to the left; both wrap from one end of the strip to the other. Cycling is positional, never most-recently-used, and holding the shortcut repeats one step per key event.
- **Shortcuts.** On macOS bind *Next tab* to `cmd-alt-right` and *Previous tab* to `cmd-alt-left` (`Cmd+Option+Right` / `Cmd+Option+Left`); on Windows and Linux bind them to `ctrl-tab` and `ctrl-shift-tab`. Bindings are globally active regardless of keyboard focus and ignored while the Command palette, Quick open, About dialog or Overview dialog is open, matching *Close tab*. No literal Ctrl-Tab binding is added on macOS.
- **Palette commands.** Add *Next tab* and *Previous tab* as **Palette command**s after *Close tab* in palette order. They appear only in the **Command palette**, never the **Menu bar**, show their **Shortcut**, and are available only when at least two switchable Header tabs exist. They remain invokable from the open Command palette.
- **Activation and guards.** Cycling reuses the existing tab activation paths: page tabs go through the page selection rules and closable tabs go through closable-tab activation. A dirty layout-editing state refuses the switch with the existing warning and leaves the current tab active; switching a closable tab that needs another Workspace file follows the same unsaved-layout guard. A stale closable tab follows the click path: discard it, show the existing warning and stop that keypress on the prior page rather than skipping ahead. Nothing is implicitly saved or discarded.
- **Revealing the active tab.** Whenever the active tab changes, by keyboard cycle, click, page command, Quick open, sticky entry or closing a tab, the Header scrolls horizontally only as far as needed to reveal the active tab fully. The strip does not center tabs and otherwise keeps the reader's manual scroll position until the next active-tab change.
- **Persistence.** Tab cycling does not change the stored closable tabs, their order or closed defaults.

## Consequences

- Readers switch between page tabs and open documents from the keyboard with platform-standard shortcuts.
- *Next tab* and *Previous tab* are discoverable in the Command palette with their shortcuts, without adding menu-bar chrome.
- The active tab is always visible after a switch, even when the tab strip overflows.
- Tab switching follows the same unsaved-layout guard and stale-tab handling as clicking a tab.
- macOS uses a layout-independent Cmd+Option arrow binding rather than shifted bracket punctuation.

## Alternatives considered

- **Cycle only closable document tabs:** the page tabs share the same Header strip and `Role::Tab`, so including every Header tab keeps the strip's keyboard model uniform and lets the reader return to Documentation or Dashboard from the keyboard.
- **Switch in most-recently-used order:** MRU jumps do not match the visible strip order and add hidden state; positional cycling is predictable.
- **Bind literal Ctrl-Tab on every platform:** macOS follows the repository's platform Shortcut convention with Cmd modifiers, as decided for `cmd-w` in ADR 50.
- **Bind `Cmd+Shift+]` / `Cmd+Shift+[` on macOS:** they match Safari and Terminal visually, but `gpui-pre` normalizes shifted punctuation to the shifted character with Shift cleared, so the binding would become layout-dependent `cmd-}` / `cmd-{` rather than a stable bracket shortcut.
- **Require focus in the Header strip:** global shortcuts match *Close tab* and work while reading any page.
- **Skip a stale closable tab in the same keypress:** reusing the activation path preserves the click behavior and avoids announcing or discarding multiple tabs from one keypress.
- **Center or always pin the active tab:** minimal one-shot scrolling reveals the active tab without preventing manual exploration of the rest of the strip.
- **Bind shortcuts without Palette commands:** palette commands make tab navigation discoverable and keep it in the command catalog alongside *Close tab*.

## Reference links

- [42. Add desktop menus to the menu bar](0042-add-desktop-menus-to-the-menu-bar.md)
- [50. Display documents in closable tabs](0050-display-documents-in-closable-tabs.md)
