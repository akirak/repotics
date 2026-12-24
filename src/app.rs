//! The native GPUI application: window shell, diagram page, documentation and decisions.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use ely_gpui_component::{
    buttons::{Button, ButtonVariant, IconButton, SegmentedControl},
    data_display::{Badge, Tone},
    documents::{Diagram, MarkdownRenderer},
    feedback::{EmptyState, ErrorView, Toast, ToastViewport, Toaster},
    forms::{Choice, Down, Enter, Input, InputEvent, Select, TextInput, Up},
    layout::ScrollArea,
    lists::ListItem,
    menus::MenuBar,
    navigation::{Sections, TableOfContents},
    primitives::{Backdrop, Divider, FocusScope, Icon, IconName, Image as ElyImage, Severity},
    theme::{
        ActiveTheme, ControlSize, Elevation, IconSize, Mode, Radius, TextSize, Theme as ElyTheme,
    },
    typography::KbdCombo,
};
use ferrum_flow::FlowCanvas;
use gpui::{
    Action, AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, FontWeight,
    IntoElement, KeyBinding, KeyDownEvent, Menu, MenuItem, ObjectFit, ParentElement,
    PathPromptOptions, Render, SharedString, Size, Styled, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, div, point, prelude::*, px, size,
};

use crate::{
    command::{
        ApplicationCommand, COMMAND_PALETTE_SHORTCUT, OPEN_DIRECTORY_SHORTCUT, filter_commands,
    },
    diagram::{self, AlignKind, DistributeKind},
    model::{Decision, LoadedWorkspace, ResolvedView},
    project::{self, RecentProjects, RecentWorkspaces, WorkspaceKind},
};

actions!(renderizr, [OpenDirectory, ToggleCommandPalette]);

#[derive(Clone, PartialEq, Action)]
#[action(namespace = renderizr, no_json)]
pub struct OpenRecentProject {
    path: PathBuf,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = renderizr, no_json)]
pub struct OpenRecentWorkspace {
    project: PathBuf,
    workspace: PathBuf,
}

/// Binds the application's shortcuts.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(OPEN_DIRECTORY_SHORTCUT, OpenDirectory, None),
        KeyBinding::new(COMMAND_PALETTE_SHORTCUT, ToggleCommandPalette, None),
    ]);
}

/// The four reader pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Dashboard,
    Diagrams,
    Documentation,
    Decisions,
}

impl AppPage {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Diagrams => "diagrams",
            Self::Documentation => "docs",
            Self::Decisions => "adrs",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "dashboard" => Some(Self::Dashboard),
            "diagrams" | "views" => Some(Self::Diagrams),
            "docs" | "documentation" => Some(Self::Documentation),
            "adrs" | "decisions" => Some(Self::Decisions),
            _ => None,
        }
    }
}

/// Startup choices applied when the window first opens.
#[derive(Debug, Clone, Default)]
pub struct StartupOptions {
    pub project: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
    pub page: Option<AppPage>,
    pub view: Option<String>,
    pub edit: bool,
    pub dark: bool,
}

/// The root view of the Renderizr desktop application.
pub struct RenderizrApp {
    startup: StartupOptions,
    project_dir: Option<PathBuf>,
    workspace_files: Vec<PathBuf>,
    selected_workspace: Option<PathBuf>,
    workspace: Option<LoadedWorkspace>,
    workspace_is_dsl: bool,
    startup_error: Option<String>,
    load_error: Option<String>,
    recent_projects: RecentProjects,
    recent_workspaces: RecentWorkspaces,
    page: AppPage,
    dark: bool,
    current_view: Option<String>,
    resolved_view: Option<ResolvedView>,
    canvas: Option<Entity<FlowCanvas>>,
    canvas_subscription: Option<Subscription>,
    edit_mode: bool,
    dirty: Arc<AtomicBool>,
    selected_section: Option<String>,
    selected_decision: Option<String>,
    decision_filter: Option<String>,
    doc_scroll: gpui::ScrollHandle,
    doc_sections: Entity<Sections>,
    decision_scroll: gpui::ScrollHandle,
    root_focus: FocusHandle,
    palette_open: bool,
    palette_input: Entity<TextInput>,
    palette_focus: FocusHandle,
    palette_previous_focus: Option<FocusHandle>,
    palette_selected: usize,
    palette_scroll: gpui::ScrollHandle,
    _palette_input_subscription: Subscription,
    toaster: Entity<Toaster>,
}

