//! The desktop menu tree shared by the native and in-window menu bars.

use crate::command::ApplicationCommand;

/// The platform whose menu bar conventions the tree follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuPlatform {
    MacOs,
    Linux,
}

impl MenuPlatform {
    pub(crate) fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// One entry of a top-level menu or submenu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuEntry {
    Command(ApplicationCommand),
    CommandPalette,
    Quit,
    About,
    Recent,
    Services,
    Separator,
    Submenu {
        title: &'static str,
        items: Vec<MenuEntry>,
    },
}

pub(crate) struct AppMenu {
    pub(crate) title: &'static str,
    pub(crate) items: Vec<MenuEntry>,
}

pub(crate) fn quit_title(platform: MenuPlatform) -> &'static str {
    match platform {
        MenuPlatform::MacOs => "Quit Repotics",
        MenuPlatform::Linux => "Quit",
    }
}

pub(crate) fn about_title(platform: MenuPlatform) -> &'static str {
    match platform {
        MenuPlatform::MacOs => "About Repotics",
        MenuPlatform::Linux => "About",
    }
}

/// The top-level menus for `platform`, in menu bar order.
pub(crate) fn menus(platform: MenuPlatform) -> Vec<AppMenu> {
    let mut menus = Vec::new();
    if platform == MenuPlatform::MacOs {
        menus.push(AppMenu {
            title: "Repotics",
            items: vec![
                MenuEntry::About,
                MenuEntry::Separator,
                MenuEntry::Services,
                MenuEntry::Separator,
                MenuEntry::Quit,
            ],
        });
    }

    let mut file_items = vec![
        MenuEntry::Command(ApplicationCommand::NewWindow),
        MenuEntry::Separator,
        MenuEntry::Command(ApplicationCommand::OpenDirectory),
        MenuEntry::Command(ApplicationCommand::QuickOpen),
        MenuEntry::Command(ApplicationCommand::OpenWorkspaceFileWithEditor),
        MenuEntry::Recent,
        MenuEntry::Separator,
        MenuEntry::Command(ApplicationCommand::SaveLayout),
        MenuEntry::Command(ApplicationCommand::DiscardChanges),
    ];
    if platform == MenuPlatform::Linux {
        file_items.push(MenuEntry::Separator);
        file_items.push(MenuEntry::Quit);
    }
    menus.push(AppMenu {
        title: "File",
        items: file_items,
    });

    menus.push(AppMenu {
        title: "Edit",
        items: vec![
            MenuEntry::Command(ApplicationCommand::OpenWithEditor),
            MenuEntry::Separator,
            MenuEntry::Command(ApplicationCommand::Undo),
            MenuEntry::Command(ApplicationCommand::Redo),
            MenuEntry::Separator,
            MenuEntry::Command(ApplicationCommand::EditLayout),
            MenuEntry::Command(ApplicationCommand::DoneEditing),
            MenuEntry::Separator,
            MenuEntry::Command(ApplicationCommand::CalculateLayout),
            MenuEntry::Submenu {
                title: "Align",
                items: vec![
                    MenuEntry::Command(ApplicationCommand::AlignLeft),
                    MenuEntry::Command(ApplicationCommand::AlignHorizontalCenters),
                    MenuEntry::Command(ApplicationCommand::AlignRight),
                    MenuEntry::Command(ApplicationCommand::AlignTop),
                    MenuEntry::Command(ApplicationCommand::AlignVerticalCenters),
                    MenuEntry::Command(ApplicationCommand::AlignBottom),
                ],
            },
            MenuEntry::Submenu {
                title: "Distribute",
                items: vec![
                    MenuEntry::Command(ApplicationCommand::DistributeHorizontally),
                    MenuEntry::Command(ApplicationCommand::DistributeVertically),
                ],
            },
            MenuEntry::Separator,
            MenuEntry::Submenu {
                title: "Linear",
                items: vec![MenuEntry::Command(ApplicationCommand::NewIssue)],
            },
        ],
    });

    menus.push(AppMenu {
        title: "View",
        items: vec![
            MenuEntry::Command(ApplicationCommand::Dashboard),
            MenuEntry::Command(ApplicationCommand::Diagrams),
            MenuEntry::Command(ApplicationCommand::Documentation),
            MenuEntry::Command(ApplicationCommand::Linear),
            MenuEntry::Command(ApplicationCommand::WorkspaceAdrs),
            MenuEntry::Command(ApplicationCommand::FindInDocument),
            MenuEntry::Separator,
            MenuEntry::Command(ApplicationCommand::ToggleTheme),
            MenuEntry::CommandPalette,
        ],
    });

    if platform == MenuPlatform::Linux {
        menus.push(AppMenu {
            title: "Help",
            items: vec![MenuEntry::About],
        });
    }
    menus
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands_in(entries: &[MenuEntry]) -> Vec<ApplicationCommand> {
        let mut commands = Vec::new();
        for entry in entries {
            match entry {
                MenuEntry::Command(command) => commands.push(*command),
                MenuEntry::Submenu { items, .. } => commands.extend(commands_in(items)),
                _ => {}
            }
        }
        commands
    }

    #[test]
    fn every_application_command_appears_exactly_once_per_platform() {
        for platform in [MenuPlatform::Linux, MenuPlatform::MacOs] {
            let commands: Vec<ApplicationCommand> = menus(platform)
                .iter()
                .flat_map(|menu| commands_in(&menu.items))
                .collect();
            assert_eq!(commands.len(), ApplicationCommand::ALL.len());
            for command in ApplicationCommand::ALL {
                assert_eq!(
                    commands
                        .iter()
                        .filter(|candidate| **candidate == command)
                        .count(),
                    1,
                    "{command:?} on {platform:?}"
                );
            }
        }
    }

    #[test]
    fn open_with_editor_lives_in_the_edit_menu() {
        for platform in [MenuPlatform::Linux, MenuPlatform::MacOs] {
            let menus = menus(platform);
            let edit = menus.iter().find(|menu| menu.title == "Edit").unwrap();
            let file = menus.iter().find(|menu| menu.title == "File").unwrap();
            assert!(
                edit.items
                    .contains(&MenuEntry::Command(ApplicationCommand::OpenWithEditor))
            );
            assert!(
                !file
                    .items
                    .contains(&MenuEntry::Command(ApplicationCommand::OpenWithEditor))
            );
        }
    }

    #[test]
    fn find_in_document_lives_in_the_view_menu() {
        for platform in [MenuPlatform::Linux, MenuPlatform::MacOs] {
            let menus = menus(platform);
            let view = menus.iter().find(|menu| menu.title == "View").unwrap();
            let edit = menus.iter().find(|menu| menu.title == "Edit").unwrap();
            assert!(
                view.items
                    .contains(&MenuEntry::Command(ApplicationCommand::FindInDocument))
            );
            assert!(
                !edit
                    .items
                    .contains(&MenuEntry::Command(ApplicationCommand::FindInDocument))
            );
        }
    }

    #[test]
    fn new_issue_lives_in_the_edit_menus_linear_submenu() {
        for platform in [MenuPlatform::Linux, MenuPlatform::MacOs] {
            let menus = menus(platform);
            let edit = menus.iter().find(|menu| menu.title == "Edit").unwrap();
            assert!(edit.items.iter().any(|entry| matches!(
                entry,
                MenuEntry::Submenu { title, items }
                    if *title == "Linear"
                        && items
                            .contains(&MenuEntry::Command(ApplicationCommand::NewIssue))
            )));
        }
    }

    #[test]
    fn menus_follow_the_platform_placement() {
        let linux = menus(MenuPlatform::Linux);
        assert_eq!(
            linux.iter().map(|menu| menu.title).collect::<Vec<_>>(),
            ["File", "Edit", "View", "Help"]
        );
        assert_eq!(linux[0].items.last(), Some(&MenuEntry::Quit));
        assert_eq!(linux[3].items, [MenuEntry::About]);
        assert!(linux[2].items.contains(&MenuEntry::CommandPalette));

        let macos = menus(MenuPlatform::MacOs);
        assert_eq!(
            macos.iter().map(|menu| menu.title).collect::<Vec<_>>(),
            ["Repotics", "File", "Edit", "View"]
        );

        assert_eq!(
            macos[0].items,
            [
                MenuEntry::About,
                MenuEntry::Separator,
                MenuEntry::Services,
                MenuEntry::Separator,
                MenuEntry::Quit,
            ]
        );
        assert!(!macos[1].items.contains(&MenuEntry::Quit));
    }
}
