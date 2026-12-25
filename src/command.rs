//! The application command catalog and title filtering.

use ely_gpui_component::navigation::fuzzy;

#[cfg(target_os = "macos")]
pub(crate) const OPEN_DIRECTORY_SHORTCUT: &str = "cmd-o";
#[cfg(not(target_os = "macos"))]
pub(crate) const OPEN_DIRECTORY_SHORTCUT: &str = "ctrl-o";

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
    OpenDirectory,
    QuickOpen,
    Redo,
    SaveLayout,
    ToggleTheme,
    Undo,
    WorkspaceAdrs,
}

impl ApplicationCommand {
    /// Every application command in title order.
    pub(crate) const ALL: [Self; 22] = [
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
        Self::OpenDirectory,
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
            Self::OpenDirectory => "Open directory",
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
            Self::OpenDirectory => Some(OPEN_DIRECTORY_SHORTCUT),
            Self::QuickOpen => Some(QUICK_OPEN_SHORTCUT),
            _ => None,
        }
    }
}

/// Filters commands by title. An empty query keeps the catalog order;
/// otherwise matches are ranked best first, then by title length and title.
pub(crate) fn filter_commands(
    commands: impl IntoIterator<Item = ApplicationCommand>,
    query: &str,
) -> Vec<ApplicationCommand> {
    let query = query.trim();
    if query.is_empty() {
        return commands.into_iter().collect();
    }

    let mut matches: Vec<(ApplicationCommand, i32)> = commands
        .into_iter()
        .filter_map(|command| fuzzy(query, command.title()).map(|fit| (command, fit.score)))
        .collect();
    matches.sort_by(|(left, left_score), (right, right_score)| {
        right_score
            .cmp(left_score)
            .then_with(|| left.title().len().cmp(&right.title().len()))
            .then_with(|| left.title().cmp(right.title()))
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
            filter_commands(ApplicationCommand::ALL, "open dir"),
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
    fn open_directory_and_quick_open_have_shortcuts() {
        let with_shortcuts: Vec<_> = ApplicationCommand::ALL
            .into_iter()
            .filter(|command| command.shortcut().is_some())
            .collect();
        assert_eq!(
            with_shortcuts,
            vec![
                ApplicationCommand::OpenDirectory,
                ApplicationCommand::QuickOpen
            ]
        );
    }
}