impl RenderizrApp {
    /// Opens the project or the project wizard into the application view.
    pub fn new(options: StartupOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let toaster = cx.new(|_| Toaster::default());
        let doc_scroll = gpui::ScrollHandle::new();
        let doc_sections = cx.new(|_| Sections::new(doc_scroll.clone()));
        let palette_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Type a command")
                .label("Search commands")
        });
        let palette_input_subscription = cx.subscribe(
            &palette_input,
            |this: &mut RenderizrApp, _, event: &InputEvent, cx| {
                if *event == InputEvent::Changed {
                    this.palette_selected = 0;
                    this.palette_scroll.set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
            },
        );
        let palette_focus = cx.focus_handle();
        let root_focus = cx.focus_handle();
        let dark = options.dark || cx.theme().is_dark();
        let startup = if options.project.is_none() {
            StartupOptions {
                page: options.page,
                view: options.view.clone(),
                edit: options.edit,
                dark,
                ..Default::default()
            }
        } else {
            StartupOptions {
                dark,
                ..Default::default()
            }
        };
        let mut app = Self {
            startup,
            project_dir: None,
            workspace_files: Vec::new(),
            selected_workspace: None,
            workspace: None,
            workspace_is_dsl: false,
            startup_error: None,
            load_error: None,
            recent_projects: RecentProjects::open(),
            recent_workspaces: RecentWorkspaces::open(),
            page: AppPage::Dashboard,
            dark,
            current_view: None,
            resolved_view: None,
            canvas: None,
            canvas_subscription: None,
            edit_mode: false,
            dirty: Arc::new(AtomicBool::new(false)),
            selected_section: None,
            selected_decision: None,
            decision_filter: None,
            doc_scroll,
            doc_sections,
            decision_scroll: gpui::ScrollHandle::new(),
            root_focus,
            palette_open: false,
            palette_input,
            palette_focus,
            palette_previous_focus: None,
            palette_selected: 0,
            palette_scroll: gpui::ScrollHandle::new(),
            _palette_input_subscription: palette_input_subscription,
            toaster,
        };
        window.focus(&app.root_focus, cx);
        if let Some(project_dir) = options.project {
            app.open_project(
                project_dir,
                options.workspace,
                options.page,
                options.view,
                options.edit,
                true,
                window,
                cx,
            );
        }
        app.sync_menus(cx);
        app
    }

    fn open_project(
        &mut self,
        project: PathBuf,
        explicit: Option<PathBuf>,
        requested_page: Option<AppPage>,
        requested_view: Option<String>,
        requested_edit: bool,
        initial: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !project.is_dir() {
            let message = format!(
                "Could not open project {}: not a directory",
                project.display()
            );
            if initial {
                self.startup_error = Some(message);
            } else {
                self.notify(message, Severity::Danger, cx);
            }
            return;
        }
        let Ok(project_dir) = project.canonicalize() else {
            let message = format!("Could not resolve project {}", project.display());
            if initial {
                self.startup_error = Some(message);
            } else {
                self.notify(message, Severity::Danger, cx);
            }
            return;
        };
        self.startup_error = None;
        self.clear_workspace_state(cx);
        self.project_dir = Some(project_dir.clone());
        self.workspace_files = project::discover_workspace_files(&project_dir);
        self.page = AppPage::Dashboard;
        if let Err(error) = self.recent_projects.record(&project_dir) {
            log::warn!("Could not record recent project: {error:#}");
        }
        self.sync_menus(cx);
        let explicit_path = match explicit {
            Some(given) => match project::resolve_explicit_workspace(&project_dir, &given) {
                Ok(path) => Some(path),
                Err(error) => {
                    self.load_error = Some(format!("{error:#}"));
                    cx.notify();
                    return;
                }
            },
            None => None,
        };
        if let Some(path) = explicit_path {
            if !self.workspace_files.contains(&path) {
                self.workspace_files.push(path.clone());
                project::sort_workspace_files(&mut self.workspace_files);
            }
            self.load_selected_workspace(
                path,
                requested_page,
                requested_view,
                requested_edit,
                window,
                cx,
            );
        } else if self.workspace_files.len() == 1 {
            let path = self.workspace_files[0].clone();
            self.load_selected_workspace(
                path,
                requested_page,
                requested_view,
                requested_edit,
                window,
                cx,
            );
        }
        cx.notify();
    }

    fn clear_workspace_state(&mut self, cx: &mut Context<Self>) {
        self.workspace = None;
        self.workspace_is_dsl = false;
        self.load_error = None;
        self.selected_workspace = None;
        self.current_view = None;
        self.resolved_view = None;
        self.canvas = None;
        self.canvas_subscription = None;
        self.edit_mode = false;
        self.dirty.store(false, Ordering::Relaxed);
        self.selected_section = None;
        self.selected_decision = None;
        self.decision_filter = None;
        self.doc_scroll.set_offset(point(px(0.0), px(0.0)));
        let scroll = self.doc_scroll.clone();
        self.doc_sections = cx.new(|_| Sections::new(scroll));
    }

    fn load_selected_workspace(
        &mut self,
        path: PathBuf,
        requested_page: Option<AppPage>,
        requested_view: Option<String>,
        requested_edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace = None;
        self.workspace_is_dsl = false;
        self.load_error = None;
        self.selected_workspace = Some(path.clone());
        self.current_view = None;
        self.resolved_view = None;
        self.canvas = None;
        self.canvas_subscription = None;
        self.edit_mode = false;
        self.dirty.store(false, Ordering::Relaxed);
        self.selected_section = None;
        self.selected_decision = None;
        self.decision_filter = None;
        self.page = AppPage::Dashboard;
        match project::load_workspace(&path) {
            Ok((workspace, kind)) => {
                if let Some(project_dir) = self.project_dir.as_deref()
                    && let Err(error) = self.recent_workspaces.record(project_dir, &path)
                {
                    log::warn!("Could not record recent workspace file: {error:#}");
                }
                self.sync_menus(cx);
                self.workspace_is_dsl = kind == WorkspaceKind::Dsl;
                let page = choose_initial_page(&workspace, requested_page);
                let view_key = requested_view
                    .filter(|key| workspace.view(key).is_some())
                    .or_else(|| workspace.default_view.clone());
                self.selected_section = workspace.sections.first().map(|s| s.key.clone());
                self.selected_decision = workspace.decisions.first().map(|d| d.key.clone());
                self.doc_scroll.set_offset(point(px(0.0), px(0.0)));
                let scroll = self.doc_scroll.clone();
                self.doc_sections = cx.new(|_| Sections::new(scroll));
                self.workspace = Some(workspace);
                self.page = page;
                self.edit_mode =
                    requested_edit && !self.workspace_is_dsl && page == AppPage::Diagrams;
                if page == AppPage::Diagrams {
                    self.load_view(view_key, false, None, window, cx);
                }
            }
            Err(error) => {
                self.load_error = Some(format!("{error:#}"));
                self.page = AppPage::Dashboard;
            }
        }
        cx.notify();
    }

    fn select_workspace(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_workspace.as_deref() == Some(path.as_path()) && self.workspace.is_some() {
            return;
        }
        self.load_selected_workspace(path, None, None, false, window, cx);
    }

    fn open_recent_project(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !path.is_dir() {
            self.recent_projects.remove(&path);
            self.recent_workspaces.remove_project(&path);
            self.sync_menus(cx);
            self.notify(
                format!("Project no longer exists: {}", path.display()),
                Severity::Warning,
                cx,
            );
            cx.notify();
            return;
        }
        self.open_project_from_wizard(path, window, cx);
    }

    fn open_recent_workspace(
        &mut self,
        project: PathBuf,
        workspace: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !project.is_dir() {
            self.recent_projects.remove(&project);
            self.recent_workspaces.remove(&workspace);
            self.sync_menus(cx);
            self.notify(
                format!("Project no longer exists: {}", project.display()),
                Severity::Warning,
                cx,
            );
            cx.notify();
            return;
        }
        if !workspace.is_file() {
            self.recent_workspaces.remove(&workspace);
            self.sync_menus(cx);
            self.notify(
                format!("Workspace file no longer exists: {}", workspace.display()),
                Severity::Warning,
                cx,
            );
            cx.notify();
            return;
        }
        let page = self.startup.page.take();
        let view = self.startup.view.take();
        let edit = std::mem::take(&mut self.startup.edit);
        self.open_project(
            project,
            Some(workspace),
            page,
            view,
            edit,
            false,
            window,
            cx,
        );
    }

    fn open_project_from_wizard(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.startup.page.take();
        let view = self.startup.view.take();
        let edit = std::mem::take(&mut self.startup.edit);
        self.open_project(path, None, page, view, edit, false, window, cx);
    }

    fn open_directory_action(
        &mut self,
        _: &OpenDirectory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open {
            self.close_command_palette(window, cx);
        }
        self.run_application_command(ApplicationCommand::OpenDirectory, window, cx);
    }

    fn open_recent_project_action(
        &mut self,
        action: &OpenRecentProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open {
            self.close_command_palette(window, cx);
        }
        if self.refuse_unsaved_edits(cx) {
            return;
        }
        self.open_recent_project(action.path.clone(), window, cx);
    }

    fn open_recent_workspace_action(
        &mut self,
        action: &OpenRecentWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open {
            self.close_command_palette(window, cx);
        }
        if self.refuse_unsaved_edits(cx) {
            return;
        }
        self.open_recent_workspace(action.project.clone(), action.workspace.clone(), window, cx);
    }

    fn is_application_command_available(&self, command: ApplicationCommand) -> bool {
        match command {
            ApplicationCommand::OpenDirectory | ApplicationCommand::ToggleTheme => true,
            ApplicationCommand::Dashboard => {
                self.project_dir.is_some() && self.page != AppPage::Dashboard
            }
            ApplicationCommand::Diagrams => {
                self.workspace.is_some() && self.page != AppPage::Diagrams
            }
            ApplicationCommand::Documentation => {
                self.page != AppPage::Documentation
                    && self
                        .workspace
                        .as_ref()
                        .is_some_and(|workspace| !workspace.sections.is_empty())
            }
            ApplicationCommand::Decisions => {
                self.page != AppPage::Decisions
                    && self
                        .workspace
                        .as_ref()
                        .is_some_and(|workspace| !workspace.decisions.is_empty())
            }
            ApplicationCommand::EditLayout => {
                self.page == AppPage::Diagrams
                    && !self.edit_mode
                    && !self.workspace_is_dsl
                    && self
                        .resolved_view
                        .as_ref()
                        .is_some_and(|view| view.editable)
            }
            ApplicationCommand::SaveLayout | ApplicationCommand::DiscardChanges => {
                self.edit_mode && self.dirty.load(Ordering::Relaxed)
            }
            ApplicationCommand::DoneEditing
            | ApplicationCommand::CalculateLayout
            | ApplicationCommand::AlignBottom
            | ApplicationCommand::AlignHorizontalCenters
            | ApplicationCommand::AlignLeft
            | ApplicationCommand::AlignRight
            | ApplicationCommand::AlignTop
            | ApplicationCommand::AlignVerticalCenters
            | ApplicationCommand::DistributeHorizontally
            | ApplicationCommand::DistributeVertically
            | ApplicationCommand::Undo
            | ApplicationCommand::Redo => self.edit_mode,
        }
    }

    fn run_application_command(
        &mut self,
        command: ApplicationCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            ApplicationCommand::AlignBottom => self.align_selected(AlignKind::Bottom, cx),
            ApplicationCommand::AlignHorizontalCenters => {
                self.align_selected(AlignKind::CenterHorizontal, cx)
            }
            ApplicationCommand::AlignLeft => self.align_selected(AlignKind::Left, cx),
            ApplicationCommand::AlignRight => self.align_selected(AlignKind::Right, cx),
            ApplicationCommand::AlignTop => self.align_selected(AlignKind::Top, cx),
            ApplicationCommand::AlignVerticalCenters => {
                self.align_selected(AlignKind::CenterVertical, cx)
            }
            ApplicationCommand::CalculateLayout => self.calculate_layout(cx),
            ApplicationCommand::Dashboard => self.select_page(AppPage::Dashboard, window, cx),
            ApplicationCommand::Decisions => self.select_page(AppPage::Decisions, window, cx),
            ApplicationCommand::Diagrams => self.select_page(AppPage::Diagrams, window, cx),
            ApplicationCommand::DiscardChanges => self.discard_edits(window, cx),
            ApplicationCommand::DistributeHorizontally => {
                self.distribute_selected(DistributeKind::Horizontal, cx)
            }
            ApplicationCommand::DistributeVertically => {
                self.distribute_selected(DistributeKind::Vertical, cx)
            }
            ApplicationCommand::Documentation => {
                self.select_page(AppPage::Documentation, window, cx)
            }
            ApplicationCommand::DoneEditing | ApplicationCommand::EditLayout => {
                self.toggle_edit_mode(window, cx)
            }
            ApplicationCommand::OpenDirectory => self.choose_project_directory(window, cx),
            ApplicationCommand::Redo => self.redo(cx),
            ApplicationCommand::SaveLayout => self.save_layout(cx),
            ApplicationCommand::ToggleTheme => self.toggle_theme(window, cx),
            ApplicationCommand::Undo => self.undo(cx),
        }
    }

    fn refuse_unsaved_edits(&self, cx: &mut Context<Self>) -> bool {
        if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
            self.notify(
                "Save or discard layout changes before opening another project.",
                Severity::Warning,
                cx,
            );
            cx.notify();
            return true;
        }
        false
    }

    fn menus(&self) -> Vec<Menu> {
        let mut recent_items = Vec::new();
        for path in self.recent_projects.entries() {
            recent_items.push(MenuItem::action(
                path.to_string_lossy().into_owned(),
                OpenRecentProject { path: path.clone() },
            ));
        }
        let workspaces = self.recent_workspaces.entries();
        if !workspaces.is_empty() {
            if !recent_items.is_empty() {
                recent_items.push(MenuItem::separator());
            }
            for entry in workspaces {
                recent_items.push(MenuItem::action(
                    entry.workspace().to_string_lossy().into_owned(),
                    OpenRecentWorkspace {
                        project: entry.project().to_path_buf(),
                        workspace: entry.workspace().to_path_buf(),
                    },
                ));
            }
        }
        let recent_empty = recent_items.is_empty();
        let recent_menu = Menu::new("Recent")
            .items(recent_items)
            .disabled(recent_empty);
        vec![Menu::new("File").items([
            MenuItem::action(ApplicationCommand::OpenDirectory.title(), OpenDirectory),
            MenuItem::submenu(recent_menu),
        ])]
    }

    fn sync_menus(&self, cx: &mut Context<Self>) {
        cx.set_menus(self.menus());
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open {
            return;
        }
        self.palette_previous_focus = window.focused(cx);
        self.palette_selected = 0;
        self.palette_scroll.set_offset(point(px(0.0), px(0.0)));
        self.palette_input
            .update(cx, |input, cx| input.set_text("", cx));
        self.palette_open = true;
        cx.notify();
        let focus = self.palette_input.read(cx).focus().clone();
        window.focus(&focus, cx);
    }

    fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_open {
            return;
        }
        self.palette_open = false;
        self.palette_selected = 0;
        match self.palette_previous_focus.take() {
            Some(previous) => window.focus(&previous, cx),
            None => window.blur(cx),
        }
        cx.notify();
    }

    fn toggle_command_palette_action(
        &mut self,
        _: &ToggleCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open {
            self.close_command_palette(window, cx);
        } else {
            self.open_command_palette(window, cx);
        }
    }

    fn palette_commands(&self, query: &str) -> Vec<ApplicationCommand> {
        filter_commands(
            ApplicationCommand::ALL
                .into_iter()
                .filter(|command| self.is_application_command_available(*command)),
            query,
        )
    }

    fn move_palette_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let query = self.palette_input.read(cx).text().trim().to_owned();
        let count = self.palette_commands(&query).len();
        if count == 0 {
            return;
        }
        let current = self.palette_selected.min(count - 1) as isize;
        let next = (current + delta).rem_euclid(count as isize) as usize;
        if next != self.palette_selected {
            self.palette_selected = next;
            self.palette_scroll.scroll_to_item(next);
            cx.notify();
        }
    }

    fn palette_up_action(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.move_palette_selection(-1, cx);
    }

    fn palette_down_action(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.move_palette_selection(1, cx);
    }

    fn palette_enter_action(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.invoke_selected_palette_command(window, cx);
    }

    fn palette_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.close_command_palette(window, cx);
        }
    }

    fn invoke_selected_palette_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.palette_input.read(cx).text().trim().to_owned();
        let command = self
            .palette_commands(&query)
            .get(self.palette_selected)
            .copied();
        if let Some(command) = command {
            self.invoke_application_command_from_palette(command, window, cx);
        }
    }

    fn invoke_application_command_from_palette(
        &mut self,
        command: ApplicationCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.palette_open {
            return;
        }
        self.close_command_palette(window, cx);
        if self.is_application_command_available(command) {
            self.run_application_command(command, window, cx);
        }
    }

    fn command_palette_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let query = self.palette_input.read(cx).text().trim().to_owned();
        let commands = self.palette_commands(&query);
        let selected = self.palette_selected.min(commands.len().saturating_sub(1));
        let view = cx.entity().downgrade();
        let rows: Vec<AnyElement> = commands
            .iter()
            .enumerate()
            .map(|(index, command)| {
                let command = *command;
                let mut row = ListItem::new(("command-palette-row", index), command.title())
                    .selected(index == selected)
                    .on_click({
                        let view = view.clone();
                        move |_, window, cx| {
                            view.update(cx, |this, cx| {
                                this.invoke_application_command_from_palette(command, window, cx);
                            })
                            .ok();
                        }
                    });
                if let Some(shortcut) = command.shortcut() {
                    row = row.trailing(KbdCombo::new(shortcut));
                }
                div().px_1().child(row).into_any_element()
            })
            .collect();

        let list = if commands.is_empty() {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(colors.fg_subtle)
                .child("No matching commands")
                .into_any_element()
        } else {
            ScrollArea::new("command-palette-list")
                .vertical()
                .track_scroll(&self.palette_scroll)
                .flex_1()
                .min_h_0()
                .children(rows)
                .into_any_element()
        };

        let search = div()
            .flex_none()
            .p_3()
            .border_b_1()
            .border_color(colors.border)
            .child(
                Input::new(&self.palette_input)
                    .size(ControlSize::Md)
                    .clearable()
                    .prefix(
                        Icon::new(IconName::Search)
                            .size(IconSize::Sm)
                            .color(colors.fg_subtle),
                    ),
            );

        let card = div()
            .id("command-palette")
            .flex()
            .flex_col()
            .w(theme.palette_size().width)
            .h(theme.palette_size().height)
            .rounded(theme.radius(Radius::Xl))
            .bg(colors.overlay)
            .border_1()
            .border_color(colors.border)
            .shadow(theme.elevation(Elevation::Modal))
            .text_size(theme.text_size(TextSize::Sm))
            .text_color(colors.fg)
            .capture_action(cx.listener(Self::palette_up_action))
            .capture_action(cx.listener(Self::palette_down_action))
            .capture_action(cx.listener(Self::palette_enter_action))
            .capture_key_down(cx.listener(Self::palette_key_down))
            .child(search)
            .child(list);

        let dismiss = view;
        Backdrop::new("command-palette-scrim")
            .on_dismiss(move |window, cx| {
                let _ = dismiss.update(cx, |this, cx| this.close_command_palette(window, cx));
            })
            .child(FocusScope::new(&self.palette_focus).trap().child(card))
            .into_any_element()
    }

    #[cfg(target_os = "macos")]
    fn menu_bar(&self, _cx: &mut Context<Self>) -> AnyElement {
        div().into_any_element()
    }

    #[cfg(not(target_os = "macos"))]
    fn menu_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(menus) = cx.get_menus() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        div()
            .flex_none()
            .flex()
            .items_center()
            .px(px(6.0))
            .py(px(2.0))
            .border_b_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.bg)
            .child(MenuBar::new("menu-bar", menus))
            .into_any_element()
    }

    fn choose_project_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.refuse_unsaved_edits(cx) {
            return;
        }
        let options = PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(SharedString::from("Choose a project directory")),
        };
        let receiver = cx.prompt_for_paths(options);
        let view = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                let chosen = match receiver.await {
                    Ok(Ok(Some(mut paths))) => paths.pop(),
                    Ok(Ok(None)) => None,
                    Ok(Err(error)) => {
                        log::error!("renderizr: directory picker failed: {error:#}");
                        None
                    }
                    Err(_) => {
                        log::error!("renderizr: directory picker closed without an answer");
                        None
                    }
                };
                let Some(path) = chosen else {
                    return;
                };
                match cx.update(|window, cx| {
                    view.update(cx, |this, cx| {
                        this.open_project_from_wizard(path, window, cx);
                    })
                }) {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) | Err(error) => {
                        log::error!("renderizr: opening project failed: {error:#}");
                    }
                }
            })
            .detach();
    }

    fn load_view(
        &mut self,
        key: Option<String>,
        preserve_positions: bool,
        forced_edit: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let positions = if preserve_positions {
            self.canvas
                .as_ref()
                .map(|canvas| diagram::graph_positions(canvas.read(cx)))
        } else {
            None
        };
        let Some(workspace) = self.workspace.as_ref() else {
            return;
        };
        let key = key
            .filter(|key| workspace.view(key).is_some())
            .or_else(|| self.current_view.clone())
            .or_else(|| workspace.default_view.clone());
        let Some(key) = key else {
            self.current_view = None;
            self.resolved_view = None;
            self.canvas = None;
            self.canvas_subscription = None;
            return;
        };
        let Some(mut resolved) = workspace.resolve_view(&key, self.dark) else {
            self.current_view = Some(key);
            self.resolved_view = None;
            self.canvas = None;
            self.canvas_subscription = None;
            return;
        };
        if let Some(positions) = &positions {
            for element in &mut resolved.elements {
                if let Some((x, y)) = positions.get(&element.id) {
                    element.x = *x;
                    element.y = *y;
                }
            }
        }
        let edit =
            forced_edit.unwrap_or(self.edit_mode) && resolved.editable && !self.workspace_is_dsl;
        self.edit_mode = edit;
        self.current_view = Some(key);
        self.canvas_subscription = None;
        self.dirty.store(false, Ordering::Relaxed);
        if resolved.image.is_some() || resolved.elements.is_empty() {
            self.canvas = None;
            self.resolved_view = Some(resolved);
            return;
        }

        let resolved_for_canvas = resolved.clone();
        let dirty = self.dirty.clone();
        let dark = self.dark;
        let canvas = cx.new(|ctx| {
            diagram::create_canvas(&resolved_for_canvas, edit, dark, dirty, window, ctx)
        });
        let subscription = cx.observe(&canvas, |_, _, cx| cx.notify());
        self.canvas = Some(canvas);
        self.canvas_subscription = Some(subscription);
        self.resolved_view = Some(resolved);
    }

    fn select_page(&mut self, page: AppPage, window: &mut Window, cx: &mut Context<Self>) {
        if page == self.page {
            return;
        }
        if page != AppPage::Dashboard && self.workspace.is_none() {
            return;
        }
        if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
            self.notify(
                "Save or discard layout changes before leaving the diagram.",
                Severity::Warning,
                cx,
            );
            return;
        }
        self.edit_mode = false;
        self.dirty.store(false, Ordering::Relaxed);
        self.page = page;
        if page == AppPage::Diagrams && self.canvas.is_none() {
            let key = self.current_view.clone();
            self.load_view(key, false, None, window, cx);
        }
        cx.notify();
    }

    fn select_view(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_view.as_deref() == Some(key.as_str()) {
            return;
        }
        if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
            self.notify(
                "Save or discard layout changes before switching views.",
                Severity::Warning,
                cx,
            );
            return;
        }
        self.load_view(Some(key), false, None, window, cx);
        cx.notify();
    }

    fn toggle_edit_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editable = self
            .resolved_view
            .as_ref()
            .is_some_and(|view| view.editable)
            && !self.workspace_is_dsl;
        if !editable {
            return;
        }
        if self.edit_mode {
            if self.dirty.load(Ordering::Relaxed) {
                self.notify(
                    "Layout changes are unsaved. Save them or discard them first.",
                    Severity::Warning,
                    cx,
                );
                return;
            }
            self.load_view(self.current_view.clone(), false, Some(false), window, cx);
        } else {
            self.load_view(self.current_view.clone(), true, Some(true), window, cx);
        }
        cx.notify();
    }

    fn discard_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_view(self.current_view.clone(), false, Some(false), window, cx);
        cx.notify();
    }

    fn save_layout(&mut self, cx: &mut Context<Self>) {
        if self.workspace_is_dsl {
            return;
        }
        let Some(workspace) = self.workspace.as_mut() else {
            return;
        };
        let Some(key) = self.current_view.clone() else {
            return;
        };
        let Some(canvas) = self.canvas.as_ref() else {
            return;
        };
        let positions = diagram::graph_positions(canvas.read(cx));
        match workspace.apply_layout(&key, &positions) {
            Ok(()) => {
                self.dirty.store(false, Ordering::Relaxed);
                self.resolved_view = workspace.resolve_view(&key, self.dark);
                self.notify("Layout saved to workspace.json", Severity::Success, cx);
            }
            Err(error) => self.notify(
                format!("Could not save layout: {error:#}"),
                Severity::Danger,
                cx,
            ),
        }
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_dirty = self.edit_mode && self.dirty.load(Ordering::Relaxed);
        self.dark = !self.dark;
        ElyTheme::set_mode_now(if self.dark { Mode::Dark } else { Mode::Light }, cx);
        if self.page == AppPage::Diagrams && self.resolved_view.is_some() {
            self.load_view(
                self.current_view.clone(),
                true,
                Some(self.edit_mode),
                window,
                cx,
            );
            if was_dirty {
                self.dirty.store(true, Ordering::Relaxed);
            }
        }
        cx.notify();
    }

    fn select_section(&mut self, key: String, cx: &mut Context<Self>) {
        self.selected_section = Some(key);
        self.doc_scroll.set_offset(point(px(0.0), px(0.0)));
        let scroll = self.doc_scroll.clone();
        self.doc_sections = cx.new(|_| Sections::new(scroll));
        cx.notify();
    }

    fn select_decision(&mut self, key: String, cx: &mut Context<Self>) {
        self.selected_decision = Some(key);
        self.decision_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn set_decision_filter(&mut self, value: String, cx: &mut Context<Self>) {
        self.decision_filter = if value.is_empty() { None } else { Some(value) };
        cx.notify();
    }

    fn open_markdown_link(&mut self, url: &str, cx: &mut Context<Self>) {
        let url = url.trim();
        if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
            cx.open_url(url);
            return;
        }
        if let Some(fragment) = url.strip_prefix('#') {
            if fragment.is_empty() || fragment.starts_with('/') {
                return;
            }
            if let Some(decision_key) = self
                .find_decision(fragment)
                .map(|decision| decision.key.clone())
            {
                self.decision_filter = None;
                self.selected_decision = Some(decision_key);
                self.page = AppPage::Decisions;
                self.decision_scroll.set_offset(point(px(0.0), px(0.0)));
                cx.notify();
            }
            return;
        }
        let target = url.split('#').next().unwrap_or(url);
        if target.ends_with(".md") {
            let wanted = target.rsplit('/').next().unwrap_or(target);
            let section_key = self.workspace.as_ref().and_then(|workspace| {
                workspace
                    .sections
                    .iter()
                    .find(|section| {
                        let name = section
                            .filename
                            .rsplit('/')
                            .next()
                            .unwrap_or(&section.filename);
                        section.filename == target || name == wanted
                    })
                    .map(|section| section.key.clone())
            });
            if let Some(key) = section_key {
                self.selected_section = Some(key);
                self.page = AppPage::Documentation;
                self.doc_scroll.set_offset(point(px(0.0), px(0.0)));
                let scroll = self.doc_scroll.clone();
                self.doc_sections = cx.new(|_| Sections::new(scroll));
                cx.notify();
            }
        }
    }

    fn find_decision(&self, number: &str) -> Option<&Decision> {
        let workspace = self.workspace.as_ref()?;
        if self.page == AppPage::Decisions
            && let Some(current) = self.selected_decision.as_deref().and_then(|key| {
                workspace
                    .decisions
                    .iter()
                    .find(|decision| decision.key == key)
            })
            && let Some(found) = workspace.decision_in_scope(&current.scope_key, number)
        {
            return Some(found);
        }
        workspace.decision_by_number(number)
    }

    fn notify(&self, message: impl Into<String>, severity: Severity, cx: &mut Context<Self>) {
        let toast = Toast::new(message.into())
            .severity(severity)
            .stay(Some(Duration::from_secs(4)));
        self.toaster.update(cx, |toaster, cx| {
            toaster.push(toast, cx);
        });
    }

    fn align_selected(&mut self, kind: AlignKind, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, |canvas, cx| {
                diagram::align_selection(canvas, cx, kind);
            });
            self.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn distribute_selected(&mut self, kind: DistributeKind, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, |canvas, cx| {
                diagram::distribute_selection(canvas, cx, kind);
            });
            self.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn calculate_layout(&mut self, cx: &mut Context<Self>) {
        let (Some(canvas), Some(view)) = (self.canvas.as_ref(), self.resolved_view.as_ref()) else {
            return;
        };
        let view = view.clone();
        canvas.update(cx, |canvas, cx| {
            diagram::calculate_layout(canvas, cx, &view);
        });
        self.dirty.store(true, Ordering::Relaxed);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, diagram::undo);
            self.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, diagram::redo);
            self.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let (title, description, meta) = match &self.workspace {
            Some(workspace) => (
                workspace.workspace.name.clone(),
                workspace.workspace.description.clone(),
                format!(
                    "Last modified: {}",
                    date_only(&workspace.workspace.last_modified_date)
                ),
            ),
            None => match &self.project_dir {
                Some(project) => (
                    project_directory_name(project),
                    String::new(),
                    String::new(),
                ),
                None => (
                    "Renderizr".to_string(),
                    "Native Structurizr workspace viewer".to_string(),
                    String::new(),
                ),
            },
        };
        let has_docs = self
            .workspace
            .as_ref()
            .is_some_and(|workspace| !workspace.sections.is_empty());
        let has_decisions = self
            .workspace
            .as_ref()
            .is_some_and(|workspace| !workspace.decisions.is_empty());

        let mut segments = SegmentedControl::new("page-nav", self.page.slug()).segment(
            "dashboard",
            ApplicationCommand::Dashboard.title(),
            None,
        );
        if self.workspace.is_some() {
            segments = segments.segment("diagrams", ApplicationCommand::Diagrams.title(), None);
            if has_docs {
                segments =
                    segments.segment("docs", ApplicationCommand::Documentation.title(), None);
            }
            if has_decisions {
                segments = segments.segment("adrs", ApplicationCommand::Decisions.title(), None);
            }
        }
        let segments = segments.size(ControlSize::Sm).on_change(cx.listener(
            |this, value: &SharedString, window, cx| {
                let Some(page) = AppPage::from_slug(value) else {
                    return;
                };
                let command = match page {
                    AppPage::Dashboard => ApplicationCommand::Dashboard,
                    AppPage::Diagrams => ApplicationCommand::Diagrams,
                    AppPage::Documentation => ApplicationCommand::Documentation,
                    AppPage::Decisions => ApplicationCommand::Decisions,
                };
                this.run_application_command(command, window, cx);
            },
        ));

        let theme_icon = if self.dark {
            IconName::Moon
        } else {
            IconName::Sun
        };
        let theme_tip = format!(
            "{} · Page theme: {}. Switch to {}",
            ApplicationCommand::ToggleTheme.title(),
            if self.dark { "dark" } else { "light" },
            if self.dark { "light" } else { "dark" }
        );

        let left = div().flex().items_center().gap_4().min_w_0().child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .min_w_0()
                .child(
                    div()
                        .text_size(theme.text_size(TextSize::Lg))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.fg)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(title),
                )
                .when(!description.trim().is_empty() || !meta.is_empty(), |left| {
                    left.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(theme.text_size(TextSize::Sm))
                                    .text_color(colors.fg_muted)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(description),
                            )
                            .when(!meta.is_empty(), |left| {
                                left.child(
                                    div()
                                        .flex_none()
                                        .text_size(theme.text_size(TextSize::Xs))
                                        .text_color(colors.fg_subtle)
                                        .child(meta),
                                )
                            }),
                    )
                }),
        );

        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .h(px(64.0))
            .px(px(18.0))
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .child(left)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_none()
                    .child(segments)
                    .child(
                        IconButton::new("theme-toggle", theme_icon)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip(theme_tip)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.run_application_command(
                                    ApplicationCommand::ToggleTheme,
                                    window,
                                    cx,
                                );
                            })),
                    ),
            )
            .into_any_element()
    }

    fn diagrams_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(workspace) = &self.workspace else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let colors = theme.colors.clone();

        let rows: Vec<AnyElement> = workspace
            .views
            .iter()
            .enumerate()
            .map(|(index, view)| {
                let selected = self.current_view.as_deref() == Some(view.key.as_str());
                let key = view.key.clone();
                ListItem::new(("view-row", index), view.title.clone())
                    .description(format!("{} · {}", view.view_type.label(), view.key))
                    .selected(selected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_view(key.clone(), window, cx);
                    }))
                    .into_any_element()
            })
            .collect();

        let sidebar = div()
            .w(px(288.0))
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(44.0))
                    .px(px(16.0))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .child("Views"),
                    )
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xs))
                            .text_color(colors.fg_subtle)
                            .child(workspace.views.len().to_string()),
                    ),
            )
            .child(
                ScrollArea::new("views-scroll")
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(div().flex().flex_col().gap_0p5().p_2().children(rows)),
            );

        let main = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.diagram_header(cx));

        let main = if self.edit_mode {
            main.child(self.edit_toolbar(cx))
        } else {
            main
        };
        let main = main.child(self.diagram_body(window, cx));

        div()
            .size_full()
            .flex()
            .min_h_0()
            .child(sidebar)
            .child(main)
            .into_any_element()
    }

    fn diagram_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let Some(view) = &self.resolved_view else {
            return div().into_any_element();
        };
        let title = view.title.clone();
        let description = view.description.clone();
        let stored_layout = view.editable;
        let editable = stored_layout && !self.workspace_is_dsl;
        let edit_mode = self.edit_mode;
        let dirty = self.dirty.load(Ordering::Relaxed);

        let actions = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_none()
            .when(!edit_mode && editable, |actions| {
                actions.child(
                    Button::new("edit-layout", ApplicationCommand::EditLayout.title())
                        .variant(ButtonVariant::Secondary)
                        .size(ControlSize::Sm)
                        .icon(IconName::Pencil)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run_application_command(
                                ApplicationCommand::EditLayout,
                                window,
                                cx,
                            );
                        })),
                )
            })
            .when(!stored_layout, |actions| {
                actions.child(
                    Badge::new(match view.view_type {
                        crate::model::ViewType::Filtered => "Filtered",
                        crate::model::ViewType::Image => "Image",
                        _ => "Automatic layout",
                    })
                    .tone(Tone::Neutral),
                )
            })
            .when(edit_mode, |actions| {
                actions
                    .child(
                        Button::new("save-layout", ApplicationCommand::SaveLayout.title())
                            .variant(ButtonVariant::Primary)
                            .size(ControlSize::Sm)
                            .icon(IconName::Save)
                            .disabled(!dirty)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.run_application_command(
                                    ApplicationCommand::SaveLayout,
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new("done-editing", ApplicationCommand::DoneEditing.title())
                            .variant(ButtonVariant::Secondary)
                            .size(ControlSize::Sm)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.run_application_command(
                                    ApplicationCommand::DoneEditing,
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new("discard-layout", ApplicationCommand::DiscardChanges.title())
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .disabled(!dirty)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.run_application_command(
                                    ApplicationCommand::DiscardChanges,
                                    window,
                                    cx,
                                );
                            })),
                    )
            });

        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px(px(18.0))
            .py(px(12.0))
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xl))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(title),
                    )
                    .when(!description.trim().is_empty(), |header| {
                        header.child(
                            div()
                                .text_size(theme.text_size(TextSize::Sm))
                                .text_color(colors.fg_muted)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(description),
                        )
                    }),
            )
            .child(actions)
            .into_any_element()
    }

    fn edit_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let button = |cx: &mut Context<Self>, id: &'static str, command: ApplicationCommand| {
            Button::new(id, command.title())
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.run_application_command(command, window, cx);
                }))
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_1()
            .px(px(14.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .child(button(cx, "align-left", ApplicationCommand::AlignLeft))
            .child(button(
                cx,
                "align-h-center",
                ApplicationCommand::AlignHorizontalCenters,
            ))
            .child(button(cx, "align-right", ApplicationCommand::AlignRight))
            .child(button(cx, "align-top", ApplicationCommand::AlignTop))
            .child(button(
                cx,
                "align-v-center",
                ApplicationCommand::AlignVerticalCenters,
            ))
            .child(button(cx, "align-bottom", ApplicationCommand::AlignBottom))
            .child(div().h(px(18.0)).child(Divider::vertical()))
            .child(button(
                cx,
                "distribute-h",
                ApplicationCommand::DistributeHorizontally,
            ))
            .child(button(
                cx,
                "distribute-v",
                ApplicationCommand::DistributeVertically,
            ))
            .child(div().h(px(18.0)).child(Divider::vertical()))
            .child(button(
                cx,
                "calculate-layout",
                ApplicationCommand::CalculateLayout,
            ))
            .child(button(cx, "undo-layout", ApplicationCommand::Undo))
            .child(button(cx, "redo-layout", ApplicationCommand::Redo))
            .into_any_element()
    }

    fn diagram_body(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = &self.resolved_view else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new("no-view", IconName::Network, "No diagram selected")
                        .body("Pick a view in the drawer on the left."),
                )
                .into_any_element();
        };
        if let Some(image) = &view.image {
            let mermaid = self
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.mermaid_source(image, self.dark));
            return image_view_page(view, image.clone(), mermaid, cx);
        }
        if view.elements.is_empty() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new("empty-view", IconName::Network, "This view has no elements")
                        .body("The workspace lists no placed elements for this view."),
                )
                .into_any_element();
        }
        if let Some(canvas) = &self.canvas {
            return div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(canvas.clone())
                .into_any_element();
        }
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                EmptyState::new("canvas-missing", IconName::Network, "Diagram unavailable")
                    .body("The view could not be drawn."),
            )
            .into_any_element()
    }

    fn docs_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(workspace) = &self.workspace else {
            return div().into_any_element();
        };
        if workspace.sections.is_empty() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new(
                        "no-docs",
                        IconName::BookOpen,
                        "No documentation in this workspace",
                    )
                    .body("Add a documentation section to workspace.json to read it here."),
                )
                .into_any_element();
        }
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let selected = self
            .selected_section
            .as_ref()
            .and_then(|key| {
                workspace
                    .sections
                    .iter()
                    .find(|section| &section.key == key)
            })
            .unwrap_or(&workspace.sections[0]);
        let selected_key = selected.key.clone();
        let body = without_leading_heading(&selected.content);
        let outline = ely_gpui_component::documents::outline(&body);
        let table_of_contents = (!outline.is_empty()).then(|| {
            let mut toc = TableOfContents::new("doc-toc", &self.doc_sections);
            for (anchor, label, depth) in outline {
                toc = toc.entry(anchor, label, depth);
            }
            toc
        });

        let rows: Vec<AnyElement> = workspace
            .sections
            .iter()
            .enumerate()
            .map(|(index, section)| {
                let key = section.key.clone();
                ListItem::new(("doc-row", index), section.title.clone())
                    .description(section.scope_label.clone())
                    .selected(section.key == selected_key)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_section(key.clone(), cx);
                    }))
                    .into_any_element()
            })
            .collect();

        let sidebar = div()
            .w(px(310.0))
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(44.0))
                    .px(px(16.0))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Documentation"),
                    )
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xs))
                            .text_color(colors.fg_subtle)
                            .child(workspace.sections.len().to_string()),
                    ),
            )
            .child(
                ScrollArea::new("docs-list-scroll")
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .p_2()
                            .children(rows)
                            .when_some(table_of_contents, |list, toc| {
                                list.child(
                                    div()
                                        .mt_2()
                                        .pt_2()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .border_t_1()
                                        .border_color(colors.border)
                                        .child(
                                            div()
                                                .px_3()
                                                .text_size(theme.text_size(TextSize::Xs))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(colors.fg_subtle)
                                                .child("On this page"),
                                        )
                                        .child(toc),
                                )
                            }),
                    ),
            );

        let section_key = selected.key.clone();
        let base: Arc<std::path::Path> = workspace
            .path
            .parent()
            .map(Arc::from)
            .unwrap_or_else(|| Arc::from(std::path::Path::new(".")));
        let content = MarkdownRenderer::new(format!("doc-markdown-{section_key}"), body)
            .base(base)
            .sections(&self.doc_sections)
            .on_link(cx.listener(|this, url, _, cx| {
                this.open_markdown_link(url, cx);
            }));

        let main = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(colors.bg)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px(px(32.0))
                    .pt(px(24.0))
                    .pb(px(16.0))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xs))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.fg_subtle)
                            .child(selected.scope_label.clone()),
                    )
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xxl))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .child(selected.title.clone()),
                    ),
            )
            .child(
                ScrollArea::new("docs-scroll")
                    .vertical()
                    .track_scroll(&self.doc_scroll)
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(860.0))
                            .mx_auto()
                            .px(px(32.0))
                            .py(px(24.0))
                            .child(content),
                    ),
            );

        div()
            .size_full()
            .flex()
            .min_h_0()
            .child(sidebar)
            .child(main)
            .into_any_element()
    }

    fn decisions_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(workspace) = &self.workspace else {
            return div().into_any_element();
        };
        if workspace.decisions.is_empty() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new(
                        "no-decisions",
                        IconName::GitBranch,
                        "No decisions in this workspace",
                    )
                    .body("Decision records appear here when the workspace carries them."),
                )
                .into_any_element();
        }
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let filtered: Vec<&Decision> = workspace
            .decisions
            .iter()
            .filter(|decision| {
                self.decision_filter
                    .as_deref()
                    .is_none_or(|scope| decision.scope_key == scope)
            })
            .collect();
        let selected = self
            .selected_decision
            .as_ref()
            .and_then(|key| {
                filtered
                    .iter()
                    .copied()
                    .find(|decision| &decision.key == key)
            })
            .or_else(|| filtered.first().copied())
            .unwrap_or(&workspace.decisions[0]);
        let selected_key = selected.key.clone();

        let scopes: Vec<&str> = {
            let mut seen = Vec::new();
            for decision in &workspace.decisions {
                if !seen.contains(&decision.scope_key.as_str()) {
                    seen.push(decision.scope_key.as_str());
                }
            }
            seen
        };
        let scope_choices: Vec<Choice> =
            std::iter::once(Choice::new("", "All documentation scopes"))
                .chain(scopes.iter().map(|scope| {
                    let label = workspace
                        .decisions
                        .iter()
                        .find(|decision| decision.scope_key == *scope)
                        .map(|decision| decision.scope_label.clone())
                        .unwrap_or_else(|| (*scope).to_string());
                    Choice::new((*scope).to_string(), label)
                }))
                .collect();

        let filter_value = self.decision_filter.clone().unwrap_or_default();
        let filter_control = (scopes.len() > 1).then(|| {
            Select::new("decision-scope-filter", scope_choices)
                .selected(filter_value)
                .placeholder("All documentation scopes")
                .size(ControlSize::Sm)
                .on_change(cx.listener(|this, value: &SharedString, _, cx| {
                    this.set_decision_filter(value.to_string(), cx);
                }))
        });

        let rows: Vec<AnyElement> = filtered
            .iter()
            .enumerate()
            .map(|(index, decision)| {
                let key = decision.key.clone();
                ListItem::new(
                    ("decision-row", index),
                    format!("{}  {}", decision_number(&decision.number), decision.title),
                )
                .description(decision.scope_label.clone())
                .selected(decision.key == selected_key)
                .trailing(
                    Badge::new(if decision.status.trim().is_empty() {
                        "Draft"
                    } else {
                        decision.status.as_str()
                    })
                    .tone(status_tone(&decision.status))
                    .dot(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_decision(key.clone(), cx);
                }))
                .into_any_element()
            })
            .collect();

        let sidebar = div()
            .w(px(360.0))
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px(px(14.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(theme.text_size(TextSize::Sm))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Decisions"),
                            )
                            .child(
                                div()
                                    .text_size(theme.text_size(TextSize::Xs))
                                    .text_color(colors.fg_subtle)
                                    .child(filtered.len().to_string()),
                            ),
                    )
                    .when_some(filter_control, |header, control| header.child(control)),
            )
            .child(
                ScrollArea::new("decisions-list-scroll")
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(div().flex().flex_col().gap_0p5().p_2().children(rows)),
            );

        let base: Arc<std::path::Path> = workspace
            .path
            .parent()
            .map(Arc::from)
            .unwrap_or_else(|| Arc::from(std::path::Path::new(".")));
        let body = without_leading_heading(&selected.content);
        let content = MarkdownRenderer::new(format!("decision-markdown-{}", selected.key), body)
            .base(base)
            .on_link(cx.listener(|this, url, _, cx| {
                this.open_markdown_link(url, cx);
            }));

        let main = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(colors.bg)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px(px(32.0))
                    .pt(px(24.0))
                    .pb(px(16.0))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Badge::new(format!("ADR {}", decision_number(&selected.number)))
                                    .tone(Tone::Neutral),
                            )
                            .child(
                                Badge::new(if selected.status.trim().is_empty() {
                                    "Draft"
                                } else {
                                    selected.status.as_str()
                                })
                                .tone(status_tone(&selected.status))
                                .dot(),
                            )
                            .when(!selected.date.trim().is_empty(), |row| {
                                row.child(
                                    div()
                                        .text_size(theme.text_size(TextSize::Sm))
                                        .text_color(colors.fg_subtle)
                                        .child(date_only(&selected.date)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xxl))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .child(selected.title.clone()),
                    ),
            )
            .child(
                ScrollArea::new("decision-scroll")
                    .vertical()
                    .track_scroll(&self.decision_scroll)
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(860.0))
                            .mx_auto()
                            .px(px(32.0))
                            .py(px(24.0))
                            .child(content),
                    ),
            );

        div()
            .size_full()
            .flex()
            .min_h_0()
            .child(sidebar)
            .child(main)
            .into_any_element()
    }

    fn dashboard_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(project) = &self.project_dir else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(18.0))
            .py(px(12.0))
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .child(
                div()
                    .text_size(theme.text_size(TextSize::Lg))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.fg)
                    .child("Workspace files"),
            )
            .child(
                div()
                    .text_size(theme.text_size(TextSize::Xs))
                    .text_color(colors.fg_subtle)
                    .child(self.workspace_files.len().to_string()),
            );
        if self.workspace_files.is_empty() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_8()
                        .child(
                            EmptyState::new(
                                "no-workspace-files",
                                IconName::FolderOpen,
                                "No workspace files in this project",
                            )
                            .body("This project has no workspace.json or *.dsl file yet."),
                        ),
                )
                .into_any_element();
        }
        let rows: Vec<AnyElement> = self
            .workspace_files
            .iter()
            .enumerate()
            .map(|(index, file)| {
                let selected = self.selected_workspace.as_deref() == Some(file.as_path());
                let relative = file.strip_prefix(project).unwrap_or(file);
                let title = relative.to_string_lossy().into_owned();
                let description = file.to_string_lossy().into_owned();
                let path = file.clone();
                ListItem::new(("workspace-file", index), title)
                    .description(description)
                    .selected(selected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_workspace(path.clone(), window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(
                ScrollArea::new("workspace-files-scroll")
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(div().flex().flex_col().gap_0p5().p_4().children(rows)),
            )
            .into_any_element()
    }

    fn wizard_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let recent_rows: Vec<AnyElement> = self
            .recent_projects
            .entries()
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let title = project_directory_name(path);
                let description = path.to_string_lossy().into_owned();
                let path = path.clone();
                ListItem::new(("recent-project", index), title)
                    .description(description)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_recent_project(path.clone(), window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let recent_section = if recent_rows.is_empty() {
            div()
                .text_size(theme.text_size(TextSize::Sm))
                .text_color(colors.fg_muted)
                .child("No recent projects yet.")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(theme.text_size(TextSize::Xs))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg_subtle)
                        .child("Recent projects"),
                )
                .child(
                    ScrollArea::new("recent-projects-scroll")
                        .vertical()
                        .max_h(px(360.0))
                        .child(div().flex().flex_col().gap_0p5().children(recent_rows)),
                )
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .child(
                div()
                    .w_full()
                    .max_w(px(560.0))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xxl))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .child("Renderizr"),
                    )
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Md))
                            .text_color(colors.fg_muted)
                            .child(
                                "Open a project directory to browse its Structurizr workspaces.",
                            ),
                    )
                    .child(
                        Button::new(
                            "open-project-directory",
                            ApplicationCommand::OpenDirectory.title(),
                        )
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Md)
                        .icon(IconName::FolderOpen)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.run_application_command(
                                ApplicationCommand::OpenDirectory,
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(recent_section),
            )
            .into_any_element()
    }
}

