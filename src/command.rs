//! The application command catalog and title filtering.

use ely_gpui_component::navigation::fuzzy;

#[cfg(target_os = "macos")]
pub(crate) const NEW_WINDOW_SHORTCUT: &str = "cmd-n";
#[cfg(not(target_os = "macos"))]
pub(crate) const NEW_WINDOW_SHORTCUT: &str = "ctrl-n";

#[cfg(target_os = "macos")]
pub(crate) const OPEN_DIRECTORY_SHORTCUT: &str = "cmd-o";
#[cfg(not(target_os = "macos"))]
pub(crate) const OPEN_DIRECTORY_SHORTCUT: &str = "ctrl-o";

#[cfg(target_os = "macos")]
pub(crate) const OPEN_WITH_EDITOR_SHORTCUT: &str = "cmd-e";
#[cfg(not(target_os = "macos"))]
pub(crate) const OPEN_WITH_EDITOR_SHORTCUT: &str = "ctrl-e";

#[cfg(target_os = "macos")]
pub(crate) const FIND_IN_DOCUMENT_SHORTCUT: &str = "cmd-f";
#[cfg(not(target_os = "macos"))]
pub(crate) const FIND_IN_DOCUMENT_SHORTCUT: &str = "ctrl-f";

#[cfg(target_os = "macos")]
pub(crate) const COMMAND_PALETTE_SHORTCUT: &str = "cmd-shift-p";
#[cfg(not(target_os = "macos"))]
pub(crate) const COMMAND_PALETTE_SHORTCUT: &str = "ctrl-shift-p";

#[cfg(target_os = "macos")]
pub(crate) const QUICK_OPEN_SHORTCUT: &str = "cmd-p";
#[cfg(not(target_os = "macos"))]
pub(crate) const QUICK_OPEN_SHORTCUT: &str = "ctrl-p";

#[cfg(target_os = "macos")]
pub(crate) const QUIT_SHORTCUT: &str = "cmd-q";
#[cfg(not(target_os = "macos"))]
pub(crate) const QUIT_SHORTCUT: &str = "ctrl-q";

#[cfg(target_os = "macos")]
pub(crate) const CLOSE_TAB_SHORTCUT: &str = "cmd-w";
#[cfg(not(target_os = "macos"))]
pub(crate) const CLOSE_TAB_SHORTCUT: &str = "ctrl-w";

#[cfg(target_os = "macos")]
pub(crate) const NEXT_TAB_SHORTCUT: &str = "cmd-alt-right";
#[cfg(not(target_os = "macos"))]
pub(crate) const NEXT_TAB_SHORTCUT: &str = "ctrl-tab";

#[cfg(target_os = "macos")]
pub(crate) const PREVIOUS_TAB_SHORTCUT: &str = "cmd-alt-left";
#[cfg(not(target_os = "macos"))]
pub(crate) const PREVIOUS_TAB_SHORTCUT: &str = "ctrl-shift-tab";

/// A user-invokable operation in the command catalog, with one stable title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ApplicationCommand {
    AlignBottom,
    AlignHorizontalCenters,
    AlignLeft,
    AlignRight,
    AlignTop,
    AlignVerticalCenters,
    CalculateLayout,
    Dashboard,
    Diagrams,
    DiscardChanges,
    DistributeHorizontally,
    DistributeVertically,
    Documentation,
    DoneEditing,
    EditLayout,
    FindInDocument,
    Linear,
    NewIssue,
    NewWindow,
    OpenDirectory,
    OpenWithEditor,
    OpenWorkspaceFileWithEditor,
    QuickOpen,
    Redo,
    SaveLayout,
    ToggleTheme,
    Undo,
    WorkspaceAdrs,
}