fn project_directory_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| path.display().to_string())
}

fn choose_initial_page(workspace: &LoadedWorkspace, requested: Option<AppPage>) -> AppPage {
    let has_docs = !workspace.sections.is_empty();
    let has_decisions = !workspace.decisions.is_empty();
    match requested {
        Some(AppPage::Dashboard) => AppPage::Dashboard,
        Some(AppPage::Documentation) if has_docs => AppPage::Documentation,
        Some(AppPage::Decisions) if has_decisions => AppPage::Decisions,
        Some(AppPage::Diagrams) => AppPage::Diagrams,
        Some(_) if !workspace.views.is_empty() => AppPage::Diagrams,
        Some(AppPage::Documentation) if has_decisions => AppPage::Decisions,
        _ if !workspace.views.is_empty() => AppPage::Diagrams,
        _ if has_docs => AppPage::Documentation,
        _ if has_decisions => AppPage::Decisions,
        _ => AppPage::Diagrams,
    }
}

fn image_view_page(
    view: &ResolvedView,
    image: crate::model::ImageContent,
    mermaid: Option<String>,
    cx: &mut Context<RenderizrApp>,
) -> AnyElement {
    let theme = cx.theme();
    let colors = theme.colors.clone();
    let content = image
        .content
        .clone()
        .or_else(|| {
            if cx.theme().is_dark() {
                image.content_dark.clone()
            } else {
                image.content_light.clone()
            }
        })
        .unwrap_or_default();
    let preview = if content.is_empty() {
        "This image view carries no content.".to_string()
    } else {
        content.chars().take(480).collect::<String>()
    };

    let body = if let Some(source) = mermaid {
        let source = normalize_mermaid_source(&source);
        div()
            .rounded(theme.radius(Radius::Lg))
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .p_4()
            .child(Diagram::new(format!("mermaid-image-{}", view.key), source))
            .into_any_element()
    } else if let Some(image) = inline_image(&content) {
        div()
            .rounded(theme.radius(Radius::Lg))
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .p_4()
            .child(
                ElyImage::new(format!("inline-image-{}", view.key), image)
                    .fit(ObjectFit::Contain)
                    .w_full()
                    .h(px(520.0)),
            )
            .into_any_element()
    } else {
        let open_url = content.clone();
        div()
            .rounded(theme.radius(Radius::Lg))
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Badge::new("Image view").tone(Tone::Info))
                    .when(image.content_type.is_some(), |row| {
                        row.child(
                            div()
                                .text_size(theme.text_size(TextSize::Xs))
                                .text_color(colors.fg_subtle)
                                .child(image.content_type.clone().unwrap_or_default()),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(theme.text_size(TextSize::Sm))
                    .text_color(colors.fg_muted)
                    .child(
                        "This image view does not carry Mermaid source or inline image data. Its stored reference is shown below.",
                    ),
            )
            .child(
                div()
                    .p_3()
                    .rounded(theme.radius(Radius::Md))
                    .bg(colors.sunken)
                    .font_family(theme.mono_family.clone())
                    .text_size(theme.text_size(TextSize::Xs))
                    .text_color(colors.fg_muted)
                    .child(preview),
            )
            .when(
                content.starts_with("http://") || content.starts_with("https://"),
                |card| {
                    card.child(
                        Button::new("open-image-source", "Open source")
                            .variant(ButtonVariant::Secondary)
                            .size(ControlSize::Sm)
                            .icon(IconName::ExternalLink)
                            .on_click(move |_, _, cx| cx.open_url(&open_url)),
                    )
                },
            )
            .into_any_element()
    };

    div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .bg(colors.bg)
        .child(
            ScrollArea::new("image-view-scroll")
                .vertical()
                .size_full()
                .child(
                    div()
                        .w_full()
                        .max_w(px(1060.0))
                        .mx_auto()
                        .px(px(32.0))
                        .py(px(32.0))
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            div()
                                .text_size(theme.text_size(TextSize::Xxl))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(view.title.clone()),
                        )
                        .when(!view.description.trim().is_empty(), |page| {
                            page.child(
                                div()
                                    .text_size(theme.text_size(TextSize::Md))
                                    .text_color(colors.fg_muted)
                                    .child(view.description.clone()),
                            )
                        })
                        .child(body),
                ),
        )
        .into_any_element()
}

impl RenderizrApp {
    fn window_frame(&self, content: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        div()
            .id("renderizr-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.colors.bg)
            .text_color(theme.colors.fg)
            .font_family(theme.font_family.clone())
            .text_size(theme.text_size(TextSize::Base))
            .track_focus(&self.root_focus)
            .on_action(cx.listener(Self::open_directory_action))
            .on_action(cx.listener(Self::open_recent_project_action))
            .on_action(cx.listener(Self::open_recent_workspace_action))
            .on_action(cx.listener(Self::toggle_command_palette_action))
            .child(self.menu_bar(cx))
            .child(div().flex_1().min_h_0().child(content))
            .when(self.palette_open, |frame| {
                frame.child(self.command_palette_overlay(cx))
            })
            .child(ToastViewport::new("toasts", &self.toaster))
            .into_any_element()
    }
}

impl Render for RenderizrApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(error) = self.startup_error.clone() {
            let content = div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .child(
                    ErrorView::new(
                        "project-load-error",
                        IconName::TriangleAlert,
                        "Could not open project",
                    )
                    .detail(error),
                )
                .into_any_element();
            return self.window_frame(content, cx);
        }
        if self.project_dir.is_none() {
            let body = self.wizard_page(cx);
            return self.window_frame(body, cx);
        }
        let body = if let Some(error) = &self.load_error {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_8()
                .child(
                    ErrorView::new(
                        "workspace-load-error",
                        IconName::TriangleAlert,
                        "Could not open workspace",
                    )
                    .detail(error.clone()),
                )
                .into_any_element()
        } else {
            match self.page {
                AppPage::Dashboard => self.dashboard_page(cx),
                AppPage::Diagrams => self.diagrams_page(window, cx),
                AppPage::Documentation => self.docs_page(cx),
                AppPage::Decisions => self.decisions_page(cx),
            }
        };

        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.header(cx))
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element();
        self.window_frame(content, cx)
    }
}