impl ApplicationCommand {
    /// Every application command in title order.
    pub(crate) const ALL: [Self; 28] = [
        Self::AlignBottom,
        Self::AlignHorizontalCenters,
        Self::AlignLeft,
        Self::AlignRight,
        Self::AlignTop,
        Self::AlignVerticalCenters,
        Self::Diagrams,
        Self::CalculateLayout,
        Self::Dashboard,
        Self::DiscardChanges,
        Self::DistributeHorizontally,
        Self::DistributeVertically,
        Self::Documentation,
        Self::DoneEditing,
        Self::EditLayout,
        Self::FindInDocument,
        Self::Linear,
        Self::NewIssue,
        Self::NewWindow,
        Self::OpenDirectory,
        Self::OpenWithEditor,
        Self::OpenWorkspaceFileWithEditor,
        Self::QuickOpen,
        Self::Redo,
        Self::SaveLayout,
        Self::ToggleTheme,
        Self::Undo,
        Self::WorkspaceAdrs,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::AlignBottom => "Align bottom",
            Self::AlignHorizontalCenters => "Align horizontal centers",
            Self::AlignLeft => "Align left",
            Self::AlignRight => "Align right",
            Self::AlignTop => "Align top",
            Self::AlignVerticalCenters => "Align vertical centers",
            Self::CalculateLayout => "Calculate layout",
            Self::Dashboard => "Dashboard",
            Self::Diagrams => "C4",
            Self::DiscardChanges => "Discard changes",
            Self::DistributeHorizontally => "Distribute horizontally",
            Self::DistributeVertically => "Distribute vertically",
            Self::Documentation => "Documentation",
            Self::DoneEditing => "Done editing",
            Self::EditLayout => "Edit layout",
            Self::FindInDocument => "Find in document",
            Self::Linear => "Linear",
            Self::NewIssue => "New issue (Linear)",
            Self::NewWindow => "New window",
            Self::OpenDirectory => "Open directory",
            Self::OpenWithEditor => "Open with editor",
            Self::OpenWorkspaceFileWithEditor => "Open workspace file with editor",
            Self::QuickOpen => "Quick open",
            Self::Redo => "Redo",
            Self::SaveLayout => "Save layout",
            Self::ToggleTheme => "Toggle theme",
            Self::Undo => "Undo",
            Self::WorkspaceAdrs => "Workspace ADRs",
        }
    }

    pub(crate) fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::NewWindow => Some(NEW_WINDOW_SHORTCUT),
            Self::OpenDirectory => Some(OPEN_DIRECTORY_SHORTCUT),
            Self::OpenWithEditor => Some(OPEN_WITH_EDITOR_SHORTCUT),
            Self::FindInDocument => Some(FIND_IN_DOCUMENT_SHORTCUT),
            Self::QuickOpen => Some(QUICK_OPEN_SHORTCUT),
            _ => None,
        }
    }
}

/// A command that appears only in the Command palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteCommand {
    CloseTab,
    NextTab,
    PreviousTab,
}

impl PaletteCommand {
    /// Every palette command in palette order.
    pub(crate) const ALL: [Self; 3] = [Self::CloseTab, Self::NextTab, Self::PreviousTab];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::CloseTab => "Close tab",
            Self::NextTab => "Next tab",
            Self::PreviousTab => "Previous tab",
        }
    }

    pub(crate) fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::CloseTab => Some(CLOSE_TAB_SHORTCUT),
            Self::NextTab => Some(NEXT_TAB_SHORTCUT),
            Self::PreviousTab => Some(PREVIOUS_TAB_SHORTCUT),
        }
    }
}

/// One row of the Command palette: an application command or a palette command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteEntry {
    Application(ApplicationCommand),
    Palette(PaletteCommand),
}

impl PaletteEntry {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Application(command) => command.title(),
            Self::Palette(command) => command.title(),
        }
    }

    pub(crate) fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::Application(command) => command.shortcut(),
            Self::Palette(command) => command.shortcut(),
        }
    }
}

pub(crate) trait CommandTitle: Copy {
    fn command_title(self) -> &'static str;
}

impl CommandTitle for ApplicationCommand {
    fn command_title(self) -> &'static str {
        self.title()
    }
}

impl CommandTitle for PaletteEntry {
    fn command_title(self) -> &'static str {
        self.title()
    }
}