fn decision_number(id: &str) -> String {
    if id.chars().all(|character| character.is_ascii_digit()) && !id.is_empty() {
        let padded = format!("{id:0>4}");
        padded
    } else {
        id.to_string()
    }
}

fn status_tone(status: &str) -> Tone {
    match status.trim().to_ascii_lowercase().as_str() {
        "accepted" | "amended" | "approved" => Tone::Success,
        "proposed" | "draft" => Tone::Info,
        "rejected" | "deprecated" | "superseded" => Tone::Neutral,
        _ => Tone::Warning,
    }
}

fn without_leading_heading(markdown: &str) -> String {
    let trimmed = markdown.trim_start();
    let Some((line, rest)) = trimmed.split_once('\n') else {
        return if trimmed.starts_with("# ") {
            String::new()
        } else {
            trimmed.to_string()
        };
    };
    if line.starts_with("# ") && line.trim().len() > 2 {
        rest.trim_start_matches('\n').to_string()
    } else {
        trimmed.to_string()
    }
}

fn date_only(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        return String::new();
    }
    value.split(['T', ' ']).next().unwrap_or(value).to_string()
}

fn inline_image(content: &str) -> Option<Arc<gpui::Image>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let rest = content.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.to_ascii_lowercase().contains(";base64") {
        return None;
    }
    let mime = meta.split(';').next()?.trim();
    let format = gpui::ImageFormat::from_mime_type(mime)?;
    let bytes = STANDARD.decode(payload.trim()).ok()?;
    Some(Arc::new(gpui::Image::from_bytes(format, bytes)))
}

fn normalize_mermaid_source(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        let (line, newline) = match line.strip_suffix('\n') {
            Some(line) => (line.strip_suffix('\r').unwrap_or(line), "\n"),
            None => (line.strip_suffix('\r').unwrap_or(line), ""),
        };
        if let Some(colon) = line.find(':') {
            let (left, right) = line.split_at(colon);
            let mut cleaned = String::with_capacity(left.len());
            let mut previous = None;
            for character in left.chars() {
                if matches!(previous, Some('>' | 'x' | ')')) && matches!(character, '+' | '-') {
                    continue;
                }
                cleaned.push(character);
                previous = Some(character);
            }
            output.push_str(&cleaned);
            output.push_str(right);
        } else {
            output.push_str(line);
        }
        output.push_str(newline);
    }
    output
}

/// Builds the main window options for the application.
pub fn window_options(cx: &mut App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Renderizr".into()),
            ..TitlebarOptions::default()
        }),
        window_min_size: Some(Size::new(px(960.0), px(620.0))),
        ..WindowOptions::default()
    }
}