/// Filters commands by title. An empty query keeps the catalog order;
/// otherwise matches are ranked best first, then by title length and title.
pub(crate) fn filter_commands<T: CommandTitle>(
    commands: impl IntoIterator<Item = T>,
    query: &str,
) -> Vec<T> {
    let query = query.trim();
    if query.is_empty() {
        return commands.into_iter().collect();
    }
    let mut matches: Vec<(T, i32)> = commands
        .into_iter()
        .filter_map(|command| fuzzy(query, command.command_title()).map(|fit| (command, fit.score)))
        .collect();
    matches.sort_by(|(left, left_score), (right, right_score)| {
        right_score
            .cmp(left_score)
            .then_with(|| left.command_title().len().cmp(&right.command_title().len()))
            .then_with(|| left.command_title().cmp(right.command_title()))
    });
    matches.into_iter().map(|(command, _)| command).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_titles_are_alphabetical() {
        assert!(
            ApplicationCommand::ALL
                .windows(2)
                .all(|pair| pair[0].title() < pair[1].title())
        );
    }

    #[test]
    fn empty_query_keeps_catalog_order() {
        assert_eq!(
            filter_commands(ApplicationCommand::ALL, "  "),
            ApplicationCommand::ALL
        );
    }

    #[test]
    fn filtering_is_case_insensitive_fuzzy_and_title_only() {
        assert_eq!(
            filter_commands(ApplicationCommand::ALL, "open directory"),
            vec![ApplicationCommand::OpenDirectory]
        );
        assert_eq!(
            filter_commands(ApplicationCommand::ALL, "ALIGN H CENTERS"),
            vec![ApplicationCommand::AlignHorizontalCenters]
        );
        assert!(filter_commands(ApplicationCommand::ALL, "zzz").is_empty());
    }

    #[test]
    fn ranking_prefers_contiguous_and_word_start_matches() {
        let matches = filter_commands(ApplicationCommand::ALL, "sa");
        assert_eq!(matches.first(), Some(&ApplicationCommand::SaveLayout));
    }

    #[test]
    fn palette_close_tab_filters_with_application_commands() {
        let entries = [
            PaletteEntry::Application(ApplicationCommand::Dashboard),
            PaletteEntry::Palette(PaletteCommand::CloseTab),
        ];
        assert_eq!(
            filter_commands(entries, "close"),
            vec![PaletteEntry::Palette(PaletteCommand::CloseTab)]
        );
        assert_eq!(PaletteCommand::CloseTab.title(), "Close tab");
        assert_eq!(
            PaletteEntry::Palette(PaletteCommand::CloseTab).shortcut(),
            Some(CLOSE_TAB_SHORTCUT)
        );
    }

    #[test]
    fn palette_tab_navigation_commands_have_shortcuts() {
        assert_eq!(
            PaletteCommand::ALL,
            [
                PaletteCommand::CloseTab,
                PaletteCommand::NextTab,
                PaletteCommand::PreviousTab,
            ]
        );
        assert_eq!(PaletteCommand::NextTab.title(), "Next tab");
        assert_eq!(PaletteCommand::PreviousTab.title(), "Previous tab");
        assert_eq!(
            PaletteEntry::Palette(PaletteCommand::NextTab).shortcut(),
            Some(NEXT_TAB_SHORTCUT)
        );
        assert_eq!(
            PaletteEntry::Palette(PaletteCommand::PreviousTab).shortcut(),
            Some(PREVIOUS_TAB_SHORTCUT)
        );
    }

    #[test]
    fn application_commands_with_shortcuts_are_listed_in_catalog_order() {
        let with_shortcuts: Vec<_> = ApplicationCommand::ALL
            .into_iter()
            .filter(|command| command.shortcut().is_some())
            .collect();
        assert_eq!(
            with_shortcuts,
            vec![
                ApplicationCommand::FindInDocument,
                ApplicationCommand::NewWindow,
                ApplicationCommand::OpenDirectory,
                ApplicationCommand::OpenWithEditor,
                ApplicationCommand::QuickOpen
            ]
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn open_with_editor_uses_ctrl_e() {
        assert_eq!(OPEN_WITH_EDITOR_SHORTCUT, "ctrl-e");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn find_in_document_uses_ctrl_f() {
        assert_eq!(FIND_IN_DOCUMENT_SHORTCUT, "ctrl-f");
    }
}
