//! The native GPUI application: window shell, diagram page and documentation.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use ely_gpui_component::{
    buttons::{Button, ButtonVariant, IconButton},
    data_display::{Badge, Tone},
    documents::Diagram,
    feedback::{ConfirmationCard, EmptyState, ErrorView, Toast, ToastViewport, Toaster},
    forms::{Checkbox, Choice, Down, Enter, Input, InputEvent, Select, TextInput, Up},
    layout::{Accordion, AccordionItem, ScrollArea, SplitPane},
    lists::{ListItem, TreeNode, TreeSelect},
    overlays::Dialog,
    primitives::{
        Backdrop, Divider, FocusRing, FocusScope, Icon, IconName, Image as ElyImage, Severity,
        Tooltip, raise,
    },
    theme::{
        ActiveTheme, ControlSize, Elevation, IconSize, Mode, Radius, TextSize, Theme as ElyTheme,
    },
    typography::KbdCombo,
};
use ferrum_flow::FlowCanvas;
#[cfg(not(target_os = "macos"))]
use gpui::WeakEntity;
use gpui::{
    Action, Anchor, AnyElement, App, AppContext as _, Axis, Bounds, Context, Entity, EntityId,
    FocusHandle, FontWeight, IntoElement, KeyBinding, KeyDownEvent, KeyUpEvent, Menu, MenuItem,
    MouseButton, ObjectFit, ParentElement, PathPromptOptions, Pixels, Point, Render, Role,
    SharedString, Size, Styled, Subscription, SystemMenuType, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, anchored, div, point, prelude::*, px, size,
};
use gpui_kit::base::{
    MarkdownExtensions, RangeHighlight, RenderedText, SelectionFormat, TextSelection,
    TextSelectionLayer, TextView, TextViewState,
};

use crate::{
    command::{
        ApplicationCommand, CLOSE_TAB_SHORTCUT, COMMAND_PALETTE_SHORTCUT,
        FIND_IN_DOCUMENT_SHORTCUT, NEW_WINDOW_SHORTCUT, NEXT_TAB_SHORTCUT, OPEN_DIRECTORY_SHORTCUT,
        OPEN_WITH_EDITOR_SHORTCUT, PREVIOUS_TAB_SHORTCUT, PaletteCommand, PaletteEntry,
        QUICK_OPEN_SHORTCUT, QUIT_SHORTCUT, filter_commands,
    },
    diagram::{self, AlignKind, DistributeKind, SpacePanState},
    document, document_view,
    instance::{FocusWake, ProjectAccess, ProjectInstanceLock, StartupInstance},
    linear::{
        self, ColumnIssues, IssueCreateInput, IssueQuery, IssueUpdateInput, LinearAssociations,
        LinearClient, LinearComment, LinearCredentials, LinearError, LinearIssue, LinearMetadata,
        LinearProject, LinearProjectAssociation, LinearTeam, LinearUser, StateKey, WorkflowState,
        active_members, default_state, priority_choices, sorted_states,
    },
    menu::{self, MenuEntry, MenuPlatform},
    model::{Decision, DocSection, ElementKind, LoadedWorkspace, ResolvedView, ViewType},
    project::{
        self, CLOSABLE_TAB_DEFAULTS, ClosableTabs, DocumentationSplit, RecentDocuments,
        RecentProjects, RecentWorkspaces, VisitedDocument, WorkspaceKind,
    },
    project_index::{
        self, Fingerprint, ProjectFileKind, ProjectIndex, ProjectSnapshot, QuickOpenItem,
        SessionWorkspace, WorkspaceObject, WorkspaceObjectKind,
    },
};

actions!(
    repotics,
    [
        NewWindow,
        OpenDirectory,
        OpenWithEditor,
        ToggleCommandPalette,
        ToggleQuickOpen,
        CloseTab,
        NextTab,
        PreviousTab,
        Quit,
        ShowAbout,
        FindInDocument,
        FindNextMatch,
        FindPreviousMatch
    ]
);

const DOCS_RAIL_BREAKPOINT: f32 = 1160.0;

#[derive(Clone, PartialEq, Action)]
#[action(namespace = repotics, no_json)]
pub struct OpenRecentProject {
    path: PathBuf,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = repotics, no_json)]
pub struct OpenRecentWorkspace {
    project: PathBuf,
    workspace: PathBuf,
}

#[derive(Clone, PartialEq, Action)]
#[action(namespace = repotics, no_json)]
pub struct RunApplicationCommand {
    command: ApplicationCommand,
}

/// Binds the application's shortcuts.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(NEW_WINDOW_SHORTCUT, NewWindow, None),
        KeyBinding::new(OPEN_DIRECTORY_SHORTCUT, OpenDirectory, None),
        KeyBinding::new(OPEN_WITH_EDITOR_SHORTCUT, OpenWithEditor, None),
        KeyBinding::new(COMMAND_PALETTE_SHORTCUT, ToggleCommandPalette, None),
        KeyBinding::new(QUICK_OPEN_SHORTCUT, ToggleQuickOpen, None),
        KeyBinding::new(CLOSE_TAB_SHORTCUT, CloseTab, None),
        KeyBinding::new(NEXT_TAB_SHORTCUT, NextTab, None),
        KeyBinding::new(PREVIOUS_TAB_SHORTCUT, PreviousTab, None),
        KeyBinding::new(QUIT_SHORTCUT, Quit, None),
        KeyBinding::new(FIND_IN_DOCUMENT_SHORTCUT, FindInDocument, None),
        KeyBinding::new("enter", FindNextMatch, Some("FindBar > ElyInput")),
        KeyBinding::new("shift-enter", FindPreviousMatch, Some("FindBar > ElyInput")),
    ]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SelectedDocument {
    WorkspaceSection(String),
    WorkspaceAdr(String),
    ProjectDocument(String),
    ProjectAdr(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DocumentLocation {
    WorkspaceFile(String),
    WorkspaceAdrs(String),
    ProjectFolder(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WorkspaceLoadTarget {
    Default,
    Documentation(Option<String>),
    Adrs(Option<String>),
    StartupAdrs,
}

/// The reader pages, including the active closable tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPage {
    Dashboard,
    Diagrams,
    Documentation,
    Linear,
    ClosableTab,
}

impl AppPage {
    pub fn slug(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Diagrams => "diagrams",
            Self::Documentation => "docs",
            Self::Linear => "linear",
            Self::ClosableTab => "tab",
        }
    }
}

/// One tab in the Header strip, in strip order.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HeaderTab {
    Page(AppPage),
    Closable(VisitedDocument),
}

impl HeaderTab {
    fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Page(left), Self::Page(right)) => left == right,
            (Self::Closable(left), Self::Closable(right)) => left.same_target(right),
            _ => false,
        }
    }
}

/// The page requested at startup, including the CLI ADRs alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupPage {
    Dashboard,
    Diagrams,
    Documentation,
    Adrs,
    Linear,
}

impl StartupPage {
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug.trim().to_ascii_lowercase().as_str() {
            "dashboard" => Some(Self::Dashboard),
            "diagrams" | "views" => Some(Self::Diagrams),
            "docs" | "documentation" => Some(Self::Documentation),
            "adrs" | "decisions" => Some(Self::Adrs),
            "linear" => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Startup choices applied when the window first opens.
#[derive(Debug, Clone, Default)]
pub struct StartupOptions {
    pub project: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
    pub page: Option<StartupPage>,
    pub view: Option<String>,
    pub edit: bool,
    pub dark: bool,
    pub editor: Option<String>,
}

enum LinearLoad<T> {
    Idle,
    Loading,
    Loaded(T),
    Failed(String),
}

const LINEAR_BOARD_FRESHNESS_SECS: u64 = 5 * 60;

#[derive(Default)]
struct LinearBoardCacheEntry {
    columns: Vec<LinearColumnState>,
    project_filter: Option<String>,
    mine_only: bool,
    last_success_at: Option<u64>,
    last_attempt_at: Option<u64>,
    in_flight: Option<u64>,
    error: Option<String>,
    generation: u64,
}

impl LinearBoardCacheEntry {
    fn has_snapshot(&self) -> bool {
        self.last_success_at.is_some()
    }

    fn loading(&self) -> bool {
        self.in_flight.is_some()
    }

    fn begin_refresh(&mut self, request_id: u64) {
        self.in_flight = Some(request_id);
        self.error = None;
        self.generation = self.generation.wrapping_add(1);
        for column in &mut self.columns {
            column.loading_more = false;
            column.error = None;
        }
    }

    fn apply_refresh_success(&mut self, columns: Vec<LinearColumnState>, now: u64) {
        self.columns = columns;
        self.last_success_at = Some(now);
        self.last_attempt_at = Some(now);
        self.in_flight = None;
        self.error = None;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Records a failed refresh. Returns whether a snapshot was kept, so the
    /// caller can show a toast instead of replacing the board with an error view.
    fn apply_refresh_failure(&mut self, message: String, now: u64) -> bool {
        let had_snapshot = self.has_snapshot();
        self.in_flight = None;
        self.last_attempt_at = Some(now);
        if had_snapshot {
            self.error = None;
        } else {
            self.columns.clear();
            self.error = Some(message);
        }
        had_snapshot
    }

    fn cancel_in_flight(&mut self, request_id: u64) {
        if self.in_flight == Some(request_id) {
            self.in_flight = None;
        }
    }

    fn invalidate_snapshot(&mut self) {
        self.columns.clear();
        self.last_success_at = None;
        self.last_attempt_at = None;
        self.error = None;
        self.in_flight = None;
        self.generation = self.generation.wrapping_add(1);
    }

    fn apply_load_more(&mut self, key: &StateKey, page: linear::IssuePage) {
        if let Some(column) = self.columns.iter_mut().find(|column| column.key == *key) {
            column.loading_more = false;
            column.issues.extend(page.issues);
            column.has_more = page.has_more;
            column.end_cursor = page.end_cursor;
        }
    }

    fn set_load_more_error(&mut self, key: &StateKey, error: Option<String>) {
        if let Some(column) = self.columns.iter_mut().find(|column| column.key == *key) {
            column.loading_more = false;
            column.error = error;
        }
    }

    fn set_project_filter(&mut self, project_filter: Option<String>) -> bool {
        if self.project_filter == project_filter {
            return false;
        }
        self.project_filter = project_filter;
        self.invalidate_snapshot();
        true
    }

    fn set_mine_only(&mut self, mine_only: bool) -> bool {
        if self.mine_only == mine_only {
            return false;
        }
        self.mine_only = mine_only;
        self.invalidate_snapshot();
        true
    }
}

type LinearBoardCacheMap = HashMap<PathBuf, HashMap<String, LinearBoardCacheEntry>>;

fn linear_board_auto_refresh_allowed(
    last_success_at: Option<u64>,
    last_attempt_at: Option<u64>,
    now: u64,
) -> bool {
    if let Some(success) = last_success_at
        && now.saturating_sub(success) < LINEAR_BOARD_FRESHNESS_SECS
    {
        return false;
    }
    if let Some(attempt) = last_attempt_at
        && now.saturating_sub(attempt) < LINEAR_BOARD_FRESHNESS_SECS
    {
        return false;
    }
    true
}

struct LinearColumnState {
    key: StateKey,
    label: String,
    issues: Vec<LinearIssue>,
    has_more: bool,
    end_cursor: Option<String>,
    loading_more: bool,
    error: Option<String>,
}

struct PendingLinearSwitch {
    credentials: LinearCredentials,
    remove_count: usize,
    current_workspace: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
struct LinearFormSnapshot {
    title: String,
    description: String,
    project: Option<String>,
    team: Option<String>,
    state: Option<String>,
    assignee: Option<String>,
    priority: i32,
}

enum LinearDialogMode {
    Edit {
        issue: LinearIssue,
        project_name: Option<String>,
        team_name: String,
        team_states: Vec<WorkflowState>,
        team_members: Vec<LinearUser>,
    },
    Create {
        projects: Vec<(String, String)>,
        metadata: LinearMetadata,
    },
    CreateLoading,
}

enum LinearMutation {
    Create {
        input: IssueCreateInput,
    },
    Update {
        issue_id: String,
        input: IssueUpdateInput,
    },
}

struct PendingExternalLink {
    url: String,
    anchor: Point<Pixels>,
    viewport: Size<Pixels>,
    scroll_offset: Point<Pixels>,
    page: AppPage,
    selected_document: Option<SelectedDocument>,
    active_closable_tab: Option<VisitedDocument>,
    text_state: EntityId,
    previous_focus: Option<FocusHandle>,
}

struct LinearIssueDialog {
    mode: LinearDialogMode,
    title_input: Entity<TextInput>,
    description_input: Entity<TextInput>,
    selected_project: Option<String>,
    selected_team: Option<String>,
    selected_state: Option<String>,
    selected_assignee: Option<String>,
    selected_priority: i32,
    initial: LinearFormSnapshot,
    comments: Vec<LinearComment>,
    comments_loading: bool,
    comments_error: Option<String>,
    comments_generation: u64,
    saving: bool,
    confirm_discard: bool,
    _subscriptions: Vec<Subscription>,
}

enum ProjectInstanceAccess {
    Granted(Option<ProjectInstanceLock>),
    HandedOff,
    Refused,
}

/// The root view of the Repotics desktop application.
pub struct RepoticsApp {
    startup: StartupOptions,
    focus_wake: Arc<FocusWake>,
    instance_lock: Option<ProjectInstanceLock>,
    project_dir: Option<PathBuf>,
    workspace_files: Vec<PathBuf>,
    selected_workspace: Option<PathBuf>,
    workspace: Option<LoadedWorkspace>,
    workspace_is_dsl: bool,
    startup_error: Option<String>,
    load_error: Option<String>,
    recent_projects: RecentProjects,
    recent_workspaces: RecentWorkspaces,
    recent_documents: RecentDocuments,
    closable_tabs: ClosableTabs,
    active_closable_tab: Option<VisitedDocument>,
    page: AppPage,
    tab_strip_scroll: gpui::ScrollHandle,
    revealed_header_tab: Option<(usize, HeaderTab)>,
    dark: bool,
    editor: Option<String>,
    current_view: Option<String>,
    resolved_view: Option<ResolvedView>,
    canvas: Option<Entity<FlowCanvas>>,
    canvas_subscription: Option<Subscription>,
    edit_mode: bool,
    dirty: Arc<AtomicBool>,
    space_pan: Arc<SpacePanState>,
    selected_document: Option<SelectedDocument>,
    document_location: Option<DocumentLocation>,
    doc_include_subfolders: bool,
    documentation_split: DocumentationSplit,
    decision_filter: Option<String>,
    window_id: gpui::WindowId,
    doc_scroll: gpui::ScrollHandle,
    doc_text_state: Entity<TextViewState>,
    doc_markdown_extensions: MarkdownExtensions,
    doc_code_highlighter: document_view::CodeHighlighter,
    doc_toc_open: bool,
    doc_toc_focus: FocusHandle,
    doc_toc_previous_focus: Option<FocusHandle>,
    find_open: bool,
    find_input: Entity<TextInput>,
    find_previous_focus: Option<FocusHandle>,
    find_query: String,
    find_matches: Vec<Range<usize>>,
    find_current: usize,
    find_searched: Option<RenderedText>,
    find_text_subscription: Option<Subscription>,
    _find_input_subscription: Subscription,
    external_link_confirmation: Option<PendingExternalLink>,
    external_link_focus: FocusHandle,
    root_focus: FocusHandle,
    palette_open: bool,
    palette_input: Entity<TextInput>,
    palette_focus: FocusHandle,
    palette_previous_focus: Option<FocusHandle>,
    palette_selected: usize,
    palette_scroll: gpui::ScrollHandle,
    _palette_input_subscription: Subscription,
    quick_open_open: bool,
    quick_open_input: Entity<TextInput>,
    quick_open_focus: FocusHandle,
    quick_open_previous_focus: Option<FocusHandle>,
    quick_open_selected: usize,
    quick_open_scroll: gpui::ScrollHandle,
    _quick_open_input_subscription: Subscription,
    project_index: Option<ProjectIndex>,
    project_snapshot: ProjectSnapshot,
    session_workspaces: Vec<SessionWorkspace>,
    project_generation: u64,
    project_index_tasks: usize,
    index_warning_shown: bool,
    about_open: bool,
    about_generation: u64,
    overview_open: bool,
    overview_generation: u64,
    linear_associations: LinearAssociations,
    linear_connection: Option<LinearCredentials>,
    linear_epoch: Arc<AtomicU64>,
    linear_store_lock: Arc<Mutex<()>>,
    linear_refresh_lock: Arc<Mutex<()>>,
    linear_metadata: LinearLoad<LinearMetadata>,
    linear_metadata_generation: u64,
    linear_boards: LinearBoardCacheMap,
    linear_board_request_seq: u64,
    linear_dialog: Option<LinearIssueDialog>,
    linear_dialog_generation: u64,
    linear_switch: Option<PendingLinearSwitch>,
    linear_signing_in: bool,
    linear_configuration_open: bool,
    menus_dirty: bool,
    toaster: Entity<Toaster>,
}

impl RepoticsApp {
    /// Opens the project or the project wizard into the application view.
    pub fn new(
        options: StartupOptions,
        instance: StartupInstance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let StartupInstance {
            wake: focus_wake,
            lock: initial_lock,
        } = instance;
        let focus_handle = window.window_handle();
        let toaster = cx.new(|_| Toaster::default());
        let doc_scroll = gpui::ScrollHandle::new();
        let doc_text_state = cx.new(|cx| TextViewState::markdown("", cx));
        let doc_markdown_extensions = document_view::markdown_extensions();
        let doc_code_highlighter = document_view::code_block_highlighter(&cx.theme().colors.syntax);
        let window_id = window.window_handle().window_id();
        let palette_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Type a command")
                .label("Search commands")
        });
        let palette_input_subscription = cx.subscribe(
            &palette_input,
            |this: &mut RepoticsApp, _, event: &InputEvent, cx| {
                if *event == InputEvent::Changed {
                    this.palette_selected = 0;
                    this.palette_scroll.set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
            },
        );
        let quick_open_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Type a file or workspace object")
                .label("Search files and workspace objects")
        });
        let quick_open_input_subscription = cx.subscribe(
            &quick_open_input,
            |this: &mut RepoticsApp, _, event: &InputEvent, cx| {
                if *event == InputEvent::Changed {
                    this.quick_open_selected = 0;
                    this.quick_open_scroll.set_offset(point(px(0.0), px(0.0)));
                    cx.notify();
                }
            },
        );
        let find_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Find in document")
                .label("Search document")
        });
        let find_input_subscription = cx.subscribe(
            &find_input,
            |this: &mut RepoticsApp, _, event: &InputEvent, cx| {
                if *event == InputEvent::Changed && this.find_open {
                    let query = this.find_input.read(cx).text().to_string();
                    if query != this.find_query {
                        this.find_query = query;
                        this.refresh_find_query(cx);
                    }
                }
            },
        );
        let palette_focus = cx.focus_handle();
        let quick_open_focus = cx.focus_handle();
        let doc_toc_focus = cx.focus_handle();
        let external_link_focus = cx.focus_handle();
        let root_focus = cx.focus_handle();
        let dark = options.dark || cx.theme().is_dark();
        let editor = options.editor.clone();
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
        let (linear_connection, linear_load_error) = match linear::credentials::load() {
            Ok(credentials) => (credentials, None),
            Err(error) => (None, Some(error.message())),
        };
        let mut app = Self {
            startup,
            focus_wake: focus_wake.clone(),
            instance_lock: initial_lock,
            project_dir: None,
            workspace_files: Vec::new(),
            selected_workspace: None,
            workspace: None,
            workspace_is_dsl: false,
            startup_error: None,
            load_error: None,
            recent_projects: RecentProjects::open(),
            recent_workspaces: RecentWorkspaces::open(),
            recent_documents: RecentDocuments::open(),
            closable_tabs: ClosableTabs::open(),
            active_closable_tab: None,
            page: AppPage::Dashboard,
            tab_strip_scroll: gpui::ScrollHandle::new(),
            revealed_header_tab: None,
            dark,
            editor,
            current_view: None,
            resolved_view: None,
            canvas: None,
            canvas_subscription: None,
            edit_mode: false,
            dirty: Arc::new(AtomicBool::new(false)),
            space_pan: Arc::new(SpacePanState::new()),
            selected_document: None,
            document_location: None,
            doc_include_subfolders: false,
            documentation_split: DocumentationSplit::open(),
            decision_filter: None,
            window_id,
            doc_scroll,
            doc_text_state,
            doc_markdown_extensions,
            doc_code_highlighter,
            doc_toc_open: false,
            doc_toc_focus,
            doc_toc_previous_focus: None,
            find_open: false,
            find_input,
            find_previous_focus: None,
            find_query: String::new(),
            find_matches: Vec::new(),
            find_current: 0,
            find_searched: None,
            find_text_subscription: None,
            _find_input_subscription: find_input_subscription,
            external_link_confirmation: None,
            external_link_focus,
            root_focus,
            palette_open: false,
            palette_input,
            palette_focus,
            palette_previous_focus: None,
            palette_selected: 0,
            palette_scroll: gpui::ScrollHandle::new(),
            _palette_input_subscription: palette_input_subscription,
            quick_open_open: false,
            quick_open_input,
            quick_open_focus,
            quick_open_previous_focus: None,
            quick_open_selected: 0,
            quick_open_scroll: gpui::ScrollHandle::new(),
            _quick_open_input_subscription: quick_open_input_subscription,
            project_index: None,
            project_snapshot: ProjectSnapshot::default(),
            session_workspaces: Vec::new(),
            project_generation: 0,
            project_index_tasks: 0,
            index_warning_shown: false,
            about_open: false,
            about_generation: 0,
            overview_open: false,
            overview_generation: 0,
            linear_associations: LinearAssociations::open(),
            linear_connection,
            linear_epoch: Arc::new(AtomicU64::new(0)),
            linear_store_lock: Arc::new(Mutex::new(())),
            linear_refresh_lock: Arc::new(Mutex::new(())),
            linear_metadata: LinearLoad::Idle,
            linear_metadata_generation: 0,
            linear_boards: LinearBoardCacheMap::new(),
            linear_board_request_seq: 0,
            linear_dialog: None,
            linear_dialog_generation: 0,
            linear_switch: None,
            linear_signing_in: false,
            linear_configuration_open: false,
            menus_dirty: false,
            toaster,
        };
        project_index::prune_application_orphans();
        if let Some(error) = linear_load_error {
            log::warn!("Could not unlock Linear credentials: {error}");
            app.notify(
                format!("Could not unlock Linear credentials: {error}"),
                Severity::Danger,
                cx,
            );
        }
        window.focus(&app.root_focus, cx);
        cx.spawn(async move |_this, cx| {
            loop {
                focus_wake.waiter().await;
                let focused = focus_handle.update(cx, |_view, window, app| {
                    app.activate(true);
                    window.activate_window();
                });
                if focused.is_err() {
                    break;
                }
            }
        })
        .detach();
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
        let view_for_close = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            view_for_close
                .update(cx, |this, cx| this.can_quit(cx))
                .unwrap_or(true)
        });
        app
    }

    fn open_project(
        &mut self,
        project: PathBuf,
        explicit: Option<PathBuf>,
        requested_page: Option<StartupPage>,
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
        let same_project = self.project_dir.as_deref() == Some(project_dir.as_path());
        let new_lock = if same_project {
            None
        } else {
            match self.acquire_project_instance(&project_dir, initial, cx) {
                ProjectInstanceAccess::Granted(lock) => lock,
                ProjectInstanceAccess::HandedOff => {
                    if !initial {
                        self.notify(
                            format!(
                                "{} is already open in another Repotics window; brought that window to the front.",
                                project_dir.display()
                            ),
                            Severity::Warning,
                            cx,
                        );
                    }
                    return;
                }
                ProjectInstanceAccess::Refused => return,
            }
        };
        if !initial && self.refuse_unsaved_edits(cx) {
            return;
        }
        if !same_project {
            match new_lock {
                Some(lock) => self.instance_lock = Some(lock),
                None => {
                    if self
                        .instance_lock
                        .as_ref()
                        .is_some_and(|held| held.root() != project_dir.as_path())
                    {
                        self.instance_lock = None;
                    }
                }
            }
        }
        self.startup_error = None;
        self.clear_workspace_state(cx);
        self.project_dir = Some(project_dir.clone());
        window.set_window_title(&window_title(Some(&project_dir)));
        self.linear_dialog_generation = self.linear_dialog_generation.wrapping_add(1);
        self.linear_dialog = None;
        self.linear_switch = None;
        self.linear_configuration_open = false;
        self.workspace_files = project::discover_workspace_files(&project_dir);
        self.page = AppPage::Dashboard;
        self.tab_strip_scroll.set_offset(point(px(0.0), px(0.0)));
        self.revealed_header_tab = None;
        if let Err(error) = self.recent_projects.record(&project_dir) {
            log::warn!("Could not record recent project: {error:#}");
        }
        self.sync_menus(cx);
        self.initialize_project_index(&project_dir, cx);
        self.start_project_refresh(cx);
        if matches!(
            requested_page,
            Some(StartupPage::Documentation | StartupPage::Adrs)
        ) && self.project_snapshot.files.is_empty()
        {
            self.apply_snapshot(project_index::scan_project_snapshot(&project_dir), cx);
        }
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
        let mut workspace_loaded = false;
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
            workspace_loaded = true;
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
            workspace_loaded = true;
        }
        if !workspace_loaded {
            self.apply_project_page_request(requested_page, cx);
        }
        if self.page == AppPage::Linear {
            self.ensure_linear_board_refreshed(cx);
        } else if self.page == AppPage::Dashboard
            && self.linear_connection.is_some()
            && matches!(self.linear_metadata, LinearLoad::Idle)
        {
            self.start_linear_metadata_refresh(cx);
        }
        self.sync_menus(cx);
        cx.notify();
    }

    fn acquire_project_instance(
        &mut self,
        project_dir: &Path,
        initial: bool,
        cx: &mut Context<Self>,
    ) -> ProjectInstanceAccess {
        if self
            .instance_lock
            .as_ref()
            .is_some_and(|lock| lock.root() == project_dir)
        {
            return ProjectInstanceAccess::Granted(None);
        }
        match crate::instance::acquire_project(project_dir, self.focus_wake.clone()) {
            Ok(ProjectAccess::Acquired(lock)) => ProjectInstanceAccess::Granted(Some(lock)),
            Ok(ProjectAccess::Unguarded) => ProjectInstanceAccess::Granted(None),
            Ok(ProjectAccess::HandedOff) => ProjectInstanceAccess::HandedOff,
            Err(message) => {
                if initial {
                    self.startup_error = Some(message);
                } else {
                    self.notify(message, Severity::Danger, cx);
                }
                ProjectInstanceAccess::Refused
            }
        }
    }

    fn apply_project_page_request(
        &mut self,
        requested_page: Option<StartupPage>,
        cx: &mut Context<Self>,
    ) {
        if requested_page == Some(StartupPage::Linear) && self.has_linear_tab() {
            self.active_closable_tab = None;
            self.page = AppPage::Linear;
            return;
        }
        let requested_docs = matches!(
            requested_page,
            Some(StartupPage::Documentation | StartupPage::Adrs)
        );
        if !requested_docs || !self.has_reader_documents() {
            return;
        }
        self.active_closable_tab = None;
        self.page = AppPage::Documentation;
        let first_project_adr = self
            .project_snapshot
            .project_markdown_files()
            .into_iter()
            .find(|file| file.kind == ProjectFileKind::Adr)
            .map(|file| file.path.clone());
        if requested_page == Some(StartupPage::Adrs)
            && let Some(path) = first_project_adr
        {
            self.selected_document = Some(SelectedDocument::ProjectAdr(path.clone()));
            self.document_location = Some(DocumentLocation::ProjectFolder(
                document_parent(&path).to_string(),
            ));
            self.record_current_document();
            return;
        }
        self.reconcile_documentation_state(cx);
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
        self.space_pan = Arc::new(SpacePanState::new());
        self.selected_document = None;
        self.document_location = None;
        self.active_closable_tab = None;
        self.decision_filter = None;
        self.reset_doc_scroll(cx);
    }

    fn load_selected_workspace(
        &mut self,
        path: PathBuf,
        requested_page: Option<StartupPage>,
        requested_view: Option<String>,
        requested_edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = if matches!(requested_page, Some(StartupPage::Adrs)) {
            WorkspaceLoadTarget::StartupAdrs
        } else {
            WorkspaceLoadTarget::Default
        };
        self.load_selected_workspace_to(
            path,
            requested_page,
            requested_view,
            requested_edit,
            target,
            window,
            cx,
        );
    }

    fn load_selected_workspace_to(
        &mut self,
        path: PathBuf,
        requested_page: Option<StartupPage>,
        requested_view: Option<String>,
        requested_edit: bool,
        target: WorkspaceLoadTarget,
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
        self.space_pan = Arc::new(SpacePanState::new());
        self.selected_document = None;
        self.document_location = None;
        self.active_closable_tab = None;
        self.decision_filter = None;
        self.reset_find_bar(cx);
        self.doc_toc_open = false;
        self.page = AppPage::Dashboard;
        match project::load_workspace(&path) {
            Ok((workspace, kind)) => {
                if let Some(project_dir) = self.project_dir.as_deref()
                    && let Err(error) = self.recent_workspaces.record(project_dir, &path)
                {
                    log::warn!("Could not record recent workspace file: {error:#}");
                }
                self.workspace_is_dsl = kind == WorkspaceKind::Dsl;
                let project_has_docs = self
                    .project_snapshot
                    .files
                    .iter()
                    .any(|file| file.kind == ProjectFileKind::Document);
                let project_has_adrs = self
                    .project_snapshot
                    .files
                    .iter()
                    .any(|file| file.kind == ProjectFileKind::Adr);
                let page = choose_initial_page(
                    &workspace,
                    requested_page,
                    project_has_docs,
                    project_has_adrs,
                    self.has_linear_tab(),
                );
                let view_key = requested_view
                    .filter(|key| workspace.view(key).is_some())
                    .or_else(|| workspace.default_view.clone());
                let workspace_label = self
                    .project_dir
                    .as_deref()
                    .map(|project| workspace_file_label(project, &path));
                let first_project_adr = self
                    .project_snapshot
                    .project_markdown_files()
                    .into_iter()
                    .find(|file| file.kind == ProjectFileKind::Adr)
                    .map(|file| file.path.clone());
                let (selected_document, document_location) = if page == AppPage::Documentation {
                    match target {
                        WorkspaceLoadTarget::Default => (None, None),
                        WorkspaceLoadTarget::Documentation(requested_section) => {
                            let selected = requested_section
                                .filter(|key| {
                                    workspace.sections.iter().any(|section| section.key == *key)
                                })
                                .or_else(|| {
                                    workspace
                                        .sections
                                        .first()
                                        .map(|section| section.key.clone())
                                });
                            (
                                selected.map(SelectedDocument::WorkspaceSection),
                                workspace_label.clone().map(DocumentLocation::WorkspaceFile),
                            )
                        }
                        WorkspaceLoadTarget::Adrs(requested_adr) => {
                            let selected = requested_adr
                                .filter(|key| {
                                    workspace
                                        .decisions
                                        .iter()
                                        .any(|decision| decision.key == *key)
                                })
                                .or_else(|| {
                                    workspace
                                        .decisions
                                        .first()
                                        .map(|decision| decision.key.clone())
                                });
                            (
                                selected.map(SelectedDocument::WorkspaceAdr),
                                workspace_label.clone().map(DocumentLocation::WorkspaceAdrs),
                            )
                        }
                        WorkspaceLoadTarget::StartupAdrs => {
                            if !workspace.decisions.is_empty() {
                                (
                                    workspace.decisions.first().map(|decision| {
                                        SelectedDocument::WorkspaceAdr(decision.key.clone())
                                    }),
                                    workspace_label.clone().map(DocumentLocation::WorkspaceAdrs),
                                )
                            } else if let Some(path) = first_project_adr {
                                (
                                    Some(SelectedDocument::ProjectAdr(path.clone())),
                                    Some(DocumentLocation::ProjectFolder(
                                        document_parent(&path).to_string(),
                                    )),
                                )
                            } else {
                                (None, None)
                            }
                        }
                    }
                } else {
                    (None, None)
                };
                self.selected_document = selected_document;
                self.document_location = document_location;
                self.reset_doc_scroll(cx);
                self.index_loaded_workspace(&path, &workspace, cx);
                self.workspace = Some(workspace);
                self.sync_closable_tabs();
                self.prune_recent_documents();
                self.page = page;
                if page == AppPage::Documentation {
                    self.reconcile_documentation_state(cx);
                }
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
        self.sync_menus(cx);
        cx.notify();
    }

    fn initialize_project_index(&mut self, project: &Path, cx: &mut Context<Self>) {
        self.project_generation = self.project_generation.wrapping_add(1);
        self.project_index_tasks = 0;
        self.project_snapshot = ProjectSnapshot::default();
        self.session_workspaces.clear();
        self.project_index = match ProjectIndex::for_project(project) {
            Ok(index) => {
                match index.load_snapshot() {
                    Ok(snapshot) => self.apply_snapshot(snapshot, cx),
                    Err(error) => self.warn_index_failure(&format!("{error:#}"), cx),
                }
                Some(index)
            }
            Err(error) => {
                self.warn_index_failure(&format!("{error:#}"), cx);
                None
            }
        };
    }

    fn apply_snapshot(&mut self, mut snapshot: ProjectSnapshot, cx: &mut Context<Self>) {
        if let Some(project) = self.project_dir.clone() {
            project_index::merge_session_objects(&mut snapshot, &project, &self.session_workspaces);
        }
        self.project_snapshot = snapshot;
        self.sync_closable_tabs();
        self.prune_recent_documents();
        if self.page == AppPage::Documentation {
            self.reconcile_documentation_state(cx);
        }
        self.sync_menus(cx);
    }

    fn start_project_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let generation = self.project_generation;
        self.project_index_tasks += 1;
        let index = self.project_index.clone();
        let task = cx.background_spawn(async move {
            match index {
                Some(index) => match index.refresh() {
                    Ok(snapshot) => (snapshot, None),
                    Err(error) => (
                        project_index::scan_project_snapshot(&project),
                        Some(format!("{error:#}")),
                    ),
                },
                None => (
                    project_index::scan_project_snapshot(&project),
                    Some("Project index is unavailable".to_string()),
                ),
            }
        });
        cx.spawn(async move |this, cx| {
            let (snapshot, error) = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.project_generation != generation {
                    return;
                }
                this.project_index_tasks = this.project_index_tasks.saturating_sub(1);
                this.apply_snapshot(snapshot, cx);
                if let Some(error) = error {
                    this.warn_index_failure(&error, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn index_loaded_workspace(
        &mut self,
        path: &Path,
        workspace: &LoadedWorkspace,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let Some(fingerprint) = project_index::file_fingerprint(path) else {
            return;
        };
        let objects = project_index::workspace_objects_for(&project, path, workspace);
        self.session_workspaces
            .retain(|entry| entry.workspace != path);
        self.session_workspaces.push(SessionWorkspace {
            workspace: path.to_path_buf(),
            fingerprint,
            objects: objects.clone(),
        });
        project_index::merge_session_objects(
            &mut self.project_snapshot,
            &project,
            &self.session_workspaces,
        );
        self.start_workspace_index(path.to_path_buf(), objects, fingerprint, cx);
    }

    fn start_workspace_index(
        &mut self,
        workspace_path: PathBuf,
        objects: Vec<WorkspaceObject>,
        fingerprint: Fingerprint,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.project_index.clone() else {
            return;
        };
        let generation = self.project_generation;
        self.project_index_tasks += 1;
        let task = cx.background_spawn(async move {
            index.index_workspace_and_refresh(&workspace_path, &objects, fingerprint)
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.project_generation != generation {
                    return;
                }
                this.project_index_tasks = this.project_index_tasks.saturating_sub(1);
                match outcome {
                    Ok(snapshot) => this.apply_snapshot(snapshot, cx),
                    Err(error) => this.warn_index_failure(&format!("{error:#}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn warn_index_failure(&mut self, message: &str, cx: &mut Context<Self>) {
        log::warn!("Project index unavailable: {message}");
        eprintln!("repotics: project index unavailable: {message}");
        if !self.index_warning_shown {
            self.index_warning_shown = true;
            self.notify(
                "Project index unavailable; using an in-memory project search.",
                Severity::Warning,
                cx,
            );
        }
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

    fn close_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open {
            self.close_command_palette(window, cx);
        }
        if self.quick_open_open {
            self.close_quick_open(window, cx);
        }
    }

    fn new_window_action(&mut self, _: &NewWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.invoke_menu_command(ApplicationCommand::NewWindow, window, cx);
    }

    fn open_new_window(&self, cx: &mut Context<Self>) {
        use std::process::{Command, Stdio};
        let spawned = std::env::current_exe().and_then(|executable| {
            Command::new(executable)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        });
        match spawned {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(error) => self.notify(
                format!("Could not open a new window: {error}"),
                Severity::Danger,
                cx,
            ),
        }
    }

    fn open_directory_action(
        &mut self,
        _: &OpenDirectory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_overlays(window, cx);
        self.run_application_command(ApplicationCommand::OpenDirectory, window, cx);
    }

    fn open_with_editor_action(
        &mut self,
        _: &OpenWithEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find_query_focused(window, cx) {
            return;
        }
        self.invoke_menu_command(ApplicationCommand::OpenWithEditor, window, cx);
    }

    fn open_recent_project_action(
        &mut self,
        action: &OpenRecentProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_recent_project_from_menu(action.path.clone(), window, cx);
    }

    fn open_recent_workspace_action(
        &mut self,
        action: &OpenRecentWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_recent_workspace_from_menu(
            action.project.clone(),
            action.workspace.clone(),
            window,
            cx,
        );
    }

    fn open_recent_project_from_menu(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal_dialog_open() {
            return;
        }
        self.close_overlays(window, cx);
        self.open_recent_project(path, window, cx);
    }

    fn open_recent_workspace_from_menu(
        &mut self,
        project: PathBuf,
        workspace: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal_dialog_open() {
            return;
        }
        self.close_overlays(window, cx);
        self.open_recent_workspace(project, workspace, window, cx);
    }

    fn document_file_for_selected(&self, selected: &SelectedDocument) -> Option<PathBuf> {
        selected_document_file(
            self.project_dir.as_deref(),
            self.workspace.as_ref(),
            selected,
        )
    }

    fn current_document_file(&self) -> Option<PathBuf> {
        match self.page {
            AppPage::Documentation => {
                let selected = self.selected_document.as_ref()?;
                self.document_file_for_selected(selected)
            }
            AppPage::ClosableTab => {
                let active = self.active_closable_tab.as_ref()?;
                let selected = self.selected_document_for_tab(active)?;
                self.document_file_for_selected(&selected)
            }
            _ => None,
        }
    }

    fn open_current_document_with_editor(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.current_document_file() else {
            return;
        };
        self.open_file_with_editor(path, cx);
    }

    fn open_workspace_file_with_editor(&mut self, cx: &mut Context<Self>) {
        if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
            self.notify(
                "Save or discard layout changes before opening the workspace file with an editor.",
                Severity::Warning,
                cx,
            );
            cx.notify();
            return;
        }
        let Some(path) = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.path.clone())
        else {
            return;
        };
        self.open_file_with_editor(path, cx);
    }

    fn open_file_with_editor(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            self.notify(
                "No editor configured. Set `editor` in config.toml or the EDITOR environment variable.",
                Severity::Danger,
                cx,
            );
            cx.notify();
            return;
        };
        let display_path = path.display().to_string();
        let mut child = match project::spawn_editor(&editor, &path) {
            Ok(child) => child,
            Err(error) => {
                self.notify(
                    format!("Could not open {display_path} with editor `{editor}`: {error:#}"),
                    Severity::Danger,
                    cx,
                );
                cx.notify();
                return;
            }
        };
        let task = cx.background_spawn(async move { child.wait() });
        cx.spawn(async move |this, cx| {
            let failed = match task.await {
                Ok(status) => !status.success(),
                Err(_) => true,
            };
            if failed {
                let _ = this.update(cx, |this, cx| {
                    this.notify(
                        format!(
                            "Could not open {display_path} with editor `{editor}`. Check the editor setting or EDITOR."
                        ),
                        Severity::Danger,
                        cx,
                    );
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn is_application_command_available(&self, command: ApplicationCommand) -> bool {
        match command {
            ApplicationCommand::NewWindow
            | ApplicationCommand::OpenDirectory
            | ApplicationCommand::ToggleTheme => true,
            ApplicationCommand::OpenWithEditor => self.current_document_file().is_some(),
            ApplicationCommand::OpenWorkspaceFileWithEditor => self.workspace.is_some(),
            ApplicationCommand::FindInDocument => self.has_displayed_document(),
            ApplicationCommand::Dashboard => {
                self.project_dir.is_some() && self.page != AppPage::Dashboard
            }
            ApplicationCommand::Diagrams => {
                self.workspace.is_some() && self.page != AppPage::Diagrams
            }
            ApplicationCommand::Documentation => {
                self.page != AppPage::Documentation && self.has_reader_documents()
            }
            ApplicationCommand::Linear => self.has_linear_tab() && self.page != AppPage::Linear,
            ApplicationCommand::NewIssue => self.has_linear_tab(),
            ApplicationCommand::WorkspaceAdrs => {
                self.workspace
                    .as_ref()
                    .is_some_and(|workspace| !workspace.decisions.is_empty())
                    && !self.workspace_adrs_active()
            }
            ApplicationCommand::QuickOpen => self.project_dir.is_some(),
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
        if self.modal_dialog_open() {
            return;
        }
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
            ApplicationCommand::FindInDocument => self.open_find_bar(window, cx),
            ApplicationCommand::Linear => self.select_page(AppPage::Linear, window, cx),
            ApplicationCommand::NewIssue => self.open_linear_create_dialog(window, cx),
            ApplicationCommand::NewWindow => self.open_new_window(cx),
            ApplicationCommand::OpenDirectory => self.choose_project_directory(window, cx),
            ApplicationCommand::OpenWithEditor => self.open_current_document_with_editor(cx),
            ApplicationCommand::OpenWorkspaceFileWithEditor => {
                self.open_workspace_file_with_editor(cx)
            }
            ApplicationCommand::QuickOpen => self.open_quick_open(window, cx),
            ApplicationCommand::Redo => self.redo(cx),
            ApplicationCommand::SaveLayout => self.save_layout(cx),
            ApplicationCommand::ToggleTheme => self.toggle_theme(window, cx),
            ApplicationCommand::Undo => self.undo(cx),
            ApplicationCommand::WorkspaceAdrs => self.open_workspace_adrs(window, cx),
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

    fn recent_empty(&self) -> bool {
        self.recent_projects.entries().is_empty() && self.recent_workspaces.entries().is_empty()
    }

    fn entry_available(&self, entry: &MenuEntry) -> bool {
        match entry {
            MenuEntry::Command(command) => self.is_application_command_available(*command),
            MenuEntry::CommandPalette
            | MenuEntry::Quit
            | MenuEntry::About
            | MenuEntry::Services => true,
            MenuEntry::Recent => !self.recent_empty(),
            MenuEntry::Separator => false,
            MenuEntry::Submenu { items, .. } => {
                items.iter().any(|entry| self.entry_available(entry))
            }
        }
    }

    fn gpui_recent_menu(&self) -> Menu {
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
        Menu::new("Recent")
            .items(recent_items)
            .disabled(recent_empty)
    }

    fn gpui_menus(&self) -> Vec<Menu> {
        let platform = MenuPlatform::current();
        menu::menus(platform)
            .into_iter()
            .map(|app_menu| {
                Menu::new(app_menu.title).items(
                    app_menu
                        .items
                        .iter()
                        .map(|entry| self.gpui_menu_item(entry, platform)),
                )
            })
            .collect()
    }

    fn gpui_menu_item(&self, entry: &MenuEntry, platform: MenuPlatform) -> MenuItem {
        match entry {
            MenuEntry::Command(command) => {
                let label = command.title();
                let disabled = !self.is_application_command_available(*command);
                let item = match command {
                    ApplicationCommand::OpenDirectory => MenuItem::action(label, OpenDirectory),
                    ApplicationCommand::QuickOpen => MenuItem::action(label, ToggleQuickOpen),
                    _ => MenuItem::action(label, RunApplicationCommand { command: *command }),
                };
                item.disabled(disabled)
            }
            MenuEntry::CommandPalette => MenuItem::action("Command palette", ToggleCommandPalette),
            MenuEntry::Quit => MenuItem::action(menu::quit_title(platform), Quit),
            MenuEntry::About => MenuItem::action(menu::about_title(platform), ShowAbout),
            MenuEntry::Recent => {
                MenuItem::submenu(self.gpui_recent_menu()).disabled(self.recent_empty())
            }
            MenuEntry::Services => MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuEntry::Separator => MenuItem::separator(),
            MenuEntry::Submenu { title, items } => {
                let disabled = !items.iter().any(|entry| self.entry_available(entry));
                MenuItem::submenu(
                    Menu::new(*title).items(
                        items
                            .iter()
                            .map(|entry| self.gpui_menu_item(entry, platform)),
                    ),
                )
                .disabled(disabled)
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn ely_recent_menu(&self, view: WeakEntity<Self>) -> ely_gpui_component::menus::Menu {
        use ely_gpui_component::menus::{Menu as ElyMenu, MenuItem as ElyMenuItem};

        let projects = self.recent_projects.entries();
        let workspaces = self.recent_workspaces.entries();
        let mut menu = ElyMenu::new();
        for path in projects {
            let path_for_open = path.clone();
            let label = path.to_string_lossy().into_owned();
            let view = view.clone();
            menu = menu.item(ElyMenuItem::new(label).on_click(move |window, cx| {
                view.update(cx, |this, cx| {
                    this.open_recent_project_from_menu(path_for_open.clone(), window, cx)
                })
                .ok();
            }));
        }
        if !projects.is_empty() && !workspaces.is_empty() {
            menu = menu.separator();
        }
        for entry in workspaces {
            let project = entry.project().to_path_buf();
            let workspace = entry.workspace().to_path_buf();
            let label = entry.workspace().to_string_lossy().into_owned();
            let view = view.clone();
            menu = menu.item(ElyMenuItem::new(label).on_click(move |window, cx| {
                let project = project.clone();
                let workspace = workspace.clone();
                view.update(cx, |this, cx| {
                    this.open_recent_workspace_from_menu(project, workspace, window, cx)
                })
                .ok();
            }));
        }
        menu
    }

    #[cfg(not(target_os = "macos"))]
    fn ely_menu(
        &self,
        entries: &[MenuEntry],
        platform: MenuPlatform,
        view: &WeakEntity<Self>,
    ) -> ely_gpui_component::menus::Menu {
        use ely_gpui_component::menus::Menu as ElyMenu;

        let mut menu = ElyMenu::new();
        for entry in entries {
            if matches!(entry, MenuEntry::Separator) {
                menu = menu.separator();
            } else {
                menu = menu.item(self.ely_menu_item(entry, platform, view));
            }
        }
        menu
    }

    #[cfg(not(target_os = "macos"))]
    fn ely_menu_item(
        &self,
        entry: &MenuEntry,
        platform: MenuPlatform,
        view: &WeakEntity<Self>,
    ) -> ely_gpui_component::menus::MenuItem {
        use ely_gpui_component::menus::MenuItem as ElyMenuItem;

        match entry {
            MenuEntry::Command(command) => {
                let available = self.is_application_command_available(*command);
                let mut item = ElyMenuItem::new(command.title()).disabled(!available);
                if let Some(shortcut) = command.shortcut() {
                    item = item.keys(shortcut);
                }
                let command = *command;
                let view = view.clone();
                item.on_click(move |window, cx| {
                    view.update(cx, |this, cx| this.invoke_menu_command(command, window, cx))
                        .ok();
                })
            }
            MenuEntry::CommandPalette => {
                let view = view.clone();
                ElyMenuItem::new("Command palette")
                    .keys(COMMAND_PALETTE_SHORTCUT)
                    .on_click(move |window, cx| {
                        view.update(cx, |this, cx| this.toggle_command_palette(window, cx))
                            .ok();
                    })
            }
            MenuEntry::Quit => {
                let view = view.clone();
                ElyMenuItem::new(menu::quit_title(platform))
                    .keys(QUIT_SHORTCUT)
                    .on_click(move |_window, cx| {
                        view.update(cx, |this, cx| this.quit_application(cx)).ok();
                    })
            }
            MenuEntry::About => {
                let view = view.clone();
                ElyMenuItem::new(menu::about_title(platform)).on_click(move |window, cx| {
                    view.update(cx, |this, cx| this.open_about_dialog(window, cx))
                        .ok();
                })
            }
            MenuEntry::Recent => {
                let submenu = self.ely_recent_menu(view.clone());
                ElyMenuItem::submenu("Recent", submenu).disabled(self.recent_empty())
            }
            MenuEntry::Services => ElyMenuItem::new("Services").disabled(true),
            MenuEntry::Separator => ElyMenuItem::new("").disabled(true),
            MenuEntry::Submenu { title, items } => {
                let disabled = !items.iter().any(|entry| self.entry_available(entry));
                let submenu = self.ely_menu(items, platform, view);
                ElyMenuItem::submenu(*title, submenu).disabled(disabled)
            }
        }
    }

    fn sync_menus(&mut self, cx: &mut Context<Self>) {
        cx.set_menus(self.gpui_menus());
        self.menus_dirty = self.dirty.load(Ordering::Relaxed);
    }

    fn sync_menus_on_dirty_change(&mut self, cx: &mut Context<Self>) {
        if self.menus_dirty != self.dirty.load(Ordering::Relaxed) {
            self.sync_menus(cx);
        }
    }

    fn invoke_menu_command(
        &mut self,
        command: ApplicationCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal_dialog_open() || !self.is_application_command_available(command) {
            return;
        }
        self.close_overlays(window, cx);
        self.run_application_command(command, window, cx);
        self.sync_menus(cx);
        cx.notify();
    }

    fn run_application_command_action(
        &mut self,
        action: &RunApplicationCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.invoke_menu_command(action.command, window, cx);
    }

    fn close_tab_action(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_command_shortcut_action(PaletteCommand::CloseTab, window, cx);
    }

    fn next_tab_action(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_command_shortcut_action(PaletteCommand::NextTab, window, cx);
    }

    fn previous_tab_action(
        &mut self,
        _: &PreviousTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_command_shortcut_action(PaletteCommand::PreviousTab, window, cx);
    }

    fn palette_command_shortcut_action(
        &mut self,
        command: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette_open
            || self.quick_open_open
            || self.modal_dialog_open()
            || self.find_query_focused(window, cx)
        {
            return;
        }
        if !self.is_palette_command_available(command) {
            return;
        }
        self.run_palette_command(command, window, cx);
    }

    fn quit_action(&mut self, _: &Quit, _window: &mut Window, cx: &mut Context<Self>) {
        self.quit_application(cx);
    }

    fn show_about_action(&mut self, _: &ShowAbout, window: &mut Window, cx: &mut Context<Self>) {
        self.open_about_dialog(window, cx);
    }

    fn can_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
            self.notify(
                "Save or discard layout changes before quitting.",
                Severity::Warning,
                cx,
            );
            cx.notify();
            false
        } else {
            true
        }
    }

    fn quit_application(&mut self, cx: &mut Context<Self>) {
        if self.can_quit(cx) {
            cx.quit();
        }
    }

    fn open_about_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        self.close_overlays(window, cx);
        self.about_generation = self.about_generation.wrapping_add(1);
        self.about_open = true;
        cx.notify();
    }

    fn open_overview_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        self.close_overlays(window, cx);
        self.overview_generation = self.overview_generation.wrapping_add(1);
        self.overview_open = true;
        cx.notify();
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        if self.quick_open_open {
            self.close_quick_open(window, cx);
        }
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
        if self.find_query_focused(window, cx) {
            return;
        }
        self.toggle_command_palette(window, cx);
    }

    fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_dialog_open() {
            return;
        }
        if self.palette_open {
            self.close_command_palette(window, cx);
        } else {
            self.open_command_palette(window, cx);
        }
    }

    fn palette_commands(&self, query: &str) -> Vec<PaletteEntry> {
        filter_commands(
            ApplicationCommand::ALL
                .into_iter()
                .filter(|command| self.is_application_command_available(*command))
                .map(PaletteEntry::Application)
                .chain(
                    PaletteCommand::ALL
                        .into_iter()
                        .filter(|command| self.is_palette_command_available(*command))
                        .map(PaletteEntry::Palette),
                ),
            query,
        )
    }

    fn is_palette_command_available(&self, command: PaletteCommand) -> bool {
        match command {
            PaletteCommand::CloseTab => self.is_visiting_closable_tab(),
            PaletteCommand::NextTab | PaletteCommand::PreviousTab => self.header_tabs().len() >= 2,
        }
    }

    fn run_palette_command(
        &mut self,
        command: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            PaletteCommand::CloseTab => self.close_active_closable_tab(window, cx),
            PaletteCommand::NextTab => self.cycle_header_tab(true, window, cx),
            PaletteCommand::PreviousTab => self.cycle_header_tab(false, window, cx),
        }
        self.sync_menus(cx);
        cx.notify();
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
            self.invoke_palette_entry_from_palette(command, window, cx);
        }
    }

    fn invoke_palette_entry_from_palette(
        &mut self,
        entry: PaletteEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.palette_open {
            return;
        }
        self.close_command_palette(window, cx);
        match entry {
            PaletteEntry::Application(command) => {
                if self.is_application_command_available(command) {
                    self.run_application_command(command, window, cx);
                }
            }
            PaletteEntry::Palette(command) => {
                if self.is_palette_command_available(command) {
                    self.run_palette_command(command, window, cx);
                }
            }
        }
        self.sync_menus(cx);
        cx.notify();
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
                                this.invoke_palette_entry_from_palette(command, window, cx);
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

    fn toggle_quick_open_action(
        &mut self,
        _: &ToggleQuickOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find_query_focused(window, cx) {
            return;
        }
        if self.quick_open_open {
            self.close_quick_open(window, cx);
        } else {
            self.open_quick_open(window, cx);
        }
    }

    fn open_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal_dialog_open() || self.project_dir.is_none() {
            return;
        }
        if self.palette_open {
            self.close_command_palette(window, cx);
        }
        if self.quick_open_open {
            return;
        }
        self.quick_open_previous_focus = window.focused(cx);
        self.quick_open_selected = 0;
        self.quick_open_scroll.set_offset(point(px(0.0), px(0.0)));
        self.quick_open_input
            .update(cx, |input, cx| input.set_text("", cx));
        self.quick_open_open = true;
        self.start_project_refresh(cx);
        cx.notify();
        let focus = self.quick_open_input.read(cx).focus().clone();
        window.focus(&focus, cx);
    }

    fn close_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.quick_open_open {
            return;
        }
        self.quick_open_open = false;
        self.quick_open_selected = 0;
        match self.quick_open_previous_focus.take() {
            Some(previous) => window.focus(&previous, cx),
            None => window.focus(&self.root_focus, cx),
        }
        cx.notify();
    }

    fn quick_open_results(&self, query: &str) -> Vec<QuickOpenItem> {
        project_index::quick_open_items(&self.project_snapshot, query)
    }

    fn move_quick_open_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let query = self.quick_open_input.read(cx).text().trim().to_owned();
        let count = self.quick_open_results(&query).len();
        if count == 0 {
            return;
        }
        let current = self.quick_open_selected.min(count - 1) as isize;
        let next = (current + delta).rem_euclid(count as isize) as usize;
        if next != self.quick_open_selected {
            self.quick_open_selected = next;
            self.quick_open_scroll.scroll_to_item(next);
            cx.notify();
        }
    }

    fn quick_open_up_action(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.move_quick_open_selection(-1, cx);
    }

    fn quick_open_down_action(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.move_quick_open_selection(1, cx);
    }

    fn quick_open_enter_action(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.invoke_selected_quick_open_item(window, cx);
    }

    fn quick_open_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.stop_propagation();
            self.close_quick_open(window, cx);
        }
    }

    fn invoke_selected_quick_open_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.quick_open_input.read(cx).text().trim().to_owned();
        let item = self
            .quick_open_results(&query)
            .get(self.quick_open_selected)
            .cloned();
        if let Some(item) = item {
            self.invoke_quick_open_item(item, window, cx);
        }
    }

    fn invoke_quick_open_item(
        &mut self,
        item: QuickOpenItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.quick_open_open {
            return;
        }
        self.close_quick_open(window, cx);
        self.activate_quick_open_item(item, window, cx);
    }

    fn activate_quick_open_item(
        &mut self,
        item: QuickOpenItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        match item {
            QuickOpenItem::File(file) => match file.kind {
                ProjectFileKind::Workspace => {
                    let path = project_index::key_path(&project, &file.path);
                    self.activate_workspace_file(path, window, cx);
                }
                ProjectFileKind::Document => self.show_project_document(file.path, cx),
                ProjectFileKind::Adr => self.show_project_adr(file.path, cx),
                ProjectFileKind::File => {
                    let path = project_index::key_path(&project, &file.path);
                    if path.is_file() {
                        open_file_externally(&path, cx);
                    }
                }
            },
            QuickOpenItem::WorkspaceObject(object) => {
                self.activate_workspace_object(object, window, cx)
            }
        }
    }

    fn activate_workspace_file(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !path.is_file() {
            self.notify(
                format!("Workspace file no longer exists: {}", path.display()),
                Severity::Warning,
                cx,
            );
            return;
        }
        if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
            self.notify(
                "Save or discard layout changes before opening another workspace file.",
                Severity::Warning,
                cx,
            );
            return;
        }
        if self.selected_workspace.as_deref() == Some(path.as_path()) && self.workspace.is_some() {
            return;
        }
        let requested_page = match self.page {
            AppPage::Documentation | AppPage::ClosableTab => Some(StartupPage::Documentation),
            AppPage::Diagrams => Some(StartupPage::Diagrams),
            AppPage::Linear => Some(StartupPage::Linear),
            AppPage::Dashboard => None,
        };
        self.load_selected_workspace(path, requested_page, None, false, window, cx);
    }

    fn activate_workspace_object(
        &mut self,
        object: WorkspaceObject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let path = project_index::key_path(&project, &object.workspace_path);
        if !path.is_file() {
            self.notify(
                format!("Workspace file no longer exists: {}", path.display()),
                Severity::Warning,
                cx,
            );
            return;
        }
        let is_current =
            self.selected_workspace.as_deref() == Some(path.as_path()) && self.workspace.is_some();
        if !is_current {
            if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
                self.notify(
                    "Save or discard layout changes before opening another workspace file.",
                    Severity::Warning,
                    cx,
                );
                return;
            }
            let (page, view, target) = match object.kind {
                WorkspaceObjectKind::View => (
                    Some(StartupPage::Diagrams),
                    Some(object.object_key.clone()),
                    WorkspaceLoadTarget::Default,
                ),
                WorkspaceObjectKind::Documentation => (
                    Some(StartupPage::Documentation),
                    None,
                    WorkspaceLoadTarget::Documentation(Some(object.object_key.clone())),
                ),
                WorkspaceObjectKind::Decision => (
                    Some(StartupPage::Documentation),
                    None,
                    WorkspaceLoadTarget::Adrs(Some(object.object_key.clone())),
                ),
            };
            self.load_selected_workspace_to(path, page, view, false, target, window, cx);
            if self.load_error.is_some() {
                return;
            }
        }
        match object.kind {
            WorkspaceObjectKind::View => {
                self.select_page(AppPage::Diagrams, window, cx);
                if self.page == AppPage::Diagrams {
                    self.select_view(object.object_key, window, cx);
                }
            }
            WorkspaceObjectKind::Documentation => {
                self.show_workspace_document(object.object_key, cx);
            }
            WorkspaceObjectKind::Decision => {
                self.decision_filter = None;
                self.show_workspace_adr(object.object_key, cx);
            }
        }
    }

    fn quick_open_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let query = self.quick_open_input.read(cx).text().trim().to_owned();
        let items = self.quick_open_results(&query);
        let selected = self.quick_open_selected.min(items.len().saturating_sub(1));
        let view = cx.entity().downgrade();
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let (label, description, badge, tone) = quick_open_item_parts(item);
                let item = item.clone();
                div()
                    .px_1()
                    .child(
                        ListItem::new(("quick-open-row", index), label)
                            .description(description)
                            .selected(index == selected)
                            .trailing(Badge::new(badge).tone(tone))
                            .on_click({
                                let view = view.clone();
                                move |_, window, cx| {
                                    view.update(cx, |this, cx| {
                                        this.invoke_quick_open_item(item.clone(), window, cx);
                                    })
                                    .ok();
                                }
                            }),
                    )
                    .into_any_element()
            })
            .collect();

        let empty = self.project_snapshot.files.is_empty()
            && self.project_snapshot.workspace_objects.is_empty();
        let list = if items.is_empty() {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(colors.fg_subtle)
                .child(if empty && self.project_index_tasks > 0 {
                    "Indexing project…"
                } else {
                    "No matching files or objects"
                })
                .into_any_element()
        } else {
            ScrollArea::new("quick-open-list")
                .vertical()
                .track_scroll(&self.quick_open_scroll)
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
                Input::new(&self.quick_open_input)
                    .size(ControlSize::Md)
                    .clearable()
                    .prefix(
                        Icon::new(IconName::Search)
                            .size(IconSize::Sm)
                            .color(colors.fg_subtle),
                    ),
            );

        let card = div()
            .id("quick-open")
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
            .capture_action(cx.listener(Self::quick_open_up_action))
            .capture_action(cx.listener(Self::quick_open_down_action))
            .capture_action(cx.listener(Self::quick_open_enter_action))
            .capture_key_down(cx.listener(Self::quick_open_key_down))
            .child(search)
            .child(list);

        let dismiss = view;
        Backdrop::new("quick-open-scrim")
            .on_dismiss(move |window, cx| {
                let _ = dismiss.update(cx, |this, cx| this.close_quick_open(window, cx));
            })
            .child(FocusScope::new(&self.quick_open_focus).trap().child(card))
            .into_any_element()
    }

    fn about_dialog_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        Dialog::new(
            ("about-dialog", self.about_generation),
            "About Repotics",
            move |_window, cx| {
                view.update(cx, |this, cx| {
                    this.about_open = false;
                    cx.notify();
                })
                .ok();
            },
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Repotics"))
                .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
        )
        .child(env!("CARGO_PKG_DESCRIPTION"))
        .child(format!("License: {}", env!("CARGO_PKG_LICENSE")))
        .child("© 2024–2026 Monks Tech Services; © 2026 Akira Komamura")
        .action(|close| {
            Button::new("about-close", "Close")
                .variant(ButtonVariant::Primary)
                .on_click(move |_, window, cx| close(window, cx))
        })
        .into_any_element()
    }

    fn overview_dialog_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let project = self
            .project_dir
            .as_deref()
            .unwrap_or_else(|| Path::new("."));
        let (title, content) = match &self.workspace {
            Some(workspace) => {
                let colors = cx.theme().colors.clone();
                let sm = cx.theme().text_size(TextSize::Sm);
                let xs = cx.theme().text_size(TextSize::Xs);
                let name = workspace_display_name(workspace, self.project_dir.as_deref());
                let description = workspace.workspace.description.trim().to_string();
                let meta = self.workspace_meta_line(workspace, project, cx);
                let counts = self.workspace_count_grid(workspace, cx);
                let body = div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.fg)
                                    .child(name),
                            )
                            .when(!description.is_empty(), |column| {
                                column.child(
                                    div()
                                        .text_size(sm)
                                        .text_color(colors.fg_muted)
                                        .child(description),
                                )
                            }),
                    )
                    .child(meta)
                    .child(counts)
                    .child(
                        div()
                            .text_size(xs)
                            .text_color(colors.fg_subtle)
                            .child(format!("Repotics {}", env!("CARGO_PKG_VERSION"))),
                    )
                    .into_any_element();
                ("Workspace overview", body)
            }
            None => {
                let colors = cx.theme().colors.clone();
                let sm = cx.theme().text_size(TextSize::Sm);
                let xs = cx.theme().text_size(TextSize::Xs);
                let path = project.display().to_string();
                let facts = self.count_grid(
                    &[
                        (
                            "Project documents",
                            self.project_snapshot.project_documents().len(),
                        ),
                        ("Project ADRs", self.project_snapshot.project_adrs().len()),
                    ],
                    cx,
                );
                let files: Vec<String> = self
                    .workspace_files
                    .iter()
                    .map(|file| workspace_file_label(project, file))
                    .collect();
                let files_section = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_size(xs)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.fg_subtle)
                            .child("Workspace files"),
                    )
                    .when(files.is_empty(), |section| {
                        section.child(
                            div()
                                .text_size(sm)
                                .text_color(colors.fg_muted)
                                .child("No workspace files."),
                        )
                    })
                    .children(files.into_iter().map(|file| {
                        div()
                            .text_size(sm)
                            .text_color(colors.fg_muted)
                            .child(file)
                            .into_any_element()
                    }));
                let body = div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.fg)
                                    .child(project_directory_name(project)),
                            )
                            .child(div().text_size(sm).text_color(colors.fg_muted).child(path)),
                    )
                    .child(facts)
                    .child(files_section)
                    .child(
                        div()
                            .text_size(xs)
                            .text_color(colors.fg_subtle)
                            .child(format!("Repotics {}", env!("CARGO_PKG_VERSION"))),
                    )
                    .into_any_element();
                ("Project overview", body)
            }
        };
        Dialog::new(
            ("overview-dialog", self.overview_generation),
            title,
            move |_window, cx| {
                view.update(cx, |this, cx| {
                    this.overview_open = false;
                    cx.notify();
                })
                .ok();
            },
        )
        .child(content)
        .action(|close| {
            Button::new("overview-close", "Close")
                .variant(ButtonVariant::Primary)
                .on_click(move |_, window, cx| close(window, cx))
        })
        .into_any_element()
    }

    fn external_link_confirmation_overlay(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(pending) = self.external_link_confirmation.as_ref() else {
            return div().into_any_element();
        };
        let viewport = window.viewport_size();
        let margin = px(8.0);
        let gap = px(8.0);
        let theme = cx.theme();
        let popup_width = external_link_popup_width(
            viewport.width,
            theme.dialog_width().to_pixels(window.rem_size()),
            margin,
        );
        let popup_x = external_link_popup_x(pending.anchor.x, viewport.width, popup_width, margin);
        let anchor = pending.anchor;
        let url = pending.url.clone();
        let view = cx.weak_entity();

        let cancel_view = view.clone();
        let confirm_view = view;
        let card = ConfirmationCard::new("external-link-confirmation-card", "Open external link?")
            .body(url)
            .confirm("Open link")
            .on_cancel(move |window, cx| {
                let _ = cancel_view.update(cx, |this, cx| {
                    this.close_external_link_confirmation(window, cx);
                    cx.notify();
                });
            })
            .on_confirm(move |window, cx| {
                let _ = confirm_view.update(cx, |this, cx| {
                    if let Some(pending) = this.close_external_link_confirmation(window, cx) {
                        cx.open_url(&pending.url);
                    }
                    cx.notify();
                });
            });

        let max_height = (viewport.height - margin * 2.0).max(px(0.0));
        let scrolling_card = div()
            .id("external-link-confirmation-card-scroll")
            .flex()
            .flex_col()
            .w(popup_width)
            .min_w_0()
            .max_h(max_height)
            .overflow_y_scroll()
            .child(card);
        let card_frame = div()
            .w(popup_width)
            .rounded(theme.radius(Radius::Lg))
            .shadow(theme.elevation(Elevation::Floating))
            .child(scrolling_card);
        let popup = div()
            .id("external-link-confirmation-popup")
            .role(Role::Dialog)
            .aria_label("Open external link?")
            .occlude()
            .w(popup_width)
            .py(gap)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.close_external_link_confirmation(window, cx);
                    cx.notify();
                }
            }))
            .child(
                FocusScope::new(&self.external_link_focus)
                    .trap()
                    .child(card_frame),
            );
        let positioned = anchored()
            .position(point(popup_x, anchor.y))
            .anchor(Anchor::TopLeft)
            .child(popup);
        let scrim = div()
            .id("external-link-confirmation-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .block_mouse_except_scroll()
            .on_any_mouse_down(|_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_external_link_confirmation(window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_external_link_confirmation(window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_external_link_confirmation(window, cx);
                    cx.notify();
                }),
            );
        let layer = div()
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .child(scrim)
            .child(positioned);
        raise(
            "external-link-confirmation-layer",
            anchored().position(Point::default()).child(layer),
        )
        .with_priority(1)
        .into_any_element()
    }

    #[cfg(target_os = "macos")]
    fn menu_bar(&self, _window: &mut Window, _cx: &mut Context<Self>) -> AnyElement {
        div().into_any_element()
    }

    // ely's MenuBar drops the disabled flag from GPUI menu items, so the in-window bar
    // builds its rows from ely's Menu model to keep unavailable commands disabled.
    #[cfg(not(target_os = "macos"))]
    fn menu_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let border = theme.colors.border;
        let bg = theme.colors.bg;
        let hover = theme.colors.hover;
        let height = theme.control_height(ControlSize::Sm);
        let text_size = theme.text_size(TextSize::Sm);
        let radius = theme.radius(Radius::Md);
        let view = cx.weak_entity();
        let platform = MenuPlatform::Linux;
        let mut bar = div()
            .flex_none()
            .flex()
            .items_center()
            .px(px(6.0))
            .py(px(2.0))
            .border_b_1()
            .border_color(border)
            .bg(bg);
        for (ix, menu) in menu::menus(platform).into_iter().enumerate() {
            let ely_menu = self.ely_menu(&menu.items, platform, &view);
            let title = menu.title;
            let menu_under = ely_gpui_component::menus::menu_under(
                ("menu-title", ix).into(),
                &ely_menu,
                |click| {
                    div()
                        .id(("menu-head", ix))
                        .role(Role::MenuItem)
                        .aria_label(title)
                        .flex()
                        .items_center()
                        .h(height)
                        .px_2()
                        .rounded(radius)
                        .text_size(text_size)
                        .hover(|style| style.bg(hover))
                        .on_click(move |event, window, cx| click(event, window, cx))
                        .child(title)
                        .into_any_element()
                },
                window,
                cx,
            );
            bar = bar.child(menu_under);
        }
        bar.into_any_element()
    }

    fn choose_project_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                        log::error!("repotics: directory picker failed: {error:#}");
                        None
                    }
                    Err(_) => {
                        log::error!("repotics: directory picker closed without an answer");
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
                        log::error!("repotics: opening project failed: {error:#}");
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
        self.space_pan = Arc::new(SpacePanState::new());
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
            self.sync_menus(cx);
            return;
        };
        let Some(mut resolved) = workspace.resolve_view(&key, self.dark) else {
            self.current_view = Some(key);
            self.resolved_view = None;
            self.canvas = None;
            self.canvas_subscription = None;
            self.sync_menus(cx);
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
            self.sync_menus(cx);
            return;
        }

        let resolved_for_canvas = resolved.clone();
        let dirty = self.dirty.clone();
        let space_pan = self.space_pan.clone();
        let dark = self.dark;
        let canvas = cx.new(|ctx| {
            diagram::create_canvas(
                &resolved_for_canvas,
                edit,
                dark,
                dirty,
                space_pan,
                window,
                ctx,
            )
        });
        let subscription = cx.observe(&canvas, |this, _, cx| {
            this.sync_menus_on_dirty_change(cx);
            cx.notify();
        });
        self.canvas = Some(canvas);
        self.canvas_subscription = Some(subscription);
        self.resolved_view = Some(resolved);
        self.sync_menus(cx);
    }

    fn has_documentation(&self) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(|workspace| !workspace.sections.is_empty())
            || self
                .project_snapshot
                .files
                .iter()
                .any(|file| file.kind == ProjectFileKind::Document)
    }

    fn has_adrs(&self) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(|workspace| !workspace.decisions.is_empty())
            || self
                .project_snapshot
                .files
                .iter()
                .any(|file| file.kind == ProjectFileKind::Adr)
    }

    fn has_reader_documents(&self) -> bool {
        self.has_documentation() || self.has_adrs()
    }

    fn workspace_adrs_active(&self) -> bool {
        let Some(workspace) = self.workspace.as_ref() else {
            return false;
        };
        let Some(project) = self.project_dir.as_deref() else {
            return false;
        };
        let label = workspace_file_label(project, &workspace.path);
        self.page == AppPage::Documentation
            && matches!(
                &self.document_location,
                Some(DocumentLocation::WorkspaceAdrs(current)) if current == &label
            )
    }

    fn select_page(&mut self, page: AppPage, window: &mut Window, cx: &mut Context<Self>) {
        if page == self.page {
            return;
        }
        let available = match page {
            AppPage::Dashboard => true,
            AppPage::Diagrams => self.workspace.is_some(),
            AppPage::Documentation => self.has_reader_documents(),
            AppPage::Linear => self.has_linear_tab(),
            AppPage::ClosableTab => false,
        };
        if !available {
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
        if self.doc_toc_open {
            self.close_doc_toc_popup(window, cx);
        }
        self.reset_find_bar(cx);
        self.edit_mode = false;
        self.dirty.store(false, Ordering::Relaxed);
        self.clear_doc_selection(cx);
        self.active_closable_tab = None;
        self.page = page;
        if page == AppPage::Documentation {
            self.reconcile_documentation_state(cx);
        }
        if page == AppPage::Linear {
            self.ensure_linear_board_refreshed(cx);
        }
        if page == AppPage::Dashboard
            && self.linear_connection.is_some()
            && matches!(self.linear_metadata, LinearLoad::Idle)
        {
            self.start_linear_metadata_refresh(cx);
        }
        if page == AppPage::Diagrams && self.canvas.is_none() {
            let key = self.current_view.clone();
            self.load_view(key, false, None, window, cx);
        }
        self.sync_menus(cx);
        cx.notify();
    }

    fn prepare_documentation_page(&mut self, cx: &mut Context<Self>) -> bool {
        if self.page == AppPage::Documentation {
            return true;
        }
        if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
            self.notify(
                "Save or discard layout changes before leaving the diagram.",
                Severity::Warning,
                cx,
            );
            return false;
        }
        self.edit_mode = false;
        self.dirty.store(false, Ordering::Relaxed);
        self.reset_find_bar(cx);
        self.clear_doc_selection(cx);
        self.active_closable_tab = None;
        self.page = AppPage::Documentation;
        true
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
                self.sync_menus(cx);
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
        self.doc_code_highlighter =
            document_view::code_block_highlighter(&cx.theme().colors.syntax);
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
        self.sync_menus(cx);
        cx.notify();
    }

    fn clear_doc_selection(&mut self, cx: &mut Context<Self>) {
        self.doc_text_state
            .update(cx, |state, cx| state.clear_selection(cx));
        TextSelection::clear_for_window(self.window_id, cx);
    }

    fn reset_doc_text_state(&mut self, cx: &mut Context<Self>) {
        self.doc_text_state = cx.new(|cx| TextViewState::markdown("", cx));
        TextSelection::clear_for_window(self.window_id, cx);
    }

    fn reset_doc_scroll(&mut self, cx: &mut Context<Self>) {
        self.reset_find_bar(cx);
        self.doc_scroll.set_offset(point(px(0.0), px(0.0)));
        self.reset_doc_text_state(cx);
        self.doc_toc_open = false;
        self.doc_toc_previous_focus = None;
    }

    fn visible_selected_document(&self) -> Option<SelectedDocument> {
        let project_markdown = self.project_snapshot.project_markdown_files();
        self.selected_document
            .clone()
            .filter(|document| match document {
                SelectedDocument::WorkspaceSection(key) => {
                    self.workspace.as_ref().is_some_and(|workspace| {
                        workspace.sections.iter().any(|section| &section.key == key)
                    })
                }
                SelectedDocument::WorkspaceAdr(key) => {
                    self.workspace.as_ref().is_some_and(|workspace| {
                        workspace
                            .decisions
                            .iter()
                            .any(|decision| &decision.key == key)
                    })
                }
                SelectedDocument::ProjectDocument(path) => project_markdown
                    .iter()
                    .any(|file| file.kind == ProjectFileKind::Document && &file.path == path),
                SelectedDocument::ProjectAdr(path) => project_markdown
                    .iter()
                    .any(|file| file.kind == ProjectFileKind::Adr && &file.path == path),
            })
    }

    fn has_displayed_document(&self) -> bool {
        match self.page {
            AppPage::Documentation => self.visible_selected_document().is_some(),
            AppPage::ClosableTab => self
                .active_closable_tab
                .as_ref()
                .and_then(|tab| self.selected_document_for_tab(tab))
                .is_some(),
            _ => false,
        }
    }

    fn find_query_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.find_input.read(cx).focus().is_focused(window)
    }

    fn open_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette_open
            || self.quick_open_open
            || self.modal_dialog_open()
            || !self.has_displayed_document()
            || self.current_document_body().is_none()
        {
            return;
        }
        if self.doc_toc_open {
            self.close_doc_toc_popup(window, cx);
        }
        if self.find_open {
            self.focus_find_query(window, cx);
            cx.notify();
            return;
        }
        let selection = self.doc_text_state.read(cx).selected_text();
        let query = document_view::find_query_from_selection(&selection);
        self.clear_doc_selection(cx);
        self.find_open = true;
        self.find_previous_focus = window.focused(cx);
        let state_entity = self.doc_text_state.clone();
        self.find_text_subscription = Some(cx.observe(&state_entity, |this, state, cx| {
            if !this.find_open {
                return;
            }
            let rendered = state.read(cx).rendered_text();
            if this.find_searched.as_ref() == Some(&rendered) {
                return;
            }
            this.retarget_find(cx, rendered);
        }));
        self.find_query = query.clone();
        self.find_matches.clear();
        self.find_current = 0;
        self.find_searched = None;
        self.find_input
            .update(cx, |input, cx| input.set_text(query, cx));
        self.refresh_find_query(cx);
        self.focus_find_query(window, cx);
        cx.notify();
    }

    fn close_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        let previous = self.find_previous_focus.take();
        self.reset_find_bar(cx);
        match previous {
            Some(previous) => window.focus(&previous, cx),
            None => window.focus(&self.root_focus, cx),
        }
        cx.notify();
    }

    fn reset_find_bar(&mut self, cx: &mut Context<Self>) {
        if !self.find_open
            && self.find_query.is_empty()
            && self.find_matches.is_empty()
            && self.find_text_subscription.is_none()
        {
            return;
        }
        let clear_input = !self.find_input.read(cx).text().is_empty();
        self.find_open = false;
        self.find_text_subscription = None;
        self.find_previous_focus = None;
        self.find_query.clear();
        self.find_matches.clear();
        self.find_current = 0;
        self.find_searched = None;
        if clear_input {
            self.find_input
                .update(cx, |input, cx| input.set_text("", cx));
        }
        self.doc_text_state
            .update(cx, |state, cx| state.clear_range_highlights(cx));
    }

    fn focus_find_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_find_query_in_place(window, cx);
        self.find_input.update(cx, |input, cx| {
            let len = input.text().len();
            input.select(0..len, cx);
        });
    }

    fn focus_find_query_in_place(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.find_input.read(cx).focus().clone();
        window.focus(&focus, cx);
    }

    fn refresh_find_query(&mut self, cx: &mut Context<Self>) {
        let rendered = self.doc_text_state.read(cx).rendered_text();
        let matches = if self.find_query.is_empty() {
            Vec::new()
        } else {
            document_view::find_matches(rendered.as_str(), &self.find_query)
        };
        let reveal = matches.first().cloned();
        self.apply_find(cx, rendered, matches, 0, reveal);
    }

    fn retarget_find(&mut self, cx: &mut Context<Self>, rendered: RenderedText) {
        let matches = if self.find_query.is_empty() {
            Vec::new()
        } else {
            document_view::find_matches(rendered.as_str(), &self.find_query)
        };
        let old = self.find_matches.get(self.find_current).cloned();
        let (current, reveal) = document_view::find_current_after_change(old.as_ref(), &matches);
        self.apply_find(cx, rendered, matches, current, reveal);
    }

    fn apply_find(
        &mut self,
        cx: &mut Context<Self>,
        rendered: RenderedText,
        matches: Vec<Range<usize>>,
        current: usize,
        reveal: Option<Range<usize>>,
    ) {
        self.find_matches = matches;
        self.find_current = current;
        self.find_searched = Some(rendered);
        self.paint_find(cx, reveal);
        cx.notify();
    }

    fn paint_find(&mut self, cx: &mut Context<Self>, reveal: Option<Range<usize>>) {
        let colors = cx.theme().colors.clone();
        let subtle = colors.warning_subtle;
        let mut current_background = colors.warning;
        current_background.a = 0.45;
        let mut highlights: Vec<RangeHighlight> = self
            .find_matches
            .iter()
            .map(|range| RangeHighlight::new(range.clone(), subtle))
            .collect();
        if let Some(range) = self.find_matches.get(self.find_current) {
            highlights.push(RangeHighlight::new(range.clone(), current_background));
        }
        self.doc_text_state.update(cx, |state, cx| {
            if highlights.is_empty() {
                state.clear_range_highlights(cx);
            } else {
                let _ = state.set_range_highlights(highlights, cx);
            }
            if let Some(range) = reveal {
                let _ = state.reveal_range(range, cx);
            }
        });
    }

    fn step_find_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.find_open || self.find_matches.is_empty() {
            return;
        }
        let count = self.find_matches.len();
        let current = if forward {
            (self.find_current + 1) % count
        } else {
            (self.find_current + count - 1) % count
        };
        self.find_current = current;
        let range = self.find_matches[current].clone();
        self.paint_find(cx, Some(range));
        cx.notify();
    }

    fn find_in_document_action(
        &mut self,
        _: &FindInDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_find_bar(window, cx);
    }

    fn find_next_action(
        &mut self,
        _: &FindNextMatch,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.step_find_match(true, cx);
    }

    fn find_previous_action(
        &mut self,
        _: &FindPreviousMatch,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.step_find_match(false, cx);
    }

    fn find_bar_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find_open
            && event.keystroke.key == "escape"
            && !event.keystroke.modifiers.modified()
        {
            cx.stop_propagation();
            self.close_find_bar(window, cx);
        }
    }

    fn cleanup_hidden_find_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_open {
            return;
        }
        if self.find_input.read(cx).focus().is_focused(window) {
            let root = self.root_focus.clone();
            window.on_next_frame(move |window, cx| {
                root.focus(window, cx);
            });
        }
    }

    fn clear_selection_on_escape(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            if self.find_open {
                self.reset_find_bar(cx);
            }
            self.doc_text_state
                .update(cx, |state, cx| state.clear_selection(cx));
            TextSelection::clear(window, cx);
            cx.stop_propagation();
        }
    }

    fn reveal_heading_source(
        &mut self,
        source_range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.try_reveal_heading_source(&source_range, cx) {
            return;
        }
        let state_id = self.doc_text_state.entity_id();
        self.schedule_heading_reveal_retry(source_range, state_id, 60, window, cx);
    }

    fn try_reveal_heading_source(
        &mut self,
        source_range: &Range<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.doc_text_state.update(cx, |state, cx| {
            let rendered = state.rendered_text();
            if rendered.source().get(source_range.clone()).is_none() {
                return false;
            }
            if let Some(range) = rendered.range_for_source(source_range.clone()) {
                let _ = state.reveal_range(range, cx);
            }
            true
        })
    }

    fn schedule_heading_reveal_retry(
        &mut self,
        source_range: Range<usize>,
        state_id: gpui::EntityId,
        remaining: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = view.update(cx, |this, cx| {
                if this.doc_text_state.entity_id() != state_id {
                    return;
                }
                if !this.try_reveal_heading_source(&source_range, cx) && remaining > 0 {
                    this.schedule_heading_reveal_retry(
                        source_range.clone(),
                        state_id,
                        remaining - 1,
                        window,
                        cx,
                    );
                }
            });
        });
    }

    fn project_folder_for(&self, path: &str) -> String {
        let project_markdown = self.project_snapshot.project_markdown_files();
        match &self.document_location {
            Some(DocumentLocation::ProjectFolder(folder))
                if folder_has_direct_markdown(&project_markdown, folder)
                    && document_in_folder(path, folder, self.doc_include_subfolders) =>
            {
                folder.clone()
            }
            _ => document_parent(path).to_string(),
        }
    }

    fn workspace_path_for_label(&self, label: &str) -> Option<PathBuf> {
        let project = self.project_dir.as_deref()?;
        self.workspace_files
            .iter()
            .find(|file| workspace_file_label(project, file) == label)
            .cloned()
            .or_else(|| {
                self.workspace.as_ref().and_then(|workspace| {
                    (workspace_file_label(project, &workspace.path) == label)
                        .then(|| workspace.path.clone())
                })
            })
    }

    fn visible_workspace_adrs(&self) -> Vec<&Decision> {
        self.workspace
            .as_ref()
            .map(|workspace| {
                workspace
                    .decisions
                    .iter()
                    .filter(|decision| {
                        self.decision_filter
                            .as_deref()
                            .is_none_or(|scope| decision.scope_key == scope)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn visited_document_for_selected(
        &self,
        selected: &SelectedDocument,
    ) -> Option<VisitedDocument> {
        let project = self.project_dir.as_ref()?;
        match selected {
            SelectedDocument::WorkspaceSection(key) => {
                self.workspace.as_ref().and_then(|workspace| {
                    workspace
                        .sections
                        .iter()
                        .find(|section| &section.key == key)
                        .map(|section| {
                            VisitedDocument::workspace(
                                project_index::path_key(project, &workspace.path),
                                key.clone(),
                                section.title.clone(),
                                section.scope_label.clone(),
                            )
                        })
                })
            }
            SelectedDocument::WorkspaceAdr(key) => self.workspace.as_ref().and_then(|workspace| {
                workspace
                    .decisions
                    .iter()
                    .find(|decision| &decision.key == key)
                    .map(|decision| {
                        VisitedDocument::workspace_adr(
                            project_index::path_key(project, &workspace.path),
                            key.clone(),
                            decision.title.clone(),
                            decision.scope_label.clone(),
                        )
                    })
            }),
            SelectedDocument::ProjectDocument(path) => self
                .project_snapshot
                .file(path)
                .filter(|file| file.kind == ProjectFileKind::Document)
                .map(|file| VisitedDocument::project(path.clone(), file.title.clone())),
            SelectedDocument::ProjectAdr(path) => self
                .project_snapshot
                .file(path)
                .filter(|file| file.kind == ProjectFileKind::Adr)
                .map(|file| VisitedDocument::project(path.clone(), file.title.clone())),
        }
    }

    fn selected_document_for_tab(&self, tab: &VisitedDocument) -> Option<SelectedDocument> {
        let project = self.project_dir.as_ref()?;
        match tab {
            VisitedDocument::Workspace { workspace, key, .. } => {
                let loaded = self.workspace.as_ref()?;
                if project_index::path_key(project, &loaded.path) != workspace.as_str() {
                    return None;
                }
                loaded
                    .sections
                    .iter()
                    .any(|section| &section.key == key)
                    .then(|| SelectedDocument::WorkspaceSection(key.clone()))
            }
            VisitedDocument::WorkspaceAdr { workspace, key, .. } => {
                let loaded = self.workspace.as_ref()?;
                if project_index::path_key(project, &loaded.path) != workspace.as_str() {
                    return None;
                }
                loaded
                    .decisions
                    .iter()
                    .any(|decision| &decision.key == key)
                    .then(|| SelectedDocument::WorkspaceAdr(key.clone()))
            }
            VisitedDocument::Project { path, .. } => {
                self.project_snapshot
                    .file(path)
                    .and_then(|file| match file.kind {
                        ProjectFileKind::Document => {
                            Some(SelectedDocument::ProjectDocument(path.clone()))
                        }
                        ProjectFileKind::Adr => Some(SelectedDocument::ProjectAdr(path.clone())),
                        _ => None,
                    })
            }
        }
    }

    fn record_current_document(&mut self) {
        if self.page != AppPage::Documentation {
            return;
        }
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let Some(selected) = self.selected_document.clone() else {
            return;
        };
        let Some(document) = self.visited_document_for_selected(&selected) else {
            return;
        };
        let tabs = self.closable_tabs.tabs(&project).to_vec();
        if tabs.iter().any(|tab| tab.same_target(&document)) {
            return;
        }
        if let Err(error) = self
            .recent_documents
            .record_preserving(&project, document, &tabs)
        {
            log::warn!("Could not record visited document: {error:#}");
        }
    }

    fn sync_closable_tabs(&mut self) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let old_tabs = self.closable_tabs.tabs(&project).to_vec();
        let old_closed = self.closable_tabs.closed_defaults(&project).to_vec();
        let mut tabs = old_tabs.clone();
        tabs.retain(|tab| match tab {
            VisitedDocument::Project { path, .. } => {
                project_index::key_path(&project, path).is_file()
            }
            VisitedDocument::Workspace { workspace, key, .. } => {
                let path = project_index::key_path(&project, workspace);
                if !path.is_file() {
                    return false;
                }
                if let Some(loaded) = self.workspace.as_ref()
                    && project_index::path_key(&project, &loaded.path) == workspace.as_str()
                {
                    loaded.sections.iter().any(|section| section.key == *key)
                } else {
                    true
                }
            }
            VisitedDocument::WorkspaceAdr { workspace, key, .. } => {
                let path = project_index::key_path(&project, workspace);
                if !path.is_file() {
                    return false;
                }
                if let Some(loaded) = self.workspace.as_ref()
                    && project_index::path_key(&project, &loaded.path) == workspace.as_str()
                {
                    loaded.decisions.iter().any(|decision| decision.key == *key)
                } else {
                    true
                }
            }
        });
        for tab in &mut tabs {
            match tab {
                VisitedDocument::Project { path, title } => {
                    if let Some(file) = self.project_snapshot.file(path) {
                        let resolved = if file.title.trim().is_empty() {
                            path.clone()
                        } else {
                            file.title.clone()
                        };
                        if *title != resolved {
                            *title = resolved;
                        }
                    }
                }
                VisitedDocument::Workspace {
                    workspace,
                    key,
                    title,
                    scope,
                } => {
                    if let Some(loaded) = self.workspace.as_ref()
                        && project_index::path_key(&project, &loaded.path) == workspace.as_str()
                        && let Some(section) =
                            loaded.sections.iter().find(|section| &section.key == key)
                    {
                        if *title != section.title {
                            *title = section.title.clone();
                        }
                        if *scope != section.scope_label {
                            *scope = section.scope_label.clone();
                        }
                    }
                }
                VisitedDocument::WorkspaceAdr {
                    workspace,
                    key,
                    title,
                    scope,
                } => {
                    if let Some(loaded) = self.workspace.as_ref()
                        && project_index::path_key(&project, &loaded.path) == workspace.as_str()
                        && let Some(decision) = loaded
                            .decisions
                            .iter()
                            .find(|decision| &decision.key == key)
                    {
                        if *title != decision.title {
                            *title = decision.title.clone();
                        }
                        if *scope != decision.scope_label {
                            *scope = decision.scope_label.clone();
                        }
                    }
                }
            }
        }
        let (tabs, closed) = project::sync_default_closable_tabs(
            tabs,
            old_closed.clone(),
            |path| {
                if !project.join(path).is_file() {
                    return false;
                }
                if self.project_snapshot.files.is_empty() {
                    true
                } else {
                    self.project_snapshot
                        .file(path)
                        .is_some_and(|file| file.kind == ProjectFileKind::Document)
                }
            },
            |path| {
                self.project_snapshot
                    .file(path)
                    .map(|file| file.title.clone())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| path.to_string())
            },
        );
        if tabs != old_tabs || closed != old_closed {
            if let Err(error) =
                self.closable_tabs
                    .replace_project(&project, tabs.clone(), closed.clone())
            {
                log::warn!("Could not persist closable tabs: {error:#}");
            }
        }
        for tab in &tabs {
            if let Err(error) = self
                .recent_documents
                .ensure_sticky_entry(&project, tab.clone())
            {
                log::warn!("Could not record sticky document entry: {error:#}");
            }
        }
        if let Err(error) = self.recent_documents.limit_ordinary(&project, &tabs) {
            log::warn!("Could not trim recently visited documents: {error:#}");
        }
        if self.page == AppPage::ClosableTab {
            let still_open = self
                .active_closable_tab
                .as_ref()
                .is_some_and(|active| tabs.iter().any(|tab| tab.same_target(active)));
            if !still_open {
                self.active_closable_tab = None;
                self.page = if self.has_reader_documents() {
                    AppPage::Documentation
                } else {
                    AppPage::Dashboard
                };
            }
        }
    }

    fn prune_recent_documents(&mut self) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let project_files: HashSet<String> = self
            .project_snapshot
            .project_markdown_files()
            .into_iter()
            .map(|file| file.path.clone())
            .collect();
        let loaded_workspace = self.workspace.as_ref().map(|workspace| {
            (
                project_index::path_key(&project, &workspace.path),
                workspace
                    .sections
                    .iter()
                    .map(|section| section.key.clone())
                    .collect::<HashSet<_>>(),
                workspace
                    .decisions
                    .iter()
                    .map(|decision| decision.key.clone())
                    .collect::<HashSet<_>>(),
            )
        });
        let sticky_tabs = self.closable_tabs.tabs(&project).to_vec();
        if let Err(error) = self.recent_documents.retain_for_project(&project, |entry| {
            if sticky_tabs.iter().any(|tab| tab.same_target(entry)) {
                return true;
            }
            match entry {
                VisitedDocument::Project { path, .. } => project_files.contains(path),
                VisitedDocument::Workspace { workspace, key, .. } => {
                    let path = project_index::key_path(&project, workspace);
                    if !path.is_file() {
                        return false;
                    }
                    if let Some((loaded_path, section_keys, _)) = &loaded_workspace
                        && loaded_path == workspace
                    {
                        return section_keys.contains(key);
                    }
                    true
                }
                VisitedDocument::WorkspaceAdr { workspace, key, .. } => {
                    let path = project_index::key_path(&project, workspace);
                    if !path.is_file() {
                        return false;
                    }
                    if let Some((loaded_path, _, adr_keys)) = &loaded_workspace
                        && loaded_path == workspace
                    {
                        return adr_keys.contains(key);
                    }
                    true
                }
            }
        }) {
            log::warn!("Could not prune visited documents: {error:#}");
        }
    }

    fn reconcile_documentation_state(&mut self, cx: &mut Context<Self>) {
        if self.page != AppPage::Documentation {
            return;
        }
        let workspace_sections: &[DocSection] = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.sections.as_slice())
            .unwrap_or(&[]);
        let workspace_adrs: &[Decision] = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.decisions.as_slice())
            .unwrap_or(&[]);
        let loaded_workspace_label = self.project_dir.as_deref().and_then(|project| {
            self.workspace
                .as_ref()
                .map(|workspace| workspace_file_label(project, &workspace.path))
        });
        let project_markdown = self.project_snapshot.project_markdown_files();
        let previous_document = self.selected_document.clone();
        let previous_location = self.document_location.clone();
        if workspace_sections.is_empty() && workspace_adrs.is_empty() && project_markdown.is_empty()
        {
            self.selected_document = None;
            self.document_location = None;
            if previous_document.is_some() || previous_location.is_some() {
                self.reset_doc_scroll(cx);
            }
            return;
        }
        let filter_valid = self.decision_filter.as_deref().is_some_and(|scope| {
            workspace_adrs
                .iter()
                .any(|decision| decision.scope_key == scope)
        });
        if !filter_valid {
            self.decision_filter = None;
        }
        let visible_workspace_adrs: Vec<&Decision> = workspace_adrs
            .iter()
            .filter(|decision| {
                self.decision_filter
                    .as_deref()
                    .is_none_or(|scope| decision.scope_key == scope)
            })
            .collect();
        if let Some(SelectedDocument::WorkspaceAdr(key)) = self.selected_document.clone()
            && workspace_adrs.iter().any(|decision| decision.key == key)
            && !visible_workspace_adrs
                .iter()
                .any(|decision| decision.key == key)
        {
            self.selected_document = visible_workspace_adrs
                .first()
                .map(|decision| SelectedDocument::WorkspaceAdr(decision.key.clone()));
        }
        let valid_selection = match &self.selected_document {
            Some(SelectedDocument::WorkspaceSection(key)) => {
                workspace_sections.iter().any(|section| &section.key == key)
            }
            Some(SelectedDocument::WorkspaceAdr(key)) => {
                workspace_adrs.iter().any(|decision| &decision.key == key)
            }
            Some(SelectedDocument::ProjectDocument(path)) => project_markdown
                .iter()
                .any(|file| file.kind == ProjectFileKind::Document && &file.path == path),
            Some(SelectedDocument::ProjectAdr(path)) => project_markdown
                .iter()
                .any(|file| file.kind == ProjectFileKind::Adr && &file.path == path),
            None => false,
        };
        let explicit_workspace_location = loaded_workspace_label.as_deref().is_some_and(|label| {
            matches!(
                &self.document_location,
                Some(DocumentLocation::WorkspaceFile(current)) if current == label
            )
        });
        let explicit_workspace_adrs_location =
            loaded_workspace_label.as_deref().is_some_and(|label| {
                matches!(
                    &self.document_location,
                    Some(DocumentLocation::WorkspaceAdrs(current)) if current == label
                )
            });
        if !valid_selection {
            if explicit_workspace_location {
                self.selected_document = workspace_sections
                    .first()
                    .map(|section| SelectedDocument::WorkspaceSection(section.key.clone()));
            } else if explicit_workspace_adrs_location {
                self.selected_document = visible_workspace_adrs
                    .first()
                    .map(|decision| SelectedDocument::WorkspaceAdr(decision.key.clone()));
            } else if let Some((document, location)) = default_document_selection(
                loaded_workspace_label.as_deref(),
                workspace_sections,
                &visible_workspace_adrs,
                &project_markdown,
            ) {
                self.selected_document = Some(document);
                self.document_location = Some(location);
            } else {
                self.selected_document = None;
                self.document_location = None;
            }
        } else {
            match self.selected_document.clone() {
                Some(SelectedDocument::WorkspaceSection(_)) => {
                    self.document_location = loaded_workspace_label
                        .clone()
                        .map(DocumentLocation::WorkspaceFile);
                }
                Some(SelectedDocument::WorkspaceAdr(_)) => {
                    self.document_location = loaded_workspace_label
                        .clone()
                        .map(DocumentLocation::WorkspaceAdrs);
                }
                Some(SelectedDocument::ProjectDocument(path))
                | Some(SelectedDocument::ProjectAdr(path)) => {
                    let folder = self.project_folder_for(&path);
                    self.document_location = Some(DocumentLocation::ProjectFolder(folder));
                }
                None => {}
            }
        }
        if self.selected_document != previous_document
            || self.document_location != previous_location
        {
            self.reset_doc_scroll(cx);
        }
        self.record_current_document();
    }

    fn apply_selected_document(&mut self, selected: SelectedDocument, cx: &mut Context<Self>) {
        let previous = self.selected_document.clone();
        let location = match &selected {
            SelectedDocument::WorkspaceSection(_) => {
                self.project_dir.as_deref().and_then(|project| {
                    self.workspace.as_ref().map(|workspace| {
                        DocumentLocation::WorkspaceFile(workspace_file_label(
                            project,
                            &workspace.path,
                        ))
                    })
                })
            }
            SelectedDocument::WorkspaceAdr(_) => self.project_dir.as_deref().and_then(|project| {
                self.workspace.as_ref().map(|workspace| {
                    DocumentLocation::WorkspaceAdrs(workspace_file_label(project, &workspace.path))
                })
            }),
            SelectedDocument::ProjectDocument(path) | SelectedDocument::ProjectAdr(path) => Some(
                DocumentLocation::ProjectFolder(self.project_folder_for(path)),
            ),
        };
        self.selected_document = Some(selected);
        if let Some(location) = location {
            self.document_location = Some(location);
        }
        if self.selected_document != previous {
            self.reset_doc_scroll(cx);
        }
    }

    fn ensure_closable_tab(&mut self, tab: &VisitedDocument) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        if self
            .closable_tabs
            .tabs(&project)
            .iter()
            .any(|existing| existing.same_target(tab))
        {
            return;
        }
        if let Err(error) = self.closable_tabs.add_tab(&project, tab.clone()) {
            log::warn!("Could not persist closable tab: {error:#}");
            return;
        }
        if let Err(error) = self
            .recent_documents
            .ensure_sticky_entry(&project, tab.clone())
        {
            log::warn!("Could not record sticky document entry: {error:#}");
        }
    }

    fn open_document_in_closable_tab(
        &mut self,
        selected: SelectedDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.visited_document_for_selected(&selected) else {
            return;
        };
        self.ensure_closable_tab(&target);
        self.activate_closable_tab(target, window, cx);
    }

    fn discard_invalid_closable_tab(&mut self, target: &VisitedDocument, cx: &mut Context<Self>) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let was_active = self.page == AppPage::ClosableTab
            && self
                .active_closable_tab
                .as_ref()
                .is_some_and(|active| active.same_target(target));
        if let Err(error) = self.closable_tabs.close_tab(&project, target, None) {
            log::warn!("Could not remove invalid closable tab: {error:#}");
        }
        let tabs = self.closable_tabs.tabs(&project).to_vec();
        if let Err(error) = self.recent_documents.limit_ordinary(&project, &tabs) {
            log::warn!("Could not trim recently visited documents: {error:#}");
        }
        self.prune_recent_documents();
        if was_active {
            self.reset_find_bar(cx);
            self.clear_doc_selection(cx);
            self.active_closable_tab = None;
            self.page = if self.has_reader_documents() {
                AppPage::Documentation
            } else {
                AppPage::Dashboard
            };
            if self.page == AppPage::Documentation {
                self.reconcile_documentation_state(cx);
            }
        }
        self.notify("Document no longer exists", Severity::Warning, cx);
        self.sync_menus(cx);
        cx.notify();
    }

    fn activate_closable_tab(
        &mut self,
        target: VisitedDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        if !self
            .closable_tabs
            .tabs(&project)
            .iter()
            .any(|tab| tab.same_target(&target))
        {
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
        let same_active = self.page == AppPage::ClosableTab
            && self
                .active_closable_tab
                .as_ref()
                .is_some_and(|active| active.same_target(&target));
        if !same_active {
            self.reset_find_bar(cx);
        }
        if self.doc_toc_open {
            self.close_doc_toc_popup(window, cx);
        }
        self.clear_doc_selection(cx);
        match &target {
            VisitedDocument::Workspace { workspace, key, .. } => {
                let path = project_index::key_path(&project, workspace);
                if !path.is_file() {
                    self.discard_invalid_closable_tab(&target, cx);
                    return;
                }
                let is_current = self.selected_workspace.as_deref() == Some(path.as_path())
                    && self.workspace.is_some();
                if !is_current {
                    self.load_selected_workspace_to(
                        path,
                        Some(StartupPage::Documentation),
                        None,
                        false,
                        WorkspaceLoadTarget::Documentation(Some(key.clone())),
                        window,
                        cx,
                    );
                    if self.load_error.is_some() {
                        return;
                    }
                }
                if self.selected_document_for_tab(&target).is_none() {
                    self.discard_invalid_closable_tab(&target, cx);
                    return;
                }
            }
            VisitedDocument::WorkspaceAdr { workspace, key, .. } => {
                let path = project_index::key_path(&project, workspace);
                if !path.is_file() {
                    self.discard_invalid_closable_tab(&target, cx);
                    return;
                }
                let is_current = self.selected_workspace.as_deref() == Some(path.as_path())
                    && self.workspace.is_some();
                if !is_current {
                    self.load_selected_workspace_to(
                        path,
                        Some(StartupPage::Documentation),
                        None,
                        false,
                        WorkspaceLoadTarget::Adrs(Some(key.clone())),
                        window,
                        cx,
                    );
                    if self.load_error.is_some() {
                        return;
                    }
                }
                if self.selected_document_for_tab(&target).is_none() {
                    self.discard_invalid_closable_tab(&target, cx);
                    return;
                }
                self.decision_filter = None;
            }
            VisitedDocument::Project { path, .. } => {
                let exists = project_index::key_path(&project, path).is_file()
                    && self.project_snapshot.file(path).is_some_and(|file| {
                        matches!(file.kind, ProjectFileKind::Document | ProjectFileKind::Adr)
                    });
                if !exists {
                    self.discard_invalid_closable_tab(&target, cx);
                    return;
                }
            }
        }
        let Some(selected) = self.selected_document_for_tab(&target) else {
            self.discard_invalid_closable_tab(&target, cx);
            return;
        };
        self.apply_selected_document(selected, cx);
        self.edit_mode = false;
        self.dirty.store(false, Ordering::Relaxed);
        self.active_closable_tab = Some(target);
        self.page = AppPage::ClosableTab;
        self.sync_menus(cx);
        cx.notify();
    }

    fn is_visiting_closable_tab(&self) -> bool {
        if self.page != AppPage::ClosableTab {
            return false;
        }
        let Some(project) = self.project_dir.as_deref() else {
            return false;
        };
        let Some(active) = self.active_closable_tab.as_ref() else {
            return false;
        };
        self.closable_tabs
            .tabs(project)
            .iter()
            .any(|tab| tab.same_target(active))
    }

    fn close_active_closable_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.active_closable_tab.clone() else {
            return;
        };
        self.close_closable_tab(&active, window, cx);
    }

    fn close_closable_tab(
        &mut self,
        target: &VisitedDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        if !self
            .closable_tabs
            .tabs(&project)
            .iter()
            .any(|tab| tab.same_target(target))
        {
            return;
        }
        let active = self.page == AppPage::ClosableTab
            && self
                .active_closable_tab
                .as_ref()
                .is_some_and(|active| active.same_target(target));
        let closed_default = match target {
            VisitedDocument::Project { path, .. }
                if CLOSABLE_TAB_DEFAULTS.contains(&path.as_str()) =>
            {
                Some(path.clone())
            }
            _ => None,
        };
        if let Err(error) = self
            .closable_tabs
            .close_tab(&project, target, closed_default)
        {
            log::warn!("Could not persist closable tab close: {error:#}");
        }
        let tabs = self.closable_tabs.tabs(&project).to_vec();
        if let Err(error) = self.recent_documents.limit_ordinary(&project, &tabs) {
            log::warn!("Could not trim recently visited documents: {error:#}");
        }
        if active {
            if self.doc_toc_open {
                self.close_doc_toc_popup(window, cx);
            }
            self.reset_find_bar(cx);
            self.clear_doc_selection(cx);
            self.active_closable_tab = None;
            if let Some(selected) = self.selected_document_for_tab(target) {
                self.apply_selected_document(selected, cx);
            }
            self.page = AppPage::Documentation;
        }
        self.sync_menus(cx);
        cx.notify();
    }

    fn header_tabs(&self) -> Vec<HeaderTab> {
        let Some(project) = self.project_dir.as_deref() else {
            return Vec::new();
        };
        let mut tabs = vec![HeaderTab::Page(AppPage::Dashboard)];
        if self.workspace.is_some() {
            tabs.push(HeaderTab::Page(AppPage::Diagrams));
        }
        if self.has_reader_documents() {
            tabs.push(HeaderTab::Page(AppPage::Documentation));
        }
        if self.has_linear_tab() {
            tabs.push(HeaderTab::Page(AppPage::Linear));
        }
        tabs.extend(
            self.closable_tabs
                .tabs(project)
                .iter()
                .cloned()
                .map(HeaderTab::Closable),
        );
        tabs
    }

    fn header_tab_is_active(&self, tab: &HeaderTab) -> bool {
        match tab {
            HeaderTab::Page(page) => self.page == *page,
            HeaderTab::Closable(target) => {
                self.page == AppPage::ClosableTab
                    && self
                        .active_closable_tab
                        .as_ref()
                        .is_some_and(|active| active.same_target(target))
            }
        }
    }

    fn active_header_tab(&self) -> Option<(usize, HeaderTab)> {
        self.header_tabs()
            .into_iter()
            .enumerate()
            .find(|(_, tab)| self.header_tab_is_active(tab))
    }

    fn reveal_active_header_tab(&mut self) {
        let active = self.active_header_tab();
        let unchanged = match (&self.revealed_header_tab, &active) {
            (Some((previous_index, previous_tab)), Some((index, tab))) => {
                previous_index == index && previous_tab.matches(tab)
            }
            (None, None) => true,
            _ => false,
        };
        if unchanged {
            return;
        }
        if let Some((index, _)) = &active {
            self.tab_strip_scroll.scroll_to_item(*index);
        }
        self.revealed_header_tab = active;
    }

    fn cycle_header_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = self.header_tabs();
        let Some(current) = tabs.iter().position(|tab| self.header_tab_is_active(tab)) else {
            return;
        };
        let Some(next) = step_header_tab_index(current, tabs.len(), forward) else {
            return;
        };
        match tabs[next].clone() {
            HeaderTab::Page(page) => self.select_page(page, window, cx),
            HeaderTab::Closable(target) => self.activate_closable_tab(target, window, cx),
        }
    }

    fn show_workspace_document(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.prepare_documentation_page(cx) {
            return;
        }
        let location = self.project_dir.as_deref().and_then(|project| {
            self.workspace.as_ref().map(|workspace| {
                DocumentLocation::WorkspaceFile(workspace_file_label(project, &workspace.path))
            })
        });
        self.selected_document = Some(SelectedDocument::WorkspaceSection(key));
        self.document_location = location;
        self.reset_doc_scroll(cx);
        self.record_current_document();
        self.sync_menus(cx);
        cx.notify();
    }

    fn show_workspace_adr(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.prepare_documentation_page(cx) {
            return;
        }
        let location = self.project_dir.as_deref().and_then(|project| {
            self.workspace.as_ref().map(|workspace| {
                DocumentLocation::WorkspaceAdrs(workspace_file_label(project, &workspace.path))
            })
        });
        self.selected_document = Some(SelectedDocument::WorkspaceAdr(key));
        self.document_location = location;
        self.reset_doc_scroll(cx);
        self.record_current_document();
        self.sync_menus(cx);
        cx.notify();
    }

    fn show_project_document(&mut self, path: String, cx: &mut Context<Self>) {
        if self
            .project_snapshot
            .file(&path)
            .is_none_or(|file| file.kind != ProjectFileKind::Document)
            || !self.prepare_documentation_page(cx)
        {
            return;
        }
        let folder = self.project_folder_for(&path);
        self.selected_document = Some(SelectedDocument::ProjectDocument(path));
        self.document_location = Some(DocumentLocation::ProjectFolder(folder));
        self.reset_doc_scroll(cx);
        self.record_current_document();
        self.sync_menus(cx);
        cx.notify();
    }

    fn show_project_adr(&mut self, path: String, cx: &mut Context<Self>) {
        if self
            .project_snapshot
            .file(&path)
            .is_none_or(|file| file.kind != ProjectFileKind::Adr)
            || !self.prepare_documentation_page(cx)
        {
            return;
        }
        let folder = self.project_folder_for(&path);
        self.selected_document = Some(SelectedDocument::ProjectAdr(path));
        self.document_location = Some(DocumentLocation::ProjectFolder(folder));
        self.reset_doc_scroll(cx);
        self.record_current_document();
        self.sync_menus(cx);
        cx.notify();
    }

    fn open_workspace_adrs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.as_ref() else {
            return;
        };
        if workspace.decisions.is_empty() || self.workspace_adrs_active() {
            return;
        }
        let selected = match &self.selected_document {
            Some(SelectedDocument::WorkspaceAdr(key))
                if workspace
                    .decisions
                    .iter()
                    .any(|decision| &decision.key == key) =>
            {
                Some(key.clone())
            }
            _ => workspace
                .decisions
                .first()
                .map(|decision| decision.key.clone()),
        };
        let location = self.project_dir.as_deref().map(|project| {
            DocumentLocation::WorkspaceAdrs(workspace_file_label(project, &workspace.path))
        });
        if !self.prepare_documentation_page(cx) {
            return;
        }
        if self.doc_toc_open {
            self.close_doc_toc_popup(window, cx);
        }
        self.selected_document = selected.map(SelectedDocument::WorkspaceAdr);
        self.document_location = location;
        self.decision_filter = None;
        self.reset_doc_scroll(cx);
        self.record_current_document();
        self.sync_menus(cx);
        cx.notify();
    }

    fn select_document_location(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(location) = document_location_from_key(key) else {
            return;
        };
        match location {
            DocumentLocation::WorkspaceFile(label) => {
                let Some(path) = self.workspace_path_for_label(&label) else {
                    return;
                };
                let is_loaded = self.selected_workspace.as_deref() == Some(path.as_path())
                    && self.workspace.is_some();
                if !is_loaded {
                    if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
                        self.notify(
                            "Save or discard layout changes before opening another workspace file.",
                            Severity::Warning,
                            cx,
                        );
                        return;
                    }
                    self.load_selected_workspace_to(
                        path,
                        Some(StartupPage::Documentation),
                        None,
                        false,
                        WorkspaceLoadTarget::Documentation(None),
                        window,
                        cx,
                    );
                    return;
                }
                let sections = self
                    .workspace
                    .as_ref()
                    .map(|workspace| workspace.sections.as_slice())
                    .unwrap_or(&[]);
                let selected_key = match &self.selected_document {
                    Some(SelectedDocument::WorkspaceSection(key))
                        if sections.iter().any(|section| &section.key == key) =>
                    {
                        Some(key.clone())
                    }
                    _ => sections.first().map(|section| section.key.clone()),
                };
                let previous_document = self.selected_document.clone();
                self.active_closable_tab = None;
                self.page = AppPage::Documentation;
                self.document_location = Some(DocumentLocation::WorkspaceFile(label));
                self.selected_document = selected_key.map(SelectedDocument::WorkspaceSection);
                if self.selected_document != previous_document {
                    self.reset_doc_scroll(cx);
                }
                self.record_current_document();
                self.sync_menus(cx);
                cx.notify();
            }
            DocumentLocation::WorkspaceAdrs(label) => {
                let Some(path) = self.workspace_path_for_label(&label) else {
                    return;
                };
                let is_loaded = self.selected_workspace.as_deref() == Some(path.as_path())
                    && self.workspace.is_some();
                if !is_loaded {
                    if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
                        self.notify(
                            "Save or discard layout changes before opening another workspace file.",
                            Severity::Warning,
                            cx,
                        );
                        return;
                    }
                    self.load_selected_workspace_to(
                        path,
                        Some(StartupPage::Documentation),
                        None,
                        false,
                        WorkspaceLoadTarget::Adrs(None),
                        window,
                        cx,
                    );
                    return;
                }
                let visible = self.visible_workspace_adrs();
                let selected_key = match &self.selected_document {
                    Some(SelectedDocument::WorkspaceAdr(key))
                        if visible.iter().any(|decision| &decision.key == key) =>
                    {
                        Some(key.clone())
                    }
                    _ => visible.first().map(|decision| decision.key.clone()),
                };
                let previous_document = self.selected_document.clone();
                self.active_closable_tab = None;
                self.page = AppPage::Documentation;
                self.document_location = Some(DocumentLocation::WorkspaceAdrs(label));
                self.selected_document = selected_key.map(SelectedDocument::WorkspaceAdr);
                if self.selected_document != previous_document {
                    self.reset_doc_scroll(cx);
                }
                self.record_current_document();
                self.sync_menus(cx);
                cx.notify();
            }
            DocumentLocation::ProjectFolder(folder) => {
                let project_markdown = self.project_snapshot.project_markdown_files();
                if !folder_has_direct_markdown(&project_markdown, &folder) {
                    return;
                }
                let keep_current = match &self.selected_document {
                    Some(SelectedDocument::ProjectDocument(path))
                    | Some(SelectedDocument::ProjectAdr(path)) => {
                        document_in_folder(path, &folder, self.doc_include_subfolders)
                    }
                    _ => false,
                };
                let previous_document = self.selected_document.clone();
                if !keep_current {
                    let files =
                        folder_markdown(&project_markdown, &folder, self.doc_include_subfolders);
                    let Some(first) = files.first() else {
                        return;
                    };
                    self.selected_document = Some(project_document_selection(first));
                }
                self.active_closable_tab = None;
                self.page = AppPage::Documentation;
                self.document_location = Some(DocumentLocation::ProjectFolder(folder));
                if self.selected_document != previous_document {
                    self.reset_doc_scroll(cx);
                }
                self.record_current_document();
                self.sync_menus(cx);
                cx.notify();
            }
        }
    }

    fn set_documentation_split(&mut self, share: f32, cx: &mut Context<Self>) {
        if self.documentation_split.recently_visited_share() == share {
            return;
        }
        if let Err(error) = self.documentation_split.set_recently_visited_share(share) {
            log::warn!("Could not persist documentation split: {error:#}");
        }
        cx.notify();
    }

    fn set_document_include_subfolders(&mut self, checked: bool, cx: &mut Context<Self>) {
        if self.doc_include_subfolders == checked {
            return;
        }
        self.doc_include_subfolders = checked;
        if let Some(DocumentLocation::ProjectFolder(folder)) = self.document_location.clone() {
            let selected_path = match &self.selected_document {
                Some(SelectedDocument::ProjectDocument(path))
                | Some(SelectedDocument::ProjectAdr(path)) => Some(path.clone()),
                _ => None,
            };
            if let Some(path) = selected_path {
                let project_markdown = self.project_snapshot.project_markdown_files();
                if !folder_has_direct_markdown(&project_markdown, &folder)
                    || !document_in_folder(&path, &folder, checked)
                {
                    self.document_location = Some(DocumentLocation::ProjectFolder(
                        document_parent(&path).to_string(),
                    ));
                }
            }
        }
        self.record_current_document();
        cx.notify();
    }

    fn remove_visited_document(&mut self, entry: &VisitedDocument) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        if let Err(error) = self.recent_documents.remove(&project, entry) {
            log::warn!("Could not remove visited document: {error:#}");
        }
    }

    fn open_visited_document(
        &mut self,
        entry: VisitedDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        match entry.clone() {
            VisitedDocument::Project { path, title } => {
                let kind = self
                    .project_snapshot
                    .file(&path)
                    .map(|file| file.kind)
                    .filter(|kind| {
                        matches!(kind, ProjectFileKind::Document | ProjectFileKind::Adr)
                    });
                if let Some(kind) = kind
                    && project_index::key_path(&project, &path).is_file()
                {
                    match kind {
                        ProjectFileKind::Document => self.show_project_document(path, cx),
                        ProjectFileKind::Adr => self.show_project_adr(path, cx),
                        _ => {}
                    }
                } else {
                    self.remove_visited_document(&entry);
                    self.notify(
                        format!("Document no longer exists: {title}"),
                        Severity::Warning,
                        cx,
                    );
                    self.prune_recent_documents();
                    self.reconcile_documentation_state(cx);
                    cx.notify();
                }
            }
            VisitedDocument::Workspace {
                workspace,
                key,
                title,
                ..
            } => {
                let path = project_index::key_path(&project, &workspace);
                if !path.is_file() {
                    self.remove_visited_document(&entry);
                    self.notify(
                        format!("Workspace file no longer exists: {}", path.display()),
                        Severity::Warning,
                        cx,
                    );
                    self.prune_recent_documents();
                    self.reconcile_documentation_state(cx);
                    cx.notify();
                    return;
                }
                let is_current = self.selected_workspace.as_deref() == Some(path.as_path())
                    && self.workspace.is_some();
                if is_current {
                    if self.workspace.as_ref().is_some_and(|workspace| {
                        workspace.sections.iter().any(|section| section.key == key)
                    }) {
                        self.show_workspace_document(key, cx);
                    } else {
                        self.remove_visited_document(&entry);
                        self.notify(
                            format!("Document no longer exists: {title}"),
                            Severity::Warning,
                            cx,
                        );
                        self.prune_recent_documents();
                        self.reconcile_documentation_state(cx);
                        cx.notify();
                    }
                    return;
                }
                if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
                    self.notify(
                        "Save or discard layout changes before opening another workspace file.",
                        Severity::Warning,
                        cx,
                    );
                    return;
                }
                self.load_selected_workspace_to(
                    path,
                    Some(StartupPage::Documentation),
                    None,
                    false,
                    WorkspaceLoadTarget::Documentation(Some(key.clone())),
                    window,
                    cx,
                );
                if self.load_error.is_some() {
                    return;
                }
                let remains = self.workspace.as_ref().is_some_and(|workspace| {
                    workspace.sections.iter().any(|section| section.key == key)
                });
                if !remains {
                    self.remove_visited_document(&entry);
                    self.notify(
                        format!("Document no longer exists: {title}"),
                        Severity::Warning,
                        cx,
                    );
                    cx.notify();
                }
            }
            VisitedDocument::WorkspaceAdr {
                workspace,
                key,
                title,
                ..
            } => {
                let path = project_index::key_path(&project, &workspace);
                if !path.is_file() {
                    self.remove_visited_document(&entry);
                    self.notify(
                        format!("Workspace file no longer exists: {}", path.display()),
                        Severity::Warning,
                        cx,
                    );
                    self.prune_recent_documents();
                    self.reconcile_documentation_state(cx);
                    cx.notify();
                    return;
                }
                let is_current = self.selected_workspace.as_deref() == Some(path.as_path())
                    && self.workspace.is_some();
                if is_current {
                    if self.workspace.as_ref().is_some_and(|workspace| {
                        workspace
                            .decisions
                            .iter()
                            .any(|decision| decision.key == key)
                    }) {
                        self.decision_filter = None;
                        self.show_workspace_adr(key, cx);
                    } else {
                        self.remove_visited_document(&entry);
                        self.notify(
                            format!("Document no longer exists: {title}"),
                            Severity::Warning,
                            cx,
                        );
                        self.prune_recent_documents();
                        self.reconcile_documentation_state(cx);
                        cx.notify();
                    }
                    return;
                }
                if self.edit_mode && self.dirty.load(Ordering::Relaxed) {
                    self.notify(
                        "Save or discard layout changes before opening another workspace file.",
                        Severity::Warning,
                        cx,
                    );
                    return;
                }
                self.load_selected_workspace_to(
                    path,
                    Some(StartupPage::Documentation),
                    None,
                    false,
                    WorkspaceLoadTarget::Adrs(Some(key.clone())),
                    window,
                    cx,
                );
                if self.load_error.is_some() {
                    return;
                }
                let remains = self.workspace.as_ref().is_some_and(|workspace| {
                    workspace
                        .decisions
                        .iter()
                        .any(|decision| decision.key == key)
                });
                if !remains {
                    self.remove_visited_document(&entry);
                    self.notify(
                        format!("Document no longer exists: {title}"),
                        Severity::Warning,
                        cx,
                    );
                    cx.notify();
                }
            }
        }
    }

    fn toggle_doc_toc_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc_toc_open {
            self.close_doc_toc_popup(window, cx);
        } else {
            self.doc_toc_previous_focus = window.focused(cx);
            self.doc_toc_open = true;
            cx.notify();
            window.focus(&self.doc_toc_focus, cx);
        }
    }

    fn close_doc_toc_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.doc_toc_open {
            return;
        }
        self.doc_toc_open = false;
        match self.doc_toc_previous_focus.take() {
            Some(previous) => window.focus(&previous, cx),
            None => window.focus(&self.root_focus, cx),
        }
        cx.notify();
    }

    fn set_decision_filter(&mut self, value: String, cx: &mut Context<Self>) {
        self.decision_filter = if value.is_empty() { None } else { Some(value) };
        self.reconcile_documentation_state(cx);
        cx.notify();
    }

    fn external_link_modal_open(&self) -> bool {
        self.external_link_confirmation.is_some()
    }

    fn prompt_external_link(
        &mut self,
        url: String,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_focus = match self.external_link_confirmation.take() {
            Some(pending) => pending.previous_focus,
            None => window.focused(cx),
        };
        self.external_link_confirmation = Some(PendingExternalLink {
            url,
            anchor,
            viewport: window.viewport_size(),
            scroll_offset: self.doc_scroll.offset(),
            page: self.page,
            selected_document: self.selected_document.clone(),
            active_closable_tab: self.active_closable_tab.clone(),
            text_state: self.doc_text_state.entity_id(),
            previous_focus,
        });
        window.focus(&self.external_link_focus, cx);
        self.schedule_external_link_initial_focus(window, cx);
        cx.notify();
    }

    fn schedule_external_link_initial_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        window.on_next_frame(move |window, _cx| {
            let view = view.clone();
            window.on_next_frame(move |window, cx| {
                let _ = view.update(cx, |this, cx| {
                    if this.external_link_confirmation.is_some()
                        && this.external_link_focus.is_focused(window)
                    {
                        window.focus_next(cx);
                    }
                });
            });
        });
    }

    fn close_external_link_confirmation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PendingExternalLink> {
        let pending = self.external_link_confirmation.take()?;
        if let Some(previous) = pending.previous_focus.as_ref() {
            window.focus(previous, cx);
        } else {
            window.focus(&self.root_focus, cx);
        }
        Some(pending)
    }

    fn reconcile_external_link_confirmation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stale = self
            .external_link_confirmation
            .as_ref()
            .is_some_and(|pending| {
                pending.viewport != window.viewport_size()
                    || pending.scroll_offset != self.doc_scroll.offset()
                    || pending.page != self.page
                    || pending.selected_document != self.selected_document
                    || pending.active_closable_tab != self.active_closable_tab
                    || pending.text_state != self.doc_text_state.entity_id()
            });
        if stale {
            self.close_external_link_confirmation(window, cx);
        }
    }

    fn open_markdown_link(
        &mut self,
        url: &str,
        anchor: Point<Pixels>,
        source_file: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let url = url.trim();
        if is_external_document_link(url) {
            self.prompt_external_link(url.to_string(), anchor, window, cx);
            return;
        }
        let (target, fragment) = match url.split_once('#') {
            Some((target, fragment)) => (target, Some(fragment)),
            None => (url, None),
        };
        if target.is_empty() {
            if let Some(fragment) = fragment
                && !fragment.is_empty()
                && !fragment.starts_with('/')
            {
                if let Some(decision_key) = self
                    .find_decision(fragment)
                    .map(|decision| decision.key.clone())
                {
                    self.decision_filter = None;
                    self.show_workspace_adr(decision_key, cx);
                    return;
                }
                if let Some(source_range) = self.heading_range_for_fragment(fragment) {
                    self.reveal_heading_source(source_range, window, cx);
                }
            }
            return;
        }

        if target.to_ascii_lowercase().ends_with(".md") {
            if let (Some(project), Some(source)) =
                (self.project_dir.as_deref(), source_file.as_deref())
                && let Some(path) = project_index::resolve_relative_path(source, target)
            {
                let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
                let keys = [
                    project_index::path_key(project, &canonical),
                    project_index::path_key(project, &path),
                ];
                for key in keys {
                    if let Some(doc) = self.project_snapshot.file(&key) {
                        match doc.kind {
                            ProjectFileKind::Document => {
                                self.show_project_document(key, cx);
                                return;
                            }
                            ProjectFileKind::Adr => {
                                self.show_project_adr(key, cx);
                                return;
                            }
                            _ => {}
                        }
                    }
                }
            }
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
                self.show_workspace_document(key, cx);
            }
            return;
        }

        if let Some(source) = source_file.as_deref()
            && let Some(path) = project_index::resolve_relative_path(source, target)
            && path.is_file()
        {
            open_file_externally(&path, cx);
        }
    }

    fn current_document_body(&self) -> Option<String> {
        match &self.selected_document {
            Some(SelectedDocument::WorkspaceSection(key)) => {
                self.workspace.as_ref().and_then(|workspace| {
                    workspace
                        .sections
                        .iter()
                        .find(|section| &section.key == key)
                        .map(|section| section.content.clone())
                })
            }
            Some(SelectedDocument::WorkspaceAdr(key)) => {
                self.workspace.as_ref().and_then(|workspace| {
                    workspace
                        .decisions
                        .iter()
                        .find(|decision| &decision.key == key)
                        .map(|decision| decision.content.clone())
                })
            }
            Some(SelectedDocument::ProjectDocument(path))
            | Some(SelectedDocument::ProjectAdr(path)) => {
                let project_dir = self
                    .project_dir
                    .as_deref()
                    .unwrap_or_else(|| Path::new("."));
                let file_path = project_index::key_path(project_dir, path);
                let content = std::fs::read_to_string(file_path).ok()?;
                Some(document::parse_document(&content, None, path).body)
            }
            None => None,
        }
    }

    fn heading_range_for_fragment(&self, fragment: &str) -> Option<Range<usize>> {
        let body = self.current_document_body()?;
        let body = document::renderable_markdown(body);
        let headings = document_view::headings(&body);
        document_view::heading_source_for_fragment(&headings, fragment)
    }

    fn toc_list(
        &self,
        id: &'static str,
        headings: &[document_view::DocHeading],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let mut list = div().id(id).flex().flex_col().w_full();
        for (index, heading) in headings.iter().enumerate() {
            let source = heading.source.clone();
            let hover = colors.hover;
            let fg = colors.fg;
            let row = div()
                .id(gpui::ElementId::Name(SharedString::from(format!(
                    "{id}-{index}"
                ))))
                .w_full()
                .flex()
                .items_start()
                .py(px(4.0))
                .pl(px(8.0 + heading.depth as f32 * 12.0))
                .pr(px(8.0))
                .rounded(theme.radius(Radius::Sm))
                .text_size(theme.text_size(TextSize::Sm))
                .text_color(colors.fg_muted)
                .cursor_pointer()
                .hover(move |style| style.bg(hover).text_color(fg))
                .child(heading.label.clone())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.reveal_heading_source(source.clone(), window, cx);
                    }),
                );
            list = list.child(row);
        }
        list.into_any_element()
    }

    fn find_decision(&self, number: &str) -> Option<&Decision> {
        let workspace = self.workspace.as_ref()?;
        if matches!(self.page, AppPage::Documentation | AppPage::ClosableTab)
            && let Some(SelectedDocument::WorkspaceAdr(key)) = &self.selected_document
            && let Some(current) = workspace
                .decisions
                .iter()
                .find(|decision| &decision.key == key)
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
            self.sync_menus(cx);
            cx.notify();
        }
    }

    fn distribute_selected(&mut self, kind: DistributeKind, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, |canvas, cx| {
                diagram::distribute_selection(canvas, cx, kind);
            });
            self.dirty.store(true, Ordering::Relaxed);
            self.sync_menus(cx);
            cx.notify();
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
        self.sync_menus(cx);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, diagram::undo);
            self.dirty.store(true, Ordering::Relaxed);
            self.sync_menus(cx);
            cx.notify();
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(canvas) = &self.canvas {
            canvas.update(cx, diagram::redo);
            self.dirty.store(true, Ordering::Relaxed);
            self.sync_menus(cx);
            cx.notify();
        }
    }

    fn closable_tab_labels(&self, project: &Path) -> Vec<(VisitedDocument, String, String)> {
        let mut items: Vec<(VisitedDocument, String, String, bool)> = Vec::new();
        for tab in self.closable_tabs.tabs(project) {
            match tab {
                VisitedDocument::Project { path, .. } => {
                    let name = Path::new(path)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .filter(|name| !name.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| path.clone());
                    items.push((tab.clone(), name, path.clone(), true));
                }
                VisitedDocument::Workspace {
                    workspace,
                    key,
                    title,
                    scope,
                } => {
                    let resolved = self
                        .workspace
                        .as_ref()
                        .filter(|loaded| {
                            project_index::path_key(project, &loaded.path) == workspace.as_str()
                        })
                        .and_then(|loaded| {
                            loaded
                                .sections
                                .iter()
                                .find(|section| &section.key == key)
                                .map(|section| (section.title.clone(), section.scope_label.clone()))
                        })
                        .unwrap_or_else(|| (title.clone(), scope.clone()));
                    let tooltip = if resolved.1.trim().is_empty() {
                        workspace.clone()
                    } else {
                        format!("{} · {}", resolved.1, workspace)
                    };
                    items.push((tab.clone(), resolved.0, tooltip, false));
                }
                VisitedDocument::WorkspaceAdr {
                    workspace,
                    key,
                    title,
                    scope,
                } => {
                    let resolved = self
                        .workspace
                        .as_ref()
                        .filter(|loaded| {
                            project_index::path_key(project, &loaded.path) == workspace.as_str()
                        })
                        .and_then(|loaded| {
                            loaded
                                .decisions
                                .iter()
                                .find(|decision| &decision.key == key)
                                .map(|decision| {
                                    (decision.title.clone(), decision.scope_label.clone())
                                })
                        })
                        .unwrap_or_else(|| (title.clone(), scope.clone()));
                    let tooltip = if resolved.1.trim().is_empty() {
                        workspace.clone()
                    } else {
                        format!("{} · {}", resolved.1, workspace)
                    };
                    items.push((tab.clone(), resolved.0, tooltip, false));
                }
            }
        }
        let labels: Vec<String> = items.iter().map(|item| item.1.clone()).collect();
        items
            .into_iter()
            .map(|(tab, label, tooltip, is_project)| {
                let display = if is_project
                    && labels
                        .iter()
                        .filter(|candidate| **candidate == label)
                        .count()
                        > 1
                {
                    match &tab {
                        VisitedDocument::Project { path, .. } => path.clone(),
                        _ => label,
                    }
                } else {
                    label
                };
                (tab, display, tooltip)
            })
            .collect()
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let has_docs = self.has_reader_documents();
        let active_slug = if self.page == AppPage::ClosableTab {
            ""
        } else {
            self.page.slug()
        };
        let mut tab_entries: Vec<(&'static str, ApplicationCommand)> =
            vec![("dashboard", ApplicationCommand::Dashboard)];
        if self.workspace.is_some() {
            tab_entries.push(("diagrams", ApplicationCommand::Diagrams));
        }
        if has_docs {
            tab_entries.push(("docs", ApplicationCommand::Documentation));
        }
        if self.has_linear_tab() {
            tab_entries.push(("linear", ApplicationCommand::Linear));
        }
        let mut tab_items: Vec<AnyElement> = tab_entries
            .into_iter()
            .enumerate()
            .map(|(index, (slug, command))| {
                let title = command.title();
                let active = active_slug == slug;
                div()
                    .id(("page-tab", index))
                    .role(Role::Tab)
                    .aria_selected(active)
                    .aria_label(title)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(36.0))
                    .px(px(10.0))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .text_size(theme.text_size(TextSize::Sm))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { colors.fg } else { colors.fg_muted })
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|style| style.text_color(colors.fg))
                    .focus_ring(cx)
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_application_command(command, window, cx);
                    }))
                    .child(title)
                    .when(active, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .h(px(2.0))
                                .bg(colors.fg),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        if let Some(project) = self.project_dir.as_deref() {
            for (index, (tab, label, tooltip)) in
                self.closable_tab_labels(project).into_iter().enumerate()
            {
                let active = self.page == AppPage::ClosableTab
                    && self
                        .active_closable_tab
                        .as_ref()
                        .is_some_and(|active| active.same_target(&tab));
                let target_for_click = tab.clone();
                let target_for_close = tab.clone();
                let close_tip = format!("Close {label}");
                tab_items.push(
                    div()
                        .id(("closable-tab", index))
                        .role(Role::Tab)
                        .aria_selected(active)
                        .aria_label(label.clone())
                        .relative()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(36.0))
                        .max_w(px(200.0))
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .text_size(theme.text_size(TextSize::Sm))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { colors.fg } else { colors.fg_muted })
                        .child(
                            div()
                                .id(("closable-tab-label", index))
                                .flex()
                                .flex_1()
                                .items_center()
                                .min_w_0()
                                .h_full()
                                .px(px(8.0))
                                .tab_index(0)
                                .cursor_pointer()
                                .hover(|style| style.text_color(colors.fg))
                                .focus_ring(cx)
                                .tooltip(Tooltip::text(tooltip.clone()))
                                .on_mouse_down(MouseButton::Left, |_, window, _| {
                                    window.prevent_default()
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.activate_closable_tab(
                                        target_for_click.clone(),
                                        window,
                                        cx,
                                    );
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(label.clone()),
                                ),
                        )
                        .child(
                            IconButton::new(("closable-tab-close", index), IconName::X)
                                .variant(ButtonVariant::Ghost)
                                .size(ControlSize::Sm)
                                .tooltip(close_tip)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.close_closable_tab(&target_for_close, window, cx);
                                })),
                        )
                        .when(active, |tab| {
                            tab.child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(2.0))
                                    .bg(colors.fg),
                            )
                        })
                        .into_any_element(),
                );
            }
        }
        let tab_strip = div()
            .id("page-tabs")
            .role(Role::TabList)
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .track_scroll(&self.tab_strip_scroll)
            .overflow_x_scroll()
            .children(tab_items);

        let identity = match &self.workspace {
            Some(workspace) => workspace_display_name(workspace, self.project_dir.as_deref()),
            None => self
                .project_dir
                .as_deref()
                .map(project_directory_name)
                .unwrap_or_else(|| "Repotics".to_string()),
        };
        let overview_tip = if self.workspace.is_some() {
            "Workspace overview"
        } else {
            "Project overview"
        };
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
        let right = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .max_w(px(240.0))
                    .min_w_0()
                    .text_size(theme.text_size(TextSize::Sm))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(identity),
            )
            .child(
                IconButton::new("overview-toggle", IconName::Info)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .tooltip(overview_tip)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_overview_dialog(window, cx);
                    })),
            )
            .child(
                IconButton::new("theme-toggle", theme_icon)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .tooltip(theme_tip)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run_application_command(ApplicationCommand::ToggleTheme, window, cx);
                    })),
            );

        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .h(px(36.0))
            .px(px(12.0))
            .border_b_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .child(tab_strip)
            .child(right)
            .into_any_element()
    }

    fn diagrams_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(workspace) = &self.workspace else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let colors = theme.colors.clone();

        let mut groups: Vec<(ViewType, Vec<(usize, &crate::model::ViewEntry)>)> = Vec::new();
        for (index, view) in workspace.views.iter().enumerate() {
            if let Some((_, views)) = groups
                .iter_mut()
                .find(|(view_type, _)| *view_type == view.view_type)
            {
                views.push((index, view));
            } else {
                groups.push((view.view_type, vec![(index, view)]));
            }
        }
        let mut accordion = Accordion::new(workspace.path.to_string_lossy().into_owned())
            .multiple()
            .first_open();
        for (view_type, views) in groups {
            let count = views.len();
            let rows: Vec<AnyElement> = views
                .into_iter()
                .map(|(index, view)| {
                    let selected = self.current_view.as_deref() == Some(view.key.as_str());
                    let key = view.key.clone();
                    ListItem::new(("view-row", index), view.title.clone())
                        .description(view.key.clone())
                        .selected(selected)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_view(key.clone(), window, cx);
                        }))
                        .into_any_element()
                })
                .collect();
            accordion = accordion.item(
                AccordionItem::new(format!("{} ({count})", view_type.label()))
                    .child(div().flex().flex_col().gap_0p5().children(rows)),
            );
        }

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
                    .child(div().w_full().p_2().child(accordion)),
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
            let mut container = div().flex_1().min_h_0().relative().child(canvas.clone());
            if let Some(cursor) = self.space_pan.cursor().cursor_style() {
                container = container.cursor(cursor);
            }
            return container.into_any_element();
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

    fn find_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (colors, small_text_size) = {
            let theme = cx.theme();
            (theme.colors.clone(), theme.text_size(TextSize::Sm))
        };
        let count = if self.find_query.is_empty() {
            None
        } else if self.find_matches.is_empty() {
            Some("No results".to_string())
        } else {
            let current = self.find_current.min(self.find_matches.len() - 1) + 1;
            Some(format!("{current} of {}", self.find_matches.len()))
        };
        let has_matches = !self.find_matches.is_empty();
        div()
            .id("find-bar")
            .key_context("FindBar")
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px(px(32.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(colors.border)
            .capture_key_down(cx.listener(Self::find_bar_key_down))
            .on_action(cx.listener(Self::find_next_action))
            .on_action(cx.listener(Self::find_previous_action))
            .child(
                div().w(px(280.0)).child(
                    Input::new(&self.find_input)
                        .size(ControlSize::Sm)
                        .clearable()
                        .prefix(
                            Icon::new(IconName::Search)
                                .size(IconSize::Sm)
                                .color(colors.fg_subtle),
                        ),
                ),
            )
            .when_some(count, |bar, count| {
                bar.child(
                    div()
                        .flex_none()
                        .text_size(small_text_size)
                        .text_color(colors.fg_muted)
                        .child(count),
                )
            })
            .child(
                IconButton::new("find-previous", IconName::ChevronUp)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .tooltip("Previous match")
                    .disabled(!has_matches)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.step_find_match(false, cx);
                        this.focus_find_query_in_place(window, cx);
                    })),
            )
            .child(
                IconButton::new("find-next", IconName::ChevronDown)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .tooltip("Next match")
                    .disabled(!has_matches)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.step_find_match(true, cx);
                        this.focus_find_query_in_place(window, cx);
                    })),
            )
            .child(
                IconButton::new("find-close", IconName::X)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .tooltip("Close find bar")
                    .on_click(cx.listener(|this, _, window, cx| this.close_find_bar(window, cx))),
            )
            .into_any_element()
    }

    fn document_pane(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        selected_document: &SelectedDocument,
        open_in_tab: bool,
    ) -> Option<(AnyElement, Option<AnyElement>)> {
        let project_dir = self
            .project_dir
            .as_deref()
            .unwrap_or_else(|| Path::new("."));
        let (label, title, body, base, source_file, adr_number, status, date, toc_allowed): (
            String,
            String,
            String,
            Arc<Path>,
            Option<PathBuf>,
            Option<String>,
            Option<String>,
            Option<String>,
            bool,
        ) = match selected_document {
            SelectedDocument::WorkspaceSection(key) => {
                let Some(workspace) = self.workspace.as_ref() else {
                    return None;
                };
                let section = workspace
                    .sections
                    .iter()
                    .find(|section| &section.key == key)?;
                let base: Arc<Path> = workspace
                    .path
                    .parent()
                    .map(Arc::from)
                    .unwrap_or_else(|| Arc::from(Path::new(".")));
                let workspace_file = workspace
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| workspace.path.display().to_string());
                (
                    format!("workspace:{workspace_file}"),
                    section.title.clone(),
                    section.content.clone(),
                    base,
                    Some(workspace.path.clone()),
                    None,
                    nonempty_text(section.status.as_deref()),
                    nonempty_text(section.date.as_deref()),
                    true,
                )
            }
            SelectedDocument::WorkspaceAdr(key) => {
                let Some(workspace) = self.workspace.as_ref() else {
                    return None;
                };
                let decision = workspace
                    .decisions
                    .iter()
                    .find(|decision| &decision.key == key)?;
                let base: Arc<Path> = workspace
                    .path
                    .parent()
                    .map(Arc::from)
                    .unwrap_or_else(|| Arc::from(Path::new(".")));
                (
                    decision.scope_label.clone(),
                    decision.title.clone(),
                    decision.content.clone(),
                    base,
                    Some(workspace.path.clone()),
                    (!decision.number.trim().is_empty()).then(|| decision.number.clone()),
                    Some(if decision.status.trim().is_empty() {
                        "Draft".to_string()
                    } else {
                        decision.status.trim().to_string()
                    }),
                    nonempty_text(Some(decision.date.as_str())),
                    false,
                )
            }
            SelectedDocument::ProjectDocument(path) | SelectedDocument::ProjectAdr(path) => {
                let file = self.project_snapshot.file(path)?;
                if !matches!(file.kind, ProjectFileKind::Document | ProjectFileKind::Adr) {
                    return None;
                }
                let is_adr = file.kind == ProjectFileKind::Adr;
                let file_path = project_index::key_path(project_dir, &file.path);
                let content = match std::fs::read_to_string(&file_path) {
                    Ok(content) => content,
                    Err(error) => {
                        return Some((
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .p_8()
                                .child(
                                    ErrorView::new(
                                        if is_adr {
                                            "project-adr-error"
                                        } else {
                                            "project-document-error"
                                        },
                                        IconName::TriangleAlert,
                                        if is_adr {
                                            "Could not read project ADR"
                                        } else {
                                            "Could not read project document"
                                        },
                                    )
                                    .detail(format!("{}: {error}", file_path.display())),
                                )
                                .into_any_element(),
                            None,
                        ));
                    }
                };
                let parsed = document::parse_document(&content, None, &file.path);
                let base: Arc<Path> = file_path
                    .parent()
                    .map(Arc::from)
                    .unwrap_or_else(|| Arc::from(Path::new(".")));
                if is_adr {
                    let number = nonempty_text(parsed.front_matter.adr.as_deref())
                        .or_else(|| nonempty_text(file.adr_number.as_deref()))
                        .or_else(|| document::adr_number(&file.path));
                    (
                        "Project ADR".to_string(),
                        parsed.title,
                        parsed.body,
                        base,
                        Some(file_path),
                        number,
                        nonempty_text(parsed.front_matter.status.as_deref()),
                        nonempty_text(parsed.front_matter.date.as_deref()),
                        false,
                    )
                } else {
                    (
                        String::new(),
                        parsed.title,
                        parsed.body,
                        base,
                        Some(file_path),
                        None,
                        nonempty_text(parsed.front_matter.status.as_deref()),
                        nonempty_text(parsed.front_matter.date.as_deref()),
                        true,
                    )
                }
            }
        };

        let body = document::renderable_markdown(body);
        let headings = document_view::headings(&body);
        let toc_available = toc_allowed && !headings.is_empty();
        let wide = window.viewport_size().width >= px(DOCS_RAIL_BREAKPOINT);
        let narrow = !wide;
        let source_for_link = source_file.clone();

        let (colors, text_view_style, base_text_size, small_text_size, floating_shadow, header) = {
            let theme = cx.theme();
            let colors = theme.colors.clone();
            let mut badges: Vec<AnyElement> = Vec::new();
            if let Some(chip) = nonempty_text(Some(label.as_str())) {
                badges.push(Badge::new(chip).tone(Tone::Neutral).into_any_element());
            }
            if let Some(number) = nonempty_text(adr_number.as_deref()) {
                badges.push(
                    Badge::new(format!("ADR {}", decision_number(&number)))
                        .tone(Tone::Neutral)
                        .into_any_element(),
                );
            }
            if let Some(status) = nonempty_text(status.as_deref()) {
                badges.push(
                    Badge::new(status.clone())
                        .tone(status_tone(&status))
                        .dot()
                        .into_any_element(),
                );
            }
            if let Some(date) = nonempty_text(date.as_deref()) {
                let date = date_only(&date);
                if !date.is_empty() {
                    badges.push(
                        div()
                            .text_size(theme.text_size(TextSize::Sm))
                            .text_color(colors.fg_subtle)
                            .child(date)
                            .into_any_element(),
                    );
                }
            }
            let badge_row = (!badges.is_empty()).then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(badges)
                    .into_any_element()
            });
            let text_view_style = document_view::text_view_style(theme);
            let base_text_size = theme.text_size(TextSize::Base);
            let small_text_size = theme.text_size(TextSize::Sm);
            let floating_shadow = theme.elevation(Elevation::Floating);
            let title_block = div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .when_some(badge_row, |block, badges| block.child(badges))
                .child(
                    div()
                        .text_size(theme.text_size(TextSize::Xxl))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.fg)
                        .child(title),
                );
            let selected_for_button = selected_document.clone();
            let controls = div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .when_some(source_file, |controls, path| {
                    controls.child(
                        IconButton::new("doc-open-with-editor", IconName::Pencil)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip("Open with editor")
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.open_file_with_editor(path.clone(), cx);
                            })),
                    )
                })
                .when(open_in_tab, |controls| {
                    controls.child(
                        IconButton::new("doc-open-in-tab", IconName::ExternalLink)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip("Open in tab")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_document_in_closable_tab(
                                    selected_for_button.clone(),
                                    window,
                                    cx,
                                );
                            })),
                    )
                })
                .when(narrow && toc_available, |controls| {
                    controls.child(
                        IconButton::new("doc-toc-toggle", IconName::List)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip("On this page")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_doc_toc_popup(window, cx);
                            })),
                    )
                });
            let header = div()
                .flex_none()
                .flex()
                .items_start()
                .justify_between()
                .gap_4()
                .px(px(32.0))
                .pt(px(16.0))
                .pb(px(12.0))
                .border_b_1()
                .border_color(colors.border)
                .child(title_block)
                .child(controls);
            (
                colors,
                text_view_style,
                base_text_size,
                small_text_size,
                floating_shadow,
                header,
            )
        };

        self.doc_text_state
            .update(cx, |state, cx| state.set_text(&body, cx));
        let popup_toc = (narrow && self.doc_toc_open && toc_available)
            .then(|| self.toc_list("doc-toc-popup", &headings, cx));
        let rail_toc =
            (wide && toc_available).then(|| self.toc_list("doc-toc-rail", &headings, cx));
        let link_app = cx.entity().downgrade();
        let image_base = base.clone();
        let reveal_scroll = self.doc_scroll.clone();
        let content = TextView::new(&self.doc_text_state)
            .w_full()
            .text_size(base_text_size)
            .line_height(base_text_size * 1.6)
            .style(text_view_style)
            .selectable(true)
            .selection_format(SelectionFormat::Plain)
            .scrollable(false)
            .markdown_extensions(self.doc_markdown_extensions.clone())
            .shared_code_block_highlighter(self.doc_code_highlighter.clone())
            .code_block_actions(document_view::code_block_actions)
            .image_source(move |uri| document_view::image_source(uri, &image_base))
            .on_link_click(move |url, event, window, cx| {
                let anchor = event.position();
                let source = source_for_link.clone();
                let _ = link_app.update(cx, |this, cx| {
                    this.open_markdown_link(url.as_ref(), anchor, source, window, cx);
                });
            })
            .on_reveal(move |line, _window, _cx| {
                document_view::reveal_in_scroll(&reveal_scroll, line);
            });

        let scroll = ScrollArea::new("docs-scroll")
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
            );
        let body_area = div().relative().flex_1().min_h_0().flex().child(scroll);
        let body_area = if narrow && self.doc_toc_open && toc_available {
            let close_scrim = cx.entity().downgrade();
            let close_heading = cx.entity().downgrade();
            let popup_toc = popup_toc.expect("popup TOC built above");
            body_area
                .child(
                    div()
                        .id("doc-toc-scrim")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            let _ = close_scrim
                                .update(cx, |this, cx| this.close_doc_toc_popup(window, cx));
                        }),
                )
                .child(
                    div()
                        .id("doc-toc-panel")
                        .absolute()
                        .top_0()
                        .right(px(0.0))
                        .h_full()
                        .w(px(280.0))
                        .flex()
                        .flex_col()
                        .bg(colors.overlay)
                        .border_l_1()
                        .border_color(colors.border)
                        .shadow(floating_shadow)
                        .occlude()
                        .track_focus(&self.doc_toc_focus)
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "escape"
                                && !event.keystroke.modifiers.modified()
                            {
                                cx.stop_propagation();
                                this.close_doc_toc_popup(window, cx);
                            }
                        }))
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .h(px(44.0))
                                .px(px(16.0))
                                .border_b_1()
                                .border_color(colors.border)
                                .text_size(small_text_size)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("On this page"),
                        )
                        .child(
                            ScrollArea::new("doc-toc-popup-scroll")
                                .vertical()
                                .flex_1()
                                .min_h_0()
                                .child(
                                    div()
                                        .p_2()
                                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                            let _ = close_heading.update(cx, |this, cx| {
                                                this.close_doc_toc_popup(window, cx)
                                            });
                                        })
                                        .child(popup_toc),
                                ),
                        ),
                )
        } else {
            body_area
        };

        let find_bar = self.find_open.then(|| self.find_bar(cx));
        let main = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(colors.bg)
            .on_key_down(cx.listener(Self::clear_selection_on_escape))
            .child(header)
            .when_some(find_bar, |column, bar| column.child(bar))
            .child(body_area);

        let right_rail = (wide && toc_available).then(|| {
            let toc = rail_toc.expect("rail TOC built above");
            div()
                .w(px(240.0))
                .flex_none()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(colors.border)
                .bg(colors.bg)
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .h(px(44.0))
                        .px(px(16.0))
                        .border_b_1()
                        .border_color(colors.border)
                        .text_size(small_text_size)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("On this page"),
                )
                .child(
                    ScrollArea::new("doc-toc-rail-scroll")
                        .vertical()
                        .flex_1()
                        .min_h_0()
                        .child(div().p_2().child(toc)),
                )
        });
        Some((
            main.into_any_element(),
            right_rail.map(|rail| rail.into_any_element()),
        ))
    }

    fn docs_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let workspace_sections: &[DocSection] = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.sections.as_slice())
            .unwrap_or(&[]);
        let workspace_adrs: &[Decision] = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.decisions.as_slice())
            .unwrap_or(&[]);
        let project_markdown = self.project_snapshot.project_markdown_files();
        if workspace_sections.is_empty() && workspace_adrs.is_empty() && project_markdown.is_empty()
        {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new(
                        "no-docs",
                        IconName::BookOpen,
                        "No documentation in this project",
                    )
                    .body("Add Markdown files to the project or documentation sections and ADRs to the workspace."),
                )
                .into_any_element();
        }
        let project_dir = self
            .project_dir
            .as_deref()
            .unwrap_or_else(|| Path::new("."));
        let workspace_label = self
            .workspace
            .as_ref()
            .map(|workspace| workspace_file_label(project_dir, &workspace.path));
        let selected_document = self.visible_selected_document();
        let location = match &selected_document {
            Some(SelectedDocument::WorkspaceSection(_)) => match workspace_label.clone() {
                Some(label) => DocumentLocation::WorkspaceFile(label),
                None => return div().into_any_element(),
            },
            Some(SelectedDocument::WorkspaceAdr(_)) => match workspace_label.clone() {
                Some(label) => DocumentLocation::WorkspaceAdrs(label),
                None => return div().into_any_element(),
            },
            Some(SelectedDocument::ProjectDocument(path))
            | Some(SelectedDocument::ProjectAdr(path)) => {
                let folder = match &self.document_location {
                    Some(DocumentLocation::ProjectFolder(folder))
                        if folder_has_direct_markdown(&project_markdown, folder)
                            && document_in_folder(path, folder, self.doc_include_subfolders) =>
                    {
                        folder.clone()
                    }
                    _ => document_parent(path).to_string(),
                };
                DocumentLocation::ProjectFolder(folder)
            }
            None => match &self.document_location {
                Some(DocumentLocation::WorkspaceFile(label))
                    if workspace_label.as_deref() == Some(label.as_str()) =>
                {
                    DocumentLocation::WorkspaceFile(label.clone())
                }
                Some(DocumentLocation::WorkspaceAdrs(label))
                    if workspace_label.as_deref() == Some(label.as_str()) =>
                {
                    DocumentLocation::WorkspaceAdrs(label.clone())
                }
                _ => return div().into_any_element(),
            },
        };
        let sidebar = self.docs_sidebar(
            project_dir,
            workspace_sections,
            workspace_adrs,
            &project_markdown,
            &location,
            selected_document.as_ref(),
            cx,
        );
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let Some(selected_document) = selected_document.as_ref() else {
            let (id, icon, title) = match &location {
                DocumentLocation::WorkspaceAdrs(_) => (
                    "no-workspace-adrs",
                    IconName::GitBranch,
                    "No ADRs in this workspace",
                ),
                _ => (
                    "no-workspace-docs",
                    IconName::BookOpen,
                    "No explicit documentation in this workspace",
                ),
            };
            let main = div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(colors.bg)
                .child(
                    EmptyState::new(id, icon, title)
                        .body("Select another workspace file or a project directory."),
                );
            return div()
                .size_full()
                .flex()
                .min_h_0()
                .child(sidebar)
                .child(main)
                .into_any_element();
        };
        let Some((main, right_rail)) = self.document_pane(window, cx, selected_document, true)
        else {
            return div().into_any_element();
        };
        div()
            .size_full()
            .flex()
            .min_h_0()
            .child(sidebar)
            .child(main)
            .when_some(right_rail, |page, rail| page.child(rail))
            .into_any_element()
    }

    fn closable_tab_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(active) = self.active_closable_tab.as_ref() else {
            return div().into_any_element();
        };
        let Some(selected) = self.selected_document_for_tab(active) else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(EmptyState::new(
                    "closable-tab-missing",
                    IconName::BookOpen,
                    "Document unavailable",
                ))
                .into_any_element();
        };
        let Some((main, right_rail)) = self.document_pane(window, cx, &selected, false) else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(EmptyState::new(
                    "closable-tab-missing",
                    IconName::BookOpen,
                    "Document unavailable",
                ))
                .into_any_element();
        };
        div()
            .size_full()
            .flex()
            .min_h_0()
            .child(main)
            .when_some(right_rail, |page, rail| page.child(rail))
            .into_any_element()
    }

    fn workspace_selector(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let project = self.project_dir.as_deref()?;
        if self.workspace_files.len() <= 1 {
            return None;
        }
        let files: Vec<(SharedString, PathBuf)> = self
            .workspace_files
            .iter()
            .map(|file| {
                (
                    SharedString::from(workspace_file_label(project, file)),
                    file.clone(),
                )
            })
            .collect();
        let selected = self.selected_workspace.as_deref().and_then(|path| {
            files
                .iter()
                .find(|(_, file)| file.as_path() == path)
                .map(|(label, _)| label.clone())
        });
        let choices: Vec<Choice> = files
            .iter()
            .map(|(label, _)| Choice::new(label.clone(), label.clone()))
            .collect();
        let mut select = Select::new("workspace-selector", choices)
            .placeholder("Select workspace file")
            .label("Workspace file")
            .size(ControlSize::Sm)
            .on_change(cx.listener(move |this, value: &SharedString, window, cx| {
                if let Some((_, path)) = files
                    .iter()
                    .find(|(label, _)| label.as_ref() == value.as_ref())
                {
                    this.select_workspace(path.clone(), window, cx);
                }
            }));
        if let Some(selected) = selected {
            select = select.selected(selected);
        }
        Some(
            div()
                .flex_none()
                .w(px(260.0))
                .max_w_full()
                .child(select)
                .into_any_element(),
        )
    }

    fn visited_document_row_text(
        &self,
        project_dir: &Path,
        entry: &VisitedDocument,
    ) -> (String, String) {
        match entry {
            VisitedDocument::Workspace {
                workspace: workspace_path,
                key,
                title,
                scope,
            } => {
                let resolved = self
                    .workspace
                    .as_ref()
                    .filter(|workspace| {
                        project_index::path_key(project_dir, &workspace.path)
                            == workspace_path.as_str()
                    })
                    .and_then(|workspace| {
                        workspace
                            .sections
                            .iter()
                            .find(|section| &section.key == key)
                            .map(|section| (section.title.clone(), section.scope_label.clone()))
                    });
                resolved.unwrap_or_else(|| (title.clone(), scope.clone()))
            }
            VisitedDocument::WorkspaceAdr {
                workspace: workspace_path,
                key,
                title,
                scope,
            } => {
                let resolved = self
                    .workspace
                    .as_ref()
                    .filter(|workspace| {
                        project_index::path_key(project_dir, &workspace.path)
                            == workspace_path.as_str()
                    })
                    .and_then(|workspace| {
                        workspace
                            .decisions
                            .iter()
                            .find(|decision| &decision.key == key)
                            .map(|decision| (decision.title.clone(), decision.scope_label.clone()))
                    });
                resolved.unwrap_or_else(|| (title.clone(), scope.clone()))
            }
            VisitedDocument::Project { path, title } => {
                let resolved = self
                    .project_snapshot
                    .file(path)
                    .map(|file| file.title.clone())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| title.clone());
                (resolved, path.clone())
            }
        }
    }

    fn docs_sidebar(
        &self,
        project_dir: &Path,
        workspace_sections: &[DocSection],
        workspace_adrs: &[Decision],
        project_markdown: &[&project_index::ProjectFile],
        location: &DocumentLocation,
        selected_key: Option<&SelectedDocument>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scope_filter = match location {
            DocumentLocation::WorkspaceAdrs(_) => self.workspace_scope_filter(workspace_adrs, cx),
            _ => None,
        };
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let (location_count, location_rows): (usize, Vec<AnyElement>) = match location {
            DocumentLocation::WorkspaceFile(_) => (
                workspace_sections.len(),
                workspace_sections
                    .iter()
                    .enumerate()
                    .map(|(index, section)| {
                        let key = section.key.clone();
                        ListItem::new(("doc-row", index), section.title.clone())
                            .description(section.scope_label.clone())
                            .selected(
                                selected_key
                                    == Some(&SelectedDocument::WorkspaceSection(
                                        section.key.clone(),
                                    )),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_workspace_document(key.clone(), cx);
                            }))
                            .into_any_element()
                    })
                    .collect(),
            ),
            DocumentLocation::WorkspaceAdrs(_) => {
                let filtered: Vec<&Decision> = workspace_adrs
                    .iter()
                    .filter(|decision| {
                        self.decision_filter
                            .as_deref()
                            .is_none_or(|scope| decision.scope_key == scope)
                    })
                    .collect();
                let count = filtered.len();
                let rows = filtered
                    .into_iter()
                    .enumerate()
                    .map(|(index, decision)| {
                        let key = decision.key.clone();
                        let status = if decision.status.trim().is_empty() {
                            "Draft".to_string()
                        } else {
                            decision.status.clone()
                        };
                        ListItem::new(
                            ("workspace-adr-row", index),
                            format!("{}  {}", decision_number(&decision.number), decision.title),
                        )
                        .description(decision.scope_label.clone())
                        .selected(
                            selected_key
                                == Some(&SelectedDocument::WorkspaceAdr(decision.key.clone())),
                        )
                        .trailing(Badge::new(status.clone()).tone(status_tone(&status)).dot())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_workspace_adr(key.clone(), cx);
                        }))
                        .into_any_element()
                    })
                    .collect();
                (count, rows)
            }
            DocumentLocation::ProjectFolder(folder) => {
                let files = folder_markdown(project_markdown, folder, self.doc_include_subfolders);
                let count = files.len();
                let rows = files
                    .into_iter()
                    .enumerate()
                    .map(|(index, file)| {
                        let path = file.path.clone();
                        if file.kind == ProjectFileKind::Adr {
                            let title = if file.title.trim().is_empty() {
                                file.path.clone()
                            } else {
                                file.title.clone()
                            };
                            let mut row = ListItem::new(("project-adr-row", index), title)
                                .description(file.path.clone())
                                .selected(
                                    selected_key
                                        == Some(&SelectedDocument::ProjectAdr(file.path.clone())),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.show_project_adr(path.clone(), cx);
                                }));
                            if let Some(number) = &file.adr_number {
                                row = row.trailing(
                                    Badge::new(format!("ADR {}", decision_number(number)))
                                        .tone(Tone::Neutral),
                                );
                            }
                            row.into_any_element()
                        } else {
                            ListItem::new(("project-doc-row", index), file.path.clone())
                                .description(file.title.clone())
                                .selected(
                                    selected_key
                                        == Some(&SelectedDocument::ProjectDocument(
                                            file.path.clone(),
                                        )),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.show_project_document(path.clone(), cx);
                                }))
                                .into_any_element()
                        }
                    })
                    .collect();
                (count, rows)
            }
        };

        let open_tabs = self.closable_tabs.tabs(project_dir).to_vec();
        let mut history_rows: Vec<AnyElement> = Vec::new();
        for (index, tab) in open_tabs.iter().enumerate() {
            let (row_title, row_description) = self.visited_document_row_text(project_dir, tab);
            let selected = visited_document_is_selected(tab, selected_key);
            let target = tab.clone();
            history_rows.push(
                div()
                    .relative()
                    .rounded(theme.radius(Radius::Md))
                    .bg(colors.selection)
                    .border_l_2()
                    .border_color(colors.accent)
                    .child(
                        ListItem::new(("sticky-doc-row", index), row_title)
                            .description(row_description)
                            .selected(selected)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.activate_closable_tab(target.clone(), window, cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        for (index, entry) in self
            .recent_documents
            .entries(project_dir)
            .iter()
            .filter(|entry| !open_tabs.iter().any(|tab| tab.same_target(entry)))
            .enumerate()
        {
            let (row_title, row_description) = self.visited_document_row_text(project_dir, entry);
            let selected = visited_document_is_selected(entry, selected_key);
            let entry = entry.clone();
            history_rows.push(
                ListItem::new(("recent-doc-row", index), row_title)
                    .description(row_description)
                    .selected(selected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_visited_document(entry.clone(), window, cx);
                    }))
                    .into_any_element(),
            );
        }

        let mut workspace_files = self.workspace_files.clone();
        if let Some(workspace) = &self.workspace
            && !workspace_files.contains(&workspace.path)
        {
            workspace_files.push(workspace.path.clone());
            project::sort_workspace_files(&mut workspace_files);
        }
        let loaded_workspace = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.path.as_path());
        let mut tree_nodes =
            workspace_file_tree_nodes(project_dir, &workspace_files, loaded_workspace);
        tree_nodes.extend(project_folder_tree_nodes(project_dir, project_markdown));
        let location_select = TreeSelect::new("documentation-location-select", tree_nodes)
            .selected(document_location_key(location))
            .placeholder("Select documentation location")
            .on_change(cx.listener(|this, key: &SharedString, window, cx| {
                this.select_document_location(key.as_ref(), window, cx);
            }));
        let include_subfolders = Checkbox::new(
            "documentation-include-subfolders",
            self.doc_include_subfolders,
        )
        .label("Include subfolders")
        .disabled(!matches!(location, DocumentLocation::ProjectFolder(_)))
        .on_change(cx.processor(|this, checked: bool, _window, cx| {
            this.set_document_include_subfolders(checked, cx);
        }));

        let location_pane = div()
            .size_full()
            .flex()
            .flex_col()
            .when_some(scope_filter, |pane, filter| {
                pane.child(div().flex_none().px(px(12.0)).pt(px(8.0)).child(filter))
            })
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
                            .children(location_rows),
                    ),
            );
        let history_content = if history_rows.is_empty() {
            div()
                .px(px(20.0))
                .py(px(8.0))
                .text_size(theme.text_size(TextSize::Xs))
                .text_color(colors.fg_subtle)
                .child("No recently visited documents yet")
        } else {
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .p_2()
                .children(history_rows)
        };
        let history_pane = div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .pt_2()
                    .px(px(20.0))
                    .text_size(theme.text_size(TextSize::Xs))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg_subtle)
                    .child("Recently visited"),
            )
            .child(
                ScrollArea::new("recent-docs-scroll")
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(history_content),
            );
        let bottom_share = self.documentation_split.recently_visited_share();
        let split = SplitPane::new("documentation-sidebar-split", Axis::Vertical, px(120.0))
            .pane(location_pane)
            .pane(history_pane)
            .sizes(&[1.0 - bottom_share, bottom_share])
            .on_resize(cx.listener(|this, shares: &[f32], _window, cx| {
                this.set_documentation_split(shares[1], cx);
            }));

        div()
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
                            .child(location_count.to_string()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px(px(12.0))
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(location_select)
                    .child(include_subfolders),
            )
            .child(div().flex_1().min_h_0().flex().child(split))
            .into_any_element()
    }

    fn workspace_scope_filter(
        &self,
        workspace_adrs: &[Decision],
        cx: &mut Context<Self>,
    ) -> Option<Select> {
        let scopes: Vec<&str> = {
            let mut seen = Vec::new();
            for decision in workspace_adrs {
                if !seen.contains(&decision.scope_key.as_str()) {
                    seen.push(decision.scope_key.as_str());
                }
            }
            seen
        };
        if scopes.len() <= 1 {
            return None;
        }
        let choices: Vec<Choice> = std::iter::once(Choice::new("", "All documentation scopes"))
            .chain(scopes.iter().map(|scope| {
                let label = workspace_adrs
                    .iter()
                    .find(|decision| decision.scope_key == *scope)
                    .map(|decision| decision.scope_label.clone())
                    .unwrap_or_else(|| (*scope).to_string());
                Choice::new((*scope).to_string(), label)
            }))
            .collect();
        let filter_value = self.decision_filter.clone().unwrap_or_default();
        Some(
            Select::new("decision-scope-filter", choices)
                .selected(filter_value)
                .placeholder("All documentation scopes")
                .size(ControlSize::Sm)
                .on_change(cx.listener(|this, value: &SharedString, _, cx| {
                    this.set_decision_filter(value.to_string(), cx);
                })),
        )
    }

    fn workspace_meta_line(
        &self,
        workspace: &LoadedWorkspace,
        project: &Path,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let path = workspace_file_label(project, &workspace.path);
        let kind = if self.workspace_is_dsl { "DSL" } else { "JSON" };
        let modified = date_only(&workspace.workspace.last_modified_date);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_size(theme.text_size(TextSize::Sm))
                    .text_color(colors.fg_muted)
                    .child(path),
            )
            .child(Badge::new(kind).tone(Tone::Neutral))
            .when(!modified.is_empty(), |row| {
                row.child(
                    div()
                        .text_size(theme.text_size(TextSize::Sm))
                        .text_color(colors.fg_subtle)
                        .child("·"),
                )
                .child(
                    div()
                        .text_size(theme.text_size(TextSize::Sm))
                        .text_color(colors.fg_subtle)
                        .child(format!("Last modified {modified}")),
                )
            })
            .into_any_element()
    }

    fn workspace_count_grid(
        &self,
        workspace: &LoadedWorkspace,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let counts = workspace_counts(workspace);
        self.count_grid(
            &[
                ("People", counts.people),
                ("Software systems", counts.software_systems),
                ("Elements", counts.elements),
                ("Relationships", counts.relationships),
                ("Views", counts.views),
                ("Docs", counts.documentation_sections),
                ("ADRs", counts.decisions),
            ],
            cx,
        )
    }

    fn count_grid(&self, facts: &[(&str, usize)], cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(28.0))
            .gap_y(px(16.0))
            .children(facts.iter().map(|(label, count)| {
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .min_w(px(92.0))
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xs))
                            .text_color(colors.fg_subtle)
                            .child(label.to_string()),
                    )
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Xl))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .child(count.to_string()),
                    )
                    .into_any_element()
            }))
            .into_any_element()
    }

    fn dashboard_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(project) = &self.project_dir else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let sm = theme.text_size(TextSize::Sm);
        let lg = theme.text_size(TextSize::Lg);
        if self.workspace_files.is_empty() && self.workspace.is_none() && self.load_error.is_none()
        {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    ScrollArea::new("dashboard-empty-scroll")
                        .vertical()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div()
                                .w_full()
                                .max_w(px(860.0))
                                .mx_auto()
                                .px(px(32.0))
                                .py(px(32.0))
                                .flex()
                                .flex_col()
                                .gap_8()
                                .child(
                                    div().py(px(24.0)).flex().justify_center().child(
                                        EmptyState::new(
                                            "no-workspace-files",
                                            IconName::FolderOpen,
                                            "No workspace files in this project",
                                        )
                                        .body(
                                            "This project has no workspace.json or *.dsl file yet.",
                                        ),
                                    ),
                                )
                                .child(self.dashboard_linear_section(cx)),
                        ),
                )
                .into_any_element();
        }
        if let Some(error) = &self.load_error {
            let selector = self.workspace_selector(cx);
            let mut page = div().size_full().flex().flex_col();
            if let Some(selector) = selector {
                let selected = self
                    .selected_workspace
                    .as_deref()
                    .map(|file| workspace_file_label(project, file))
                    .unwrap_or_else(|| "Workspace failed to load".to_string());
                page = page.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .px(px(32.0))
                        .py(px(10.0))
                        .border_b_1()
                        .border_color(colors.border)
                        .child(
                            div()
                                .min_w_0()
                                .text_size(sm)
                                .text_color(colors.fg_muted)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(selected),
                        )
                        .child(selector),
                );
            }
            return page
                .child(
                    ScrollArea::new("dashboard-error-scroll")
                        .vertical()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div()
                                .w_full()
                                .max_w(px(860.0))
                                .mx_auto()
                                .px(px(32.0))
                                .py(px(32.0))
                                .flex()
                                .flex_col()
                                .gap_8()
                                .child(
                                    div().py(px(24.0)).flex().justify_center().child(
                                        ErrorView::new(
                                            "workspace-load-error",
                                            IconName::TriangleAlert,
                                            "Could not open workspace",
                                        )
                                        .detail(error.clone()),
                                    ),
                                )
                                .child(self.dashboard_linear_section(cx)),
                        ),
                )
                .into_any_element();
        }
        let Some(workspace) = &self.workspace else {
            let mut empty = EmptyState::new(
                "no-workspace-selected",
                IconName::FolderOpen,
                "No workspace selected",
            )
            .body("Choose a workspace file to open its views, documentation and ADRs.");
            if let Some(selector) = self.workspace_selector(cx) {
                empty = empty.action(selector);
            }
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    ScrollArea::new("dashboard-empty-scroll")
                        .vertical()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div()
                                .w_full()
                                .max_w(px(860.0))
                                .mx_auto()
                                .px(px(32.0))
                                .py(px(32.0))
                                .flex()
                                .flex_col()
                                .gap_8()
                                .child(div().py(px(24.0)).flex().justify_center().child(empty))
                                .child(self.dashboard_linear_section(cx)),
                        ),
                )
                .into_any_element();
        };
        let title = workspace_display_name(workspace, Some(project));
        let description = workspace.workspace.description.trim().to_string();
        let selector = self.workspace_selector(cx);
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px(px(32.0))
            .pt(px(20.0))
            .pb(px(16.0))
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(lg)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(title),
                    )
                    .when(!description.is_empty(), |left| {
                        left.child(
                            div()
                                .text_size(sm)
                                .text_color(colors.fg_muted)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(description),
                        )
                    }),
            )
            .when_some(selector, |row, selector| row.child(selector));
        let meta = self.workspace_meta_line(workspace, project, cx);
        let counts = self.workspace_count_grid(workspace, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(
                ScrollArea::new("dashboard-overview-scroll")
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(860.0))
                            .mx_auto()
                            .px(px(32.0))
                            .py(px(24.0))
                            .flex()
                            .flex_col()
                            .gap_8()
                            .child(meta)
                            .child(counts)
                            .child(self.dashboard_linear_section(cx)),
                    ),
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
                            .child("Repotics"),
                    )
                    .child(
                        div()
                            .text_size(theme.text_size(TextSize::Md))
                            .text_color(colors.fg_muted)
                            .child(
                                "Open a project directory to browse its workspaces, documentation and ADRs.",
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

#[derive(Debug, Clone, Copy, Default)]
struct WorkspaceCounts {
    people: usize,
    software_systems: usize,
    elements: usize,
    relationships: usize,
    views: usize,
    documentation_sections: usize,
    decisions: usize,
}

fn workspace_counts(workspace: &LoadedWorkspace) -> WorkspaceCounts {
    let people = workspace
        .model
        .elements
        .values()
        .filter(|element| element.kind == ElementKind::Person)
        .count();
    let software_systems = workspace
        .model
        .elements
        .values()
        .filter(|element| element.kind == ElementKind::SoftwareSystem)
        .count();
    WorkspaceCounts {
        people,
        software_systems,
        elements: workspace.model.elements.len(),
        relationships: workspace.model.relationships.len(),
        views: workspace.views.len(),
        documentation_sections: workspace.sections.len(),
        decisions: workspace.decisions.len(),
    }
}

const WORKSPACE_LOCATION_PREFIX: &str = "workspace:";
const WORKSPACE_ADRS_LOCATION_PREFIX: &str = "workspace-adrs:";
const FOLDER_LOCATION_PREFIX: &str = "folder:";

fn workspace_location_key(key: &str) -> String {
    format!("{WORKSPACE_LOCATION_PREFIX}{key}")
}

fn workspace_adrs_location_key(key: &str) -> String {
    format!("{WORKSPACE_ADRS_LOCATION_PREFIX}{key}")
}

fn folder_location_key(path: &str) -> String {
    format!("{FOLDER_LOCATION_PREFIX}{path}")
}

fn document_location_key(location: &DocumentLocation) -> String {
    match location {
        DocumentLocation::WorkspaceFile(key) => workspace_location_key(key),
        DocumentLocation::WorkspaceAdrs(key) => workspace_adrs_location_key(key),
        DocumentLocation::ProjectFolder(path) => folder_location_key(path),
    }
}

fn document_location_from_key(key: &str) -> Option<DocumentLocation> {
    if let Some(section) = key.strip_prefix(WORKSPACE_ADRS_LOCATION_PREFIX) {
        Some(DocumentLocation::WorkspaceAdrs(section.to_string()))
    } else if let Some(section) = key.strip_prefix(WORKSPACE_LOCATION_PREFIX) {
        Some(DocumentLocation::WorkspaceFile(section.to_string()))
    } else if let Some(folder) = key.strip_prefix(FOLDER_LOCATION_PREFIX) {
        Some(DocumentLocation::ProjectFolder(folder.to_string()))
    } else {
        None
    }
}

fn document_parent(path: &str) -> &str {
    path.rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("")
}

fn document_in_folder(path: &str, folder: &str, include_subfolders: bool) -> bool {
    if include_subfolders {
        folder.is_empty()
            || path
                .strip_prefix(folder)
                .is_some_and(|rest| rest.starts_with('/'))
    } else {
        document_parent(path) == folder
    }
}

fn visited_document_is_selected(
    entry: &VisitedDocument,
    selected_key: Option<&SelectedDocument>,
) -> bool {
    match (selected_key, entry) {
        (
            Some(SelectedDocument::WorkspaceSection(selected)),
            VisitedDocument::Workspace { key, .. },
        ) => selected == key,
        (
            Some(SelectedDocument::WorkspaceAdr(selected)),
            VisitedDocument::WorkspaceAdr { key, .. },
        ) => selected == key,
        (
            Some(SelectedDocument::ProjectDocument(selected)),
            VisitedDocument::Project { path, .. },
        )
        | (Some(SelectedDocument::ProjectAdr(selected)), VisitedDocument::Project { path, .. }) => {
            selected == path
        }
        _ => false,
    }
}

fn nonempty_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn folder_has_direct_markdown(files: &[&project_index::ProjectFile], folder: &str) -> bool {
    files
        .iter()
        .any(|file| document_parent(&file.path) == folder)
}

fn selected_document_file(
    project_dir: Option<&Path>,
    workspace: Option<&LoadedWorkspace>,
    selected: &SelectedDocument,
) -> Option<PathBuf> {
    match selected {
        SelectedDocument::WorkspaceSection(key) => {
            let workspace = workspace?;
            let present = workspace.sections.iter().any(|section| &section.key == key);
            (present && workspace.path.is_file()).then(|| workspace.path.clone())
        }
        SelectedDocument::WorkspaceAdr(key) => {
            let workspace = workspace?;
            let present = workspace
                .decisions
                .iter()
                .any(|decision| &decision.key == key);
            (present && workspace.path.is_file()).then(|| workspace.path.clone())
        }
        SelectedDocument::ProjectDocument(path) | SelectedDocument::ProjectAdr(path) => {
            let path = project_index::key_path(project_dir?, path);
            path.is_file().then_some(path)
        }
    }
}

fn project_document_selection(file: &project_index::ProjectFile) -> SelectedDocument {
    if file.kind == ProjectFileKind::Adr {
        SelectedDocument::ProjectAdr(file.path.clone())
    } else {
        SelectedDocument::ProjectDocument(file.path.clone())
    }
}

fn default_document_selection(
    workspace_label: Option<&str>,
    workspace_sections: &[DocSection],
    workspace_adrs: &[&Decision],
    project_markdown: &[&project_index::ProjectFile],
) -> Option<(SelectedDocument, DocumentLocation)> {
    if let (Some(section), Some(label)) = (workspace_sections.first(), workspace_label) {
        return Some((
            SelectedDocument::WorkspaceSection(section.key.clone()),
            DocumentLocation::WorkspaceFile(label.to_string()),
        ));
    }
    let project_docs: Vec<&project_index::ProjectFile> = project_markdown
        .iter()
        .copied()
        .filter(|file| file.kind == ProjectFileKind::Document)
        .collect();
    if let Some(file) = project_docs
        .iter()
        .find(|file| document_parent(&file.path).is_empty())
    {
        return Some((
            project_document_selection(file),
            DocumentLocation::ProjectFolder(String::new()),
        ));
    }
    if let Some(file) = project_docs.first() {
        return Some((
            project_document_selection(file),
            DocumentLocation::ProjectFolder(document_parent(&file.path).to_string()),
        ));
    }
    if let (Some(adr), Some(label)) = (workspace_adrs.first(), workspace_label) {
        return Some((
            SelectedDocument::WorkspaceAdr(adr.key.clone()),
            DocumentLocation::WorkspaceAdrs(label.to_string()),
        ));
    }
    project_markdown
        .iter()
        .copied()
        .find(|file| file.kind == ProjectFileKind::Adr)
        .map(|file| {
            (
                project_document_selection(file),
                DocumentLocation::ProjectFolder(document_parent(&file.path).to_string()),
            )
        })
}

fn folder_markdown<'a>(
    files: &[&'a project_index::ProjectFile],
    folder: &str,
    include_subfolders: bool,
) -> Vec<&'a project_index::ProjectFile> {
    files
        .iter()
        .copied()
        .filter(|file| document_in_folder(&file.path, folder, include_subfolders))
        .collect()
}

fn workspace_file_tree_nodes(
    project: &Path,
    files: &[PathBuf],
    loaded_workspace: Option<&Path>,
) -> Vec<TreeNode> {
    files
        .iter()
        .map(|file| {
            let label = workspace_file_label(project, file);
            let node = TreeNode::new(workspace_location_key(&label), label.clone());
            if loaded_workspace.is_some_and(|loaded| loaded == file.as_path()) {
                node.child(TreeNode::new(workspace_adrs_location_key(&label), "ADRs"))
            } else {
                node
            }
        })
        .collect()
}

#[derive(Default)]
struct FolderBranch {
    children: BTreeMap<String, FolderBranch>,
}

fn count_folder_labels(
    branch: &FolderBranch,
    path: &str,
    root_label: &str,
    counts: &mut HashMap<String, usize>,
) {
    let label = if path.is_empty() {
        root_label.to_string()
    } else {
        path.rsplit('/').next().unwrap_or(path).to_string()
    };
    *counts.entry(label).or_default() += 1;
    for (name, child) in &branch.children {
        let child_path = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}/{name}")
        };
        count_folder_labels(child, &child_path, root_label, counts);
    }
}

fn folder_display_label(path: &str, root_label: &str, counts: &HashMap<String, usize>) -> String {
    if path.is_empty() {
        return root_label.to_string();
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    if counts.get(name).copied().unwrap_or(0) > 1 {
        format!("{name} — {path}")
    } else {
        name.to_string()
    }
}

fn build_folder_node(
    branch: &FolderBranch,
    path: &str,
    root_label: &str,
    counts: &HashMap<String, usize>,
) -> TreeNode {
    let mut node = TreeNode::new(
        folder_location_key(path),
        folder_display_label(path, root_label, counts),
    );
    for (name, child) in &branch.children {
        let child_path = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}/{name}")
        };
        node = node.child(build_folder_node(child, &child_path, root_label, counts));
    }
    node
}

fn project_folder_tree_nodes(
    project: &Path,
    docs: &[&project_index::ProjectFile],
) -> Vec<TreeNode> {
    let mut root = FolderBranch::default();
    for file in docs {
        let parent = document_parent(&file.path);
        if parent.is_empty() {
            continue;
        }
        let mut branch = &mut root;
        for component in parent.split('/') {
            branch = branch.children.entry(component.to_string()).or_default();
        }
    }
    let root_label = project_directory_name(project);
    let mut counts = HashMap::new();
    count_folder_labels(&root, "", &root_label, &mut counts);
    vec![build_folder_node(&root, "", &root_label, &counts)]
}

fn workspace_file_label(project: &Path, file: &Path) -> String {
    file.strip_prefix(project)
        .unwrap_or(file)
        .to_string_lossy()
        .into_owned()
}

fn workspace_display_name(workspace: &LoadedWorkspace, project: Option<&Path>) -> String {
    let name = workspace.workspace.name.trim();
    if !name.is_empty() {
        return name.to_string();
    }
    workspace
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .or_else(|| project.map(project_directory_name))
        .unwrap_or_else(|| "Repotics".to_string())
}

fn project_directory_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| path.display().to_string())
}

/// Formats the native window title for the project the window displays.
fn window_title(project: Option<&Path>) -> String {
    match project {
        Some(project) => format!("Repotics — {}", project.display()),
        None => "Repotics".to_string(),
    }
}

fn choose_initial_page(
    workspace: &LoadedWorkspace,
    requested: Option<StartupPage>,
    project_has_docs: bool,
    project_has_adrs: bool,
    linear_available: bool,
) -> AppPage {
    let has_docs = !workspace.sections.is_empty() || project_has_docs;
    let has_adrs = !workspace.decisions.is_empty() || project_has_adrs;
    let documents_available = has_docs || has_adrs;
    match requested {
        Some(StartupPage::Dashboard) => AppPage::Dashboard,
        Some(StartupPage::Linear) if linear_available => AppPage::Linear,
        Some(StartupPage::Diagrams) if !workspace.views.is_empty() => AppPage::Diagrams,
        Some(StartupPage::Documentation | StartupPage::Adrs) if documents_available => {
            AppPage::Documentation
        }
        Some(_) if !workspace.views.is_empty() => AppPage::Diagrams,
        _ if !workspace.views.is_empty() => AppPage::Diagrams,
        _ if documents_available => AppPage::Documentation,
        _ => AppPage::Diagrams,
    }
}

fn quick_open_item_parts(item: &QuickOpenItem) -> (String, String, String, Tone) {
    match item {
        QuickOpenItem::File(file) => {
            let name = Path::new(&file.path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&file.path)
                .to_string();
            let (badge, tone) = match file.kind {
                ProjectFileKind::File => ("File", Tone::Neutral),
                ProjectFileKind::Workspace => ("Workspace", Tone::Info),
                ProjectFileKind::Document => ("Document", Tone::Info),
                ProjectFileKind::Adr => ("Project ADR", Tone::Info),
            };
            (name, file.path.clone(), badge.to_string(), tone)
        }
        QuickOpenItem::WorkspaceObject(object) => {
            let (badge, tone) = match object.kind {
                WorkspaceObjectKind::View => ("View", Tone::Info),
                WorkspaceObjectKind::Documentation => ("Documentation", Tone::Info),
                WorkspaceObjectKind::Decision => ("ADR", Tone::Info),
            };
            let description = if object.detail.trim().is_empty() {
                object.workspace_path.clone()
            } else {
                format!("{} · {}", object.detail, object.workspace_path)
            };
            (object.title.clone(), description, badge.to_string(), tone)
        }
    }
}

fn open_file_externally(path: &Path, cx: &mut Context<RepoticsApp>) {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    cx.open_url(&file_url(&path));
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path.to_string_lossy().as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            url.push(*byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

fn is_external_document_link(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")
}

fn external_link_popup_width(viewport_width: Pixels, preferred: Pixels, margin: Pixels) -> Pixels {
    let available = (viewport_width - margin * 2.0).max(px(0.0));
    preferred.min(available)
}

fn external_link_popup_x(
    anchor_x: Pixels,
    viewport_width: Pixels,
    popup_width: Pixels,
    margin: Pixels,
) -> Pixels {
    let max_x = (viewport_width - popup_width - margin).max(margin);
    anchor_x.clamp(margin, max_x)
}

fn image_view_page(
    view: &ResolvedView,
    image: crate::model::ImageContent,
    mermaid: Option<String>,
    cx: &mut Context<RepoticsApp>,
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

impl RepoticsApp {
    fn track_space_pan_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas.is_some()
            && !self.palette_open
            && !self.quick_open_open
            && !self.modal_dialog_open()
            && event.keystroke.key == "space"
            && !event.keystroke.modifiers.modified()
            && !self.space_pan.is_space_held()
        {
            self.space_pan.set_space_held(true);
            cx.notify();
        }
    }

    fn track_space_pan_key_up(
        &mut self,
        event: &KeyUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "space" && self.space_pan.is_space_held() {
            self.space_pan.set_space_held(false);
            cx.notify();
        }
    }

    fn window_frame(
        &self,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        div()
            .id("repotics-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.colors.bg)
            .text_color(theme.colors.fg)
            .font_family(theme.font_family.clone())
            .text_size(theme.text_size(TextSize::Base))
            .track_focus(&self.root_focus)
            .capture_key_down(cx.listener(Self::track_space_pan_key_down))
            .capture_key_up(cx.listener(Self::track_space_pan_key_up))
            .on_action(cx.listener(Self::run_application_command_action))
            .on_action(cx.listener(Self::new_window_action))
            .on_action(cx.listener(Self::open_directory_action))
            .on_action(cx.listener(Self::open_with_editor_action))
            .on_action(cx.listener(Self::find_in_document_action))
            .on_action(cx.listener(Self::open_recent_project_action))
            .on_action(cx.listener(Self::open_recent_workspace_action))
            .on_action(cx.listener(Self::toggle_command_palette_action))
            .on_action(cx.listener(Self::toggle_quick_open_action))
            .on_action(cx.listener(Self::close_tab_action))
            .on_action(cx.listener(Self::next_tab_action))
            .on_action(cx.listener(Self::previous_tab_action))
            .on_action(cx.listener(Self::quit_action))
            .on_action(cx.listener(Self::show_about_action))
            .child(TextSelectionLayer)
            .child(self.menu_bar(window, cx))
            .child(div().flex_1().min_h_0().child(content))
            .when(self.palette_open, |frame| {
                frame.child(self.command_palette_overlay(cx))
            })
            .when(self.quick_open_open, |frame| {
                frame.child(self.quick_open_overlay(cx))
            })
            .when(self.overview_open, |frame| {
                frame.child(self.overview_dialog_overlay(cx))
            })
            .when(self.about_open, |frame| {
                frame.child(self.about_dialog_overlay(cx))
            })
            .when(
                self.linear_configuration_open
                    && self.linear_switch.is_none()
                    && self.linear_dialog.is_none(),
                |frame| frame.child(self.linear_configuration_dialog_overlay(cx)),
            )
            .when(self.linear_switch.is_some(), |frame| {
                frame.child(self.linear_switch_dialog_overlay(cx))
            })
            .when(self.linear_dialog.is_some(), |frame| {
                frame.child(self.linear_issue_dialog_overlay(cx))
            })
            .when(self.external_link_confirmation.is_some(), |frame| {
                frame.child(self.external_link_confirmation_overlay(window, cx))
            })
            .child(ToastViewport::new("toasts", &self.toaster))
            .into_any_element()
    }
}

impl RepoticsApp {
    fn has_linear_tab(&self) -> bool {
        let Some(project) = self.project_dir.as_deref() else {
            return false;
        };
        let Some(connection) = self.linear_connection.as_ref() else {
            return false;
        };
        self.linear_associations
            .associations_for_workspace(project, &connection.workspace_id)
            .next()
            .is_some()
    }

    fn linear_modal_open(&self) -> bool {
        self.linear_configuration_open
            || self.linear_dialog.is_some()
            || self.linear_switch.is_some()
    }

    fn modal_dialog_open(&self) -> bool {
        self.about_open
            || self.overview_open
            || self.linear_modal_open()
            || self.external_link_modal_open()
    }

    fn open_linear_configuration_dialog(&mut self, cx: &mut Context<Self>) {
        if self.linear_configuration_open {
            return;
        }
        self.linear_configuration_open = true;
        if self.linear_connection.is_some() && matches!(self.linear_metadata, LinearLoad::Idle) {
            self.start_linear_metadata_refresh(cx);
        }
        cx.notify();
    }

    fn close_linear_configuration_dialog(&mut self, cx: &mut Context<Self>) {
        self.linear_configuration_open = false;
        cx.notify();
    }

    fn record_linear_issues_fetched(&mut self, project: &Path) {
        let timestamp = linear::credentials::unix_now();
        if let Err(error) = self
            .linear_associations
            .set_last_issues_fetched_at(project, timestamp)
        {
            log::warn!("Could not record Linear issue fetch time: {error:#}");
        }
    }

    fn linear_metadata_loaded(&self) -> Option<&LinearMetadata> {
        match &self.linear_metadata {
            LinearLoad::Loaded(metadata) => Some(metadata),
            _ => None,
        }
    }

    fn linear_board(&self) -> Option<&LinearBoardCacheEntry> {
        let project = self.project_dir.as_deref()?;
        let workspace_id = self.linear_connection.as_ref()?.workspace_id.as_str();
        self.linear_boards.get(project)?.get(workspace_id)
    }

    fn linear_board_for(
        &self,
        project: &Path,
        workspace_id: &str,
    ) -> Option<&LinearBoardCacheEntry> {
        self.linear_boards.get(project)?.get(workspace_id)
    }

    fn linear_board_for_mut(
        &mut self,
        project: &Path,
        workspace_id: &str,
    ) -> Option<&mut LinearBoardCacheEntry> {
        self.linear_boards.get_mut(project)?.get_mut(workspace_id)
    }

    fn ensure_linear_board(
        &mut self,
        project: &Path,
        workspace_id: &str,
    ) -> &mut LinearBoardCacheEntry {
        self.linear_boards
            .entry(project.to_path_buf())
            .or_default()
            .entry(workspace_id.to_string())
            .or_default()
    }

    fn ensure_current_linear_board(&mut self) -> Option<&mut LinearBoardCacheEntry> {
        let project = self.project_dir.clone()?;
        let workspace_id = self.linear_connection.as_ref()?.workspace_id.clone();
        Some(self.ensure_linear_board(&project, &workspace_id))
    }

    fn current_linear_board_mut(&mut self) -> Option<&mut LinearBoardCacheEntry> {
        let project = self.project_dir.clone()?;
        let workspace_id = self.linear_connection.as_ref()?.workspace_id.clone();
        self.linear_board_for_mut(&project, &workspace_id)
    }

    fn cancel_all_linear_board_requests(&mut self) {
        for workspaces in self.linear_boards.values_mut() {
            for entry in workspaces.values_mut() {
                entry.in_flight = None;
            }
        }
    }

    fn remove_linear_board_entry(&mut self, project: &Path, workspace_id: &str) {
        let empty = if let Some(workspaces) = self.linear_boards.get_mut(project) {
            workspaces.remove(workspace_id);
            workspaces.is_empty()
        } else {
            false
        };
        if empty {
            self.linear_boards.remove(project);
        }
    }

    fn linear_associations_for_current(&self) -> Vec<LinearProjectAssociation> {
        let (Some(project), Some(connection)) =
            (self.project_dir.as_deref(), self.linear_connection.as_ref())
        else {
            return Vec::new();
        };
        self.linear_associations
            .associations_for_workspace(project, &connection.workspace_id)
            .cloned()
            .collect()
    }

    fn linear_selected_project_ids(&self) -> Vec<String> {
        let metadata = self.linear_metadata_loaded();
        let mut ids: Vec<String> = self
            .linear_associations_for_current()
            .into_iter()
            .filter(|association| match metadata {
                Some(metadata) => metadata
                    .project(&association.project_id)
                    .is_some_and(|project| project.archived_at.is_none()),
                None => true,
            })
            .map(|association| association.project_id)
            .collect();
        if let Some(filter) = self
            .linear_board()
            .and_then(|entry| entry.project_filter.as_ref())
            && ids.iter().any(|id| id == filter)
        {
            ids = vec![filter.clone()];
        }
        ids
    }

    fn apply_linear_credentials(&mut self, credentials: &LinearCredentials) {
        if let Some(current) = &self.linear_connection
            && current.workspace_id == credentials.workspace_id
            && current.viewer_id == credentials.viewer_id
            && credentials.supersedes(current)
        {
            self.linear_connection = Some(credentials.clone());
        }
    }

    /// Expires the session only when `credentials` belong to the current connection;
    /// a stale background task must not discard newer rotated credentials.
    fn handle_linear_session_expired(
        &mut self,
        credentials: &LinearCredentials,
        message: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_current = self.linear_connection.as_ref().is_some_and(|current| {
            current.workspace_id == credentials.workspace_id
                && current.viewer_id == credentials.viewer_id
                && current.refresh_token == credentials.refresh_token
        });
        if is_current {
            self.expire_linear_session(message, cx);
        }
        is_current
    }

    fn apply_linear_metadata(&mut self, metadata: LinearMetadata) {
        if let Some(workspace_id) = self
            .linear_connection
            .as_ref()
            .map(|connection| connection.workspace_id.clone())
        {
            let projects: Vec<(String, String)> = metadata
                .projects
                .iter()
                .filter(|project| project.archived_at.is_none())
                .map(|project| (project.id.clone(), project.name.clone()))
                .collect();
            if let Err(error) = self
                .linear_associations
                .update_names(&workspace_id, &projects)
            {
                log::warn!("Could not update Linear project names: {error:#}");
            }
        }
        self.linear_metadata = LinearLoad::Loaded(metadata.clone());
        if self
            .linear_dialog
            .as_ref()
            .is_some_and(|dialog| matches!(dialog.mode, LinearDialogMode::CreateLoading))
        {
            let (projects, selected_project, selected_team, selected_state) =
                self.linear_create_defaults(&metadata);
            if let Some(dialog) = self.linear_dialog.as_mut() {
                dialog.mode = LinearDialogMode::Create { projects, metadata };
                dialog.selected_project = selected_project.clone();
                dialog.selected_team = selected_team.clone();
                dialog.selected_state = selected_state.clone();
                dialog.selected_assignee = None;
                dialog.selected_priority = 0;
                dialog.initial = LinearFormSnapshot {
                    title: String::new(),
                    description: String::new(),
                    project: selected_project,
                    team: selected_team,
                    state: selected_state,
                    assignee: None,
                    priority: 0,
                };
            }
        }
    }

    fn expire_linear_session(&mut self, message: Option<String>, cx: &mut Context<Self>) {
        self.linear_epoch.fetch_add(1, Ordering::SeqCst);
        let delete_result = {
            let _guard = self
                .linear_store_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            linear::credentials::delete()
        };
        if let Err(error) = delete_result {
            log::warn!(
                "Could not delete expired Linear credentials: {}",
                error.message()
            );
        }
        self.linear_connection = None;
        self.linear_signing_in = false;
        self.linear_metadata = LinearLoad::Idle;
        self.linear_metadata_generation = self.linear_metadata_generation.wrapping_add(1);
        self.linear_boards.clear();
        self.linear_dialog_generation = self.linear_dialog_generation.wrapping_add(1);
        self.linear_dialog = None;
        self.linear_switch = None;
        if self.page == AppPage::Linear {
            self.page = AppPage::Dashboard;
            self.active_closable_tab = None;
            self.edit_mode = false;
        }
        self.notify(
            message.unwrap_or_else(|| "Linear session expired. Sign in again.".to_string()),
            Severity::Warning,
            cx,
        );
        self.sync_menus(cx);
        cx.notify();
    }

    fn enforce_linear_page_fallback(&mut self, cx: &mut Context<Self>) {
        if self.page == AppPage::Linear && !self.has_linear_tab() {
            self.page = AppPage::Dashboard;
            self.active_closable_tab = None;
            self.edit_mode = false;
            self.linear_dialog_generation = self.linear_dialog_generation.wrapping_add(1);
            self.linear_dialog = None;
            self.sync_menus(cx);
            cx.notify();
        }
    }

    fn start_linear_metadata_refresh(&mut self, cx: &mut Context<Self>) {
        if matches!(self.linear_metadata, LinearLoad::Loading) {
            return;
        }
        let Some(credentials) = self.linear_connection.clone() else {
            return;
        };
        let generation = self.linear_metadata_generation.wrapping_add(1);
        self.linear_metadata_generation = generation;
        self.linear_metadata = LinearLoad::Loading;
        cx.notify();
        let epoch = self.linear_epoch.clone();
        let task_epoch = epoch.clone();
        let store_lock = self.linear_store_lock.clone();
        let refresh_lock = self.linear_refresh_lock.clone();
        let expected = epoch.load(Ordering::SeqCst);
        let task = cx.background_spawn(async move {
            let mut client = LinearClient::new(credentials).with_epoch_guard(
                task_epoch,
                expected,
                store_lock,
                refresh_lock,
            );
            let result = client.fetch_metadata();
            let credentials = client.credentials().clone();
            (result, credentials)
        });
        cx.spawn(async move |this, cx| {
            let (result, credentials) = task.await;
            let _ = this.update(cx, |this, cx| {
                if epoch.load(Ordering::SeqCst) != expected
                    || this.linear_metadata_generation != generation
                {
                    return;
                }
                this.apply_linear_credentials(&credentials);
                match result {
                    Ok(metadata) => this.apply_linear_metadata(metadata),
                    Err(LinearError::Cancelled) => return,
                    Err(LinearError::SessionExpired(message)) => {
                        if this.handle_linear_session_expired(&credentials, Some(message), cx) {
                            return;
                        }
                        this.linear_metadata = LinearLoad::Idle;
                        this.start_linear_metadata_refresh(cx);
                        return;
                    }
                    Err(LinearError::Other(message)) => {
                        this.linear_metadata = LinearLoad::Failed(message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ensure_linear_board_refreshed(&mut self, cx: &mut Context<Self>) {
        let Some(credentials) = self.linear_connection.clone() else {
            return;
        };
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let workspace_id = credentials.workspace_id.clone();
        let should_start = {
            let entry = self.ensure_linear_board(&project, &workspace_id);
            entry.in_flight.is_none()
                && linear_board_auto_refresh_allowed(
                    entry.last_success_at,
                    entry.last_attempt_at,
                    linear::credentials::unix_now(),
                )
        };
        if should_start {
            self.start_linear_board_refresh_for(project, credentials, cx);
        } else {
            cx.notify();
        }
    }

    fn refresh_linear_board_now(&mut self, cx: &mut Context<Self>) {
        let Some(credentials) = self.linear_connection.clone() else {
            return;
        };
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        self.start_linear_board_refresh_for(project, credentials, cx);
    }

    fn invalidate_current_linear_board(&mut self) {
        if let Some(entry) = self.current_linear_board_mut() {
            entry.invalidate_snapshot();
        }
    }

    fn start_linear_board_refresh_for(
        &mut self,
        project: PathBuf,
        credentials: LinearCredentials,
        cx: &mut Context<Self>,
    ) {
        let workspace_id = credentials.workspace_id.clone();
        let associated_ids: Vec<String> = self
            .linear_associations
            .associations_for_workspace(&project, &workspace_id)
            .map(|association| association.project_id.clone())
            .collect();
        if associated_ids.is_empty() {
            self.remove_linear_board_entry(&project, &workspace_id);
            cx.notify();
            return;
        }
        let metadata_snapshot = match &self.linear_metadata {
            LinearLoad::Loaded(metadata) => Some(metadata.clone()),
            _ => None,
        };
        let request_id = self.linear_board_request_seq.wrapping_add(1);
        self.linear_board_request_seq = request_id;
        let (project_filter, mine_id) = {
            let entry = self.ensure_linear_board(&project, &workspace_id);
            entry.begin_refresh(request_id);
            (
                entry.project_filter.clone(),
                entry.mine_only.then(|| credentials.viewer_id.clone()),
            )
        };
        cx.notify();
        let epoch = self.linear_epoch.clone();
        let task_epoch = epoch.clone();
        let store_lock = self.linear_store_lock.clone();
        let refresh_lock = self.linear_refresh_lock.clone();
        let expected = epoch.load(Ordering::SeqCst);
        let task_project = project.clone();
        let task_workspace = workspace_id.clone();
        let task = cx.background_spawn(async move {
            let mut client = LinearClient::new(credentials).with_epoch_guard(
                task_epoch,
                expected,
                store_lock,
                refresh_lock,
            );
            let outcome: Result<(LinearMetadata, Vec<ColumnIssues>), LinearError> = (|| {
                let metadata = match metadata_snapshot {
                    Some(metadata) => metadata,
                    None => client.fetch_metadata()?,
                };
                let mut project_ids: Vec<String> = associated_ids
                    .into_iter()
                    .filter(|id| {
                        metadata
                            .project(id)
                            .is_some_and(|project| project.archived_at.is_none())
                    })
                    .collect();
                if project_ids.is_empty() {
                    return Err(LinearError::Other(
                        "No associated Linear projects are available.".to_string(),
                    ));
                }
                if let Some(filter) = project_filter.as_ref()
                    && !filter.is_empty()
                    && project_ids.iter().any(|id| id == filter)
                {
                    project_ids = vec![filter.clone()];
                }
                let columns = linear::column_specs(&metadata, &project_ids);
                if columns.is_empty() {
                    return Err(LinearError::Other(
                        "The associated Linear projects have no workflow states.".to_string(),
                    ));
                }
                let pages = client.fetch_board(&project_ids, &columns, mine_id.as_deref())?;
                Ok((metadata, pages))
            })(
            );
            let credentials = client.credentials().clone();
            (outcome, credentials)
        });
        cx.spawn(async move |this, cx| {
            let (outcome, credentials) = task.await;
            let _ = this.update(cx, |this, cx| {
                if epoch.load(Ordering::SeqCst) != expected {
                    return;
                }
                let still_current = this
                    .linear_board_for(&task_project, &task_workspace)
                    .is_some_and(|entry| entry.in_flight == Some(request_id));
                if !still_current {
                    return;
                }
                this.apply_linear_credentials(&credentials);
                match outcome {
                    Ok((metadata, pages)) => {
                        this.apply_linear_metadata(metadata);
                        let columns: Vec<LinearColumnState> = pages
                            .into_iter()
                            .map(|page| LinearColumnState {
                                key: page.key.clone(),
                                label: page.key.name,
                                issues: page.issues,
                                has_more: page.has_more,
                                end_cursor: page.end_cursor,
                                loading_more: false,
                                error: None,
                            })
                            .collect();
                        let now = linear::credentials::unix_now();
                        if let Some(entry) =
                            this.linear_board_for_mut(&task_project, &task_workspace)
                        {
                            entry.apply_refresh_success(columns, now);
                        }
                        this.record_linear_issues_fetched(&task_project);
                    }
                    Err(LinearError::Cancelled) => {
                        if let Some(entry) =
                            this.linear_board_for_mut(&task_project, &task_workspace)
                        {
                            entry.cancel_in_flight(request_id);
                        }
                        cx.notify();
                        return;
                    }
                    Err(LinearError::SessionExpired(message)) => {
                        if this.handle_linear_session_expired(&credentials, Some(message), cx) {
                            return;
                        }
                        if let Some(entry) =
                            this.linear_board_for_mut(&task_project, &task_workspace)
                        {
                            entry.cancel_in_flight(request_id);
                        }
                        if let Some(current) = this.linear_connection.clone() {
                            this.start_linear_board_refresh_for(task_project, current, cx);
                        } else {
                            cx.notify();
                        }
                        return;
                    }
                    Err(LinearError::Other(message)) => {
                        let now = linear::credentials::unix_now();
                        let had_snapshot = if let Some(entry) =
                            this.linear_board_for_mut(&task_project, &task_workspace)
                        {
                            entry.apply_refresh_failure(message.clone(), now)
                        } else {
                            false
                        };
                        if had_snapshot {
                            this.notify(
                                format!("Could not refresh Linear issues: {message}"),
                                Severity::Danger,
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_linear_load_more(&mut self, key: StateKey, cx: &mut Context<Self>) {
        let Some(credentials) = self.linear_connection.clone() else {
            return;
        };
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        let workspace_id = credentials.workspace_id.clone();
        let Some((cursor, mine_id, generation)) = self
            .linear_board_for(&project, &workspace_id)
            .and_then(|entry| {
                let column = entry.columns.iter().find(|column| column.key == key)?;
                if column.loading_more {
                    return None;
                }
                let cursor = column.end_cursor.clone()?;
                Some((
                    cursor,
                    entry.mine_only.then(|| credentials.viewer_id.clone()),
                    entry.generation,
                ))
            })
        else {
            return;
        };
        let project_ids = self.linear_selected_project_ids();
        if project_ids.is_empty() {
            return;
        }
        let Some(column) = self
            .linear_board_for_mut(&project, &workspace_id)
            .filter(|entry| entry.generation == generation)
            .and_then(|entry| entry.columns.iter_mut().find(|column| column.key == key))
        else {
            return;
        };
        column.loading_more = true;
        column.error = None;
        cx.notify();
        let epoch = self.linear_epoch.clone();
        let task_epoch = epoch.clone();
        let store_lock = self.linear_store_lock.clone();
        let refresh_lock = self.linear_refresh_lock.clone();
        let expected = epoch.load(Ordering::SeqCst);
        let query = IssueQuery {
            project_ids,
            state_key: key.clone(),
            mine_id,
            after: Some(cursor),
        };
        let task = cx.background_spawn(async move {
            let mut client = LinearClient::new(credentials).with_epoch_guard(
                task_epoch,
                expected,
                store_lock,
                refresh_lock,
            );
            let result = client.fetch_issue_page(query);
            let credentials = client.credentials().clone();
            (result, credentials)
        });
        cx.spawn(async move |this, cx| {
            let (result, credentials) = task.await;
            let _ = this.update(cx, |this, cx| {
                if epoch.load(Ordering::SeqCst) != expected {
                    return;
                }
                let still_current = this
                    .linear_board_for(&project, &workspace_id)
                    .is_some_and(|entry| entry.generation == generation);
                if !still_current {
                    return;
                }
                this.apply_linear_credentials(&credentials);
                if let Err(LinearError::SessionExpired(message)) = &result {
                    if this.handle_linear_session_expired(&credentials, Some(message.clone()), cx) {
                        return;
                    }
                    if let Some(entry) = this
                        .linear_board_for_mut(&project, &workspace_id)
                        .filter(|entry| entry.generation == generation)
                    {
                        entry.set_load_more_error(&key, Some(message.clone()));
                    }
                    cx.notify();
                    return;
                }
                match result {
                    Ok(page) => {
                        let applied = if let Some(entry) = this
                            .linear_board_for_mut(&project, &workspace_id)
                            .filter(|entry| entry.generation == generation)
                        {
                            entry.apply_load_more(&key, page);
                            true
                        } else {
                            false
                        };
                        if applied {
                            this.record_linear_issues_fetched(&project);
                        }
                    }
                    Err(LinearError::Cancelled) => {
                        if let Some(entry) = this
                            .linear_board_for_mut(&project, &workspace_id)
                            .filter(|entry| entry.generation == generation)
                        {
                            entry.set_load_more_error(&key, None);
                        }
                    }
                    Err(LinearError::Other(message)) => {
                        if let Some(entry) = this
                            .linear_board_for_mut(&project, &workspace_id)
                            .filter(|entry| entry.generation == generation)
                        {
                            entry.set_load_more_error(&key, Some(message));
                        }
                    }
                    Err(LinearError::SessionExpired(_)) => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_linear_board_project_filter(&mut self, value: String, cx: &mut Context<Self>) {
        let filter = if value.trim().is_empty() {
            None
        } else {
            Some(value)
        };
        let changed = match self.ensure_current_linear_board() {
            Some(entry) => entry.set_project_filter(filter),
            None => return,
        };
        if !changed {
            return;
        }
        self.refresh_linear_board_now(cx);
        cx.notify();
    }

    fn set_linear_board_mine_only(&mut self, checked: bool, cx: &mut Context<Self>) {
        let changed = match self.ensure_current_linear_board() {
            Some(entry) => entry.set_mine_only(checked),
            None => return,
        };
        if !changed {
            return;
        }
        self.refresh_linear_board_now(cx);
        cx.notify();
    }

    fn start_linear_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.linear_signing_in {
            return;
        }
        self.linear_signing_in = true;
        cx.notify();
        let epoch = self.linear_epoch.clone();
        let expected = epoch.load(Ordering::SeqCst);
        let task = cx.background_spawn(async move { linear::oauth::sign_in() });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                if epoch.load(Ordering::SeqCst) != expected {
                    return;
                }
                this.linear_signing_in = false;
                match outcome {
                    Ok(credentials) => this.received_linear_sign_in(credentials, cx),
                    Err(error) => {
                        this.notify(error.message(), Severity::Danger, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn received_linear_sign_in(&mut self, credentials: LinearCredentials, cx: &mut Context<Self>) {
        let remove_count = self
            .linear_associations
            .count_other_workspaces(&credentials.workspace_id);
        let current_workspace = self.linear_connection.as_ref().map(|connection| {
            (
                connection.workspace_id.clone(),
                connection.workspace_name.clone(),
            )
        });
        let switching = current_workspace
            .as_ref()
            .is_some_and(|(id, _)| id != &credentials.workspace_id);
        if switching || remove_count > 0 {
            self.linear_switch = Some(PendingLinearSwitch {
                credentials,
                remove_count,
                current_workspace: current_workspace.map(|(_, name)| name),
            });
            self.linear_signing_in = false;
            cx.notify();
        } else {
            self.finish_linear_sign_in(credentials, false, cx);
        }
    }

    fn finish_linear_sign_in(
        &mut self,
        credentials: LinearCredentials,
        clear_other_workspaces: bool,
        cx: &mut Context<Self>,
    ) {
        self.linear_switch = None;
        self.linear_signing_in = true;
        cx.notify();
        let target = credentials.clone();
        let epoch = self.linear_epoch.clone();
        let expected = epoch.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        let task_epoch = epoch.clone();
        let store_lock = self.linear_store_lock.clone();
        let task = cx.background_spawn(async move {
            let _guard = store_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if task_epoch.load(Ordering::SeqCst) != expected {
                return Err(LinearError::Cancelled);
            }
            linear::credentials::save(&target)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.linear_signing_in = false;
                if epoch.load(Ordering::SeqCst) != expected {
                    this.revoke_linear_token(&credentials, cx);
                    cx.notify();
                    return;
                }
                match result {
                    Ok(()) => {
                        if clear_other_workspaces {
                            if let Err(error) = this
                                .linear_associations
                                .remove_all_except_workspace(&credentials.workspace_id)
                            {
                                log::warn!(
                                    "Could not clear Linear project associations: {error:#}"
                                );
                            }
                        }
                        let switched_workspace = clear_other_workspaces
                            || this.linear_connection.as_ref().is_some_and(|current| {
                                current.workspace_id != credentials.workspace_id
                            });
                        if switched_workspace {
                            this.linear_boards.clear();
                        } else {
                            this.cancel_all_linear_board_requests();
                        }
                        this.linear_connection = Some(credentials.clone());
                        this.linear_metadata = LinearLoad::Idle;
                        this.linear_metadata_generation =
                            this.linear_metadata_generation.wrapping_add(1);
                        this.linear_dialog_generation =
                            this.linear_dialog_generation.wrapping_add(1);
                        this.linear_dialog = None;
                        this.linear_switch = None;
                        this.notify(
                            format!(
                                "Signed in to Linear workspace {}.",
                                credentials.workspace_name
                            ),
                            Severity::Success,
                            cx,
                        );
                        this.enforce_linear_page_fallback(cx);
                        if this.page == AppPage::Dashboard {
                            this.start_linear_metadata_refresh(cx);
                        } else if this.page == AppPage::Linear {
                            this.ensure_linear_board_refreshed(cx);
                        }
                        this.sync_menus(cx);
                        cx.notify();
                    }
                    Err(error) => {
                        this.revoke_linear_token(&credentials, cx);
                        this.notify(
                            format!("Could not store Linear credentials: {}", error.message()),
                            Severity::Danger,
                            cx,
                        );
                        this.linear_metadata = LinearLoad::Idle;
                        this.linear_metadata_generation =
                            this.linear_metadata_generation.wrapping_add(1);
                        this.cancel_all_linear_board_requests();
                        this.linear_dialog_generation =
                            this.linear_dialog_generation.wrapping_add(1);
                        this.linear_dialog = None;
                        if this.page == AppPage::Dashboard {
                            this.start_linear_metadata_refresh(cx);
                        } else if this.page == AppPage::Linear {
                            this.ensure_linear_board_refreshed(cx);
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn confirm_linear_switch(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.linear_switch.take() else {
            return;
        };
        self.finish_linear_sign_in(pending.credentials, true, cx);
    }

    fn cancel_linear_switch(&mut self, cx: &mut Context<Self>) {
        if let Some(pending) = self.linear_switch.take() {
            self.linear_signing_in = false;
            self.revoke_linear_token(&pending.credentials, cx);
            cx.notify();
        }
    }

    /// Best-effort revocation of a token that was issued but will not be stored.
    fn revoke_linear_token(&self, credentials: &LinearCredentials, cx: &mut Context<Self>) {
        let (token, hint) = if credentials.refresh_token.trim().is_empty() {
            (credentials.access_token.clone(), "access_token")
        } else {
            (credentials.refresh_token.clone(), "refresh_token")
        };
        let task = cx.background_spawn(async move {
            let agent = linear::api::http_agent();
            if let Err(error) = linear::oauth::revoke_token(&agent, &token, hint) {
                log::warn!("Could not revoke Linear token: {}", error.message());
            }
        });
        cx.spawn(async move |_this, _cx| {
            let _ = task.await;
        })
        .detach();
    }

    fn sign_out_linear(&mut self, cx: &mut Context<Self>) {
        let Some(connection) = self.linear_connection.take() else {
            return;
        };
        self.linear_epoch.fetch_add(1, Ordering::SeqCst);
        self.linear_signing_in = false;
        self.linear_metadata = LinearLoad::Idle;
        self.linear_metadata_generation = self.linear_metadata_generation.wrapping_add(1);
        self.linear_boards.clear();
        self.linear_dialog_generation = self.linear_dialog_generation.wrapping_add(1);
        self.linear_dialog = None;
        self.linear_switch = None;
        let delete_result = {
            let _guard = self
                .linear_store_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            linear::credentials::delete()
        };
        if let Err(error) = delete_result {
            self.notify(
                format!("Could not delete Linear credentials: {}", error.message()),
                Severity::Danger,
                cx,
            );
        }
        self.revoke_linear_token(&connection, cx);
        self.notify(
            "Signed out of Linear. Project associations are kept.",
            Severity::Info,
            cx,
        );
        self.enforce_linear_page_fallback(cx);
        self.sync_menus(cx);
        cx.notify();
    }

    fn toggle_linear_association(
        &mut self,
        project_id: String,
        name: String,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        if !checked {
            self.remove_linear_association(project_id, cx);
            return;
        }
        let Some(workspace_id) = self
            .linear_connection
            .as_ref()
            .map(|connection| connection.workspace_id.clone())
        else {
            return;
        };
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        if let Err(error) = self.linear_associations.add(
            &project,
            LinearProjectAssociation {
                workspace_id,
                project_id,
                name,
            },
        ) {
            self.notify(
                format!("Could not save Linear project associations: {error:#}"),
                Severity::Danger,
                cx,
            );
            cx.notify();
            return;
        }
        self.invalidate_current_linear_board();
        if self.page == AppPage::Linear {
            self.refresh_linear_board_now(cx);
        }
        self.sync_menus(cx);
        cx.notify();
    }

    fn remove_linear_association(&mut self, project_id: String, cx: &mut Context<Self>) {
        let Some(project) = self.project_dir.clone() else {
            return;
        };
        if let Err(error) = self.linear_associations.remove(&project, &project_id) {
            self.notify(
                format!("Could not save Linear project associations: {error:#}"),
                Severity::Danger,
                cx,
            );
            cx.notify();
            return;
        }
        if let Some(entry) = self.current_linear_board_mut() {
            if entry.project_filter.as_deref() == Some(project_id.as_str()) {
                entry.project_filter = None;
            }
            entry.invalidate_snapshot();
        }
        self.enforce_linear_page_fallback(cx);
        if self.page == AppPage::Linear {
            self.refresh_linear_board_now(cx);
        }
        self.sync_menus(cx);
        cx.notify();
    }

    fn linear_create_defaults(
        &self,
        metadata: &LinearMetadata,
    ) -> (
        Vec<(String, String)>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) {
        let associations = self.linear_associations_for_current();
        let projects: Vec<(String, String)> = associations
            .into_iter()
            .map(|association| (association.project_id, association.name))
            .collect();
        let selected_project = if projects.len() == 1 {
            Some(projects[0].0.clone())
        } else {
            None
        };
        let selected_team = selected_project.as_deref().and_then(|project_id| {
            let project = metadata.project(project_id)?;
            let teams: Vec<&LinearTeam> = project
                .teams
                .iter()
                .filter_map(|team| metadata.team(&team.id))
                .collect();
            (teams.len() == 1).then(|| teams[0].id.clone())
        });
        let selected_state = selected_team
            .as_deref()
            .and_then(|team_id| metadata.team(team_id))
            .and_then(|team| default_state(&team.states))
            .map(|state| state.id);
        (projects, selected_project, selected_team, selected_state)
    }

    fn open_linear_create_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.linear_connection.is_none() || self.linear_associations_for_current().is_empty() {
            return;
        }
        let metadata = self.linear_metadata_loaded().cloned();
        if metadata.is_none() {
            self.start_linear_metadata_refresh(cx);
        }
        let title_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Issue title")
                .label("Title")
        });
        let description_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .placeholder("Description")
                .label("Description")
                .multi_line(4, 12)
        });
        let subscriptions = vec![
            cx.subscribe(
                &title_input,
                |_this: &mut RepoticsApp,
                 _: Entity<TextInput>,
                 event: &InputEvent,
                 cx: &mut Context<RepoticsApp>| {
                    if *event == InputEvent::Changed {
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &description_input,
                |_this: &mut RepoticsApp,
                 _: Entity<TextInput>,
                 event: &InputEvent,
                 cx: &mut Context<RepoticsApp>| {
                    if *event == InputEvent::Changed {
                        cx.notify();
                    }
                },
            ),
        ];
        let (mode, selected_project, selected_team, selected_state) = match metadata {
            Some(metadata) => {
                let (projects, selected_project, selected_team, selected_state) =
                    self.linear_create_defaults(&metadata);
                (
                    LinearDialogMode::Create { projects, metadata },
                    selected_project,
                    selected_team,
                    selected_state,
                )
            }
            None => (LinearDialogMode::CreateLoading, None, None, None),
        };
        let initial = LinearFormSnapshot {
            title: String::new(),
            description: String::new(),
            project: selected_project.clone(),
            team: selected_team.clone(),
            state: selected_state.clone(),
            assignee: None,
            priority: 0,
        };
        self.linear_dialog_generation = self.linear_dialog_generation.wrapping_add(1);
        self.linear_dialog = Some(LinearIssueDialog {
            mode,
            title_input,
            description_input,
            selected_project,
            selected_team,
            selected_state,
            selected_assignee: None,
            selected_priority: 0,
            initial,
            comments: Vec::new(),
            comments_loading: false,
            comments_error: None,
            comments_generation: 0,
            saving: false,
            confirm_discard: false,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn open_linear_edit_dialog(
        &mut self,
        issue: LinearIssue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let metadata = self.linear_metadata_loaded();
        let team = issue
            .team_id()
            .and_then(|team_id| metadata.and_then(|metadata| metadata.team(team_id)));
        let mut team_states = team
            .map(|team| sorted_states(&team.states))
            .unwrap_or_default();
        if let Some(current) = issue.state()
            && !team_states.iter().any(|state| state.id == current.id)
        {
            team_states.push(current.clone());
            team_states = sorted_states(&team_states);
        }
        let mut team_members = team.map(active_members).unwrap_or_default();
        if let Some(assignee) = issue.assignee.as_ref()
            && !team_members.iter().any(|member| member.id == assignee.id)
        {
            team_members.push(assignee.clone());
        }
        let selected_state = issue.state().map(|state| state.id.clone());
        let selected_assignee = issue.assignee.as_ref().map(|assignee| assignee.id.clone());
        let selected_priority = issue.priority_value();
        let title = issue.title.clone();
        let description = issue.description_text().to_string();
        let title_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .placeholder("Issue title")
                .label("Title");
            input.set_text(title, cx);
            input
        });
        let description_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .placeholder("Description")
                .label("Description")
                .multi_line(4, 12);
            input.set_text(description, cx);
            input
        });
        let subscriptions = vec![
            cx.subscribe(
                &title_input,
                |_this: &mut RepoticsApp,
                 _: Entity<TextInput>,
                 event: &InputEvent,
                 cx: &mut Context<RepoticsApp>| {
                    if *event == InputEvent::Changed {
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &description_input,
                |_this: &mut RepoticsApp,
                 _: Entity<TextInput>,
                 event: &InputEvent,
                 cx: &mut Context<RepoticsApp>| {
                    if *event == InputEvent::Changed {
                        cx.notify();
                    }
                },
            ),
        ];
        let initial = LinearFormSnapshot {
            title: issue.title.clone(),
            description: issue.description_text().to_string(),
            project: None,
            team: None,
            state: selected_state.clone(),
            assignee: selected_assignee.clone(),
            priority: selected_priority,
        };
        let project_name = issue.project.as_ref().map(|project| project.name.clone());
        let team_name = issue
            .team
            .as_ref()
            .map(|team| team.name.clone())
            .unwrap_or_default();
        let issue_id = issue.id.clone();
        self.linear_dialog_generation = self.linear_dialog_generation.wrapping_add(1);
        let dialog_generation = self.linear_dialog_generation;
        let comments_generation = 1;
        self.linear_dialog = Some(LinearIssueDialog {
            mode: LinearDialogMode::Edit {
                issue,
                project_name,
                team_name,
                team_states,
                team_members,
            },
            title_input,
            description_input,
            selected_project: None,
            selected_team: None,
            selected_state,
            selected_assignee,
            selected_priority,
            initial,
            comments: Vec::new(),
            comments_loading: true,
            comments_error: None,
            comments_generation,
            saving: false,
            confirm_discard: false,
            _subscriptions: subscriptions,
        });
        self.start_linear_comments_load(&issue_id, dialog_generation, comments_generation, cx);
        cx.notify();
    }

    fn start_linear_comments_load(
        &mut self,
        issue_id: &str,
        dialog_generation: u64,
        comments_generation: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(credentials) = self.linear_connection.clone() else {
            return;
        };
        let issue_id = issue_id.to_string();
        let epoch = self.linear_epoch.clone();
        let task_epoch = epoch.clone();
        let store_lock = self.linear_store_lock.clone();
        let refresh_lock = self.linear_refresh_lock.clone();
        let expected = epoch.load(Ordering::SeqCst);
        let task = cx.background_spawn(async move {
            let mut client = LinearClient::new(credentials).with_epoch_guard(
                task_epoch,
                expected,
                store_lock,
                refresh_lock,
            );
            let result = client.fetch_comments(&issue_id);
            let credentials = client.credentials().clone();
            (result, credentials)
        });
        cx.spawn(async move |this, cx| {
            let (result, credentials) = task.await;
            let _ = this.update(cx, |this, cx| {
                if epoch.load(Ordering::SeqCst) != expected
                    || this.linear_dialog_generation != dialog_generation
                {
                    return;
                }
                this.apply_linear_credentials(&credentials);
                if let Err(LinearError::SessionExpired(message)) = &result {
                    if this.handle_linear_session_expired(&credentials, Some(message.clone()), cx) {
                        return;
                    }
                    if let Some(dialog) = this.linear_dialog.as_mut()
                        && dialog.comments_generation == comments_generation
                    {
                        dialog.comments_loading = false;
                        dialog.comments_error = Some(message.clone());
                    }
                    cx.notify();
                    return;
                }
                let Some(dialog) = this.linear_dialog.as_mut() else {
                    return;
                };
                if dialog.comments_generation != comments_generation {
                    return;
                }
                dialog.comments_loading = false;
                match result {
                    Ok(comments) => {
                        dialog.comments = comments;
                        dialog.comments_error = None;
                    }
                    Err(LinearError::Cancelled) => return,
                    Err(LinearError::Other(message)) => dialog.comments_error = Some(message),
                    Err(LinearError::SessionExpired(_)) => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn retry_linear_comments(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.linear_dialog.as_mut() else {
            return;
        };
        let LinearDialogMode::Edit { issue, .. } = &dialog.mode else {
            return;
        };
        if dialog.comments_loading {
            return;
        }
        dialog.comments_loading = true;
        dialog.comments_error = None;
        dialog.comments_generation = dialog.comments_generation.wrapping_add(1);
        let issue_id = issue.id.clone();
        let comments_generation = dialog.comments_generation;
        let dialog_generation = self.linear_dialog_generation;
        self.start_linear_comments_load(&issue_id, dialog_generation, comments_generation, cx);
        cx.notify();
    }

    fn linear_dialog_is_dirty(&self, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.linear_dialog.as_ref() else {
            return false;
        };
        let snapshot = LinearFormSnapshot {
            title: dialog.title_input.read(cx).text().to_string(),
            description: dialog.description_input.read(cx).text().to_string(),
            project: dialog.selected_project.clone(),
            team: dialog.selected_team.clone(),
            state: dialog.selected_state.clone(),
            assignee: dialog.selected_assignee.clone(),
            priority: dialog.selected_priority,
        };
        snapshot != dialog.initial
    }

    fn request_close_linear_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.linear_dialog.as_ref() else {
            return;
        };
        if dialog.saving {
            return;
        }
        if self.linear_dialog_is_dirty(cx) {
            if let Some(dialog) = self.linear_dialog.as_mut() {
                dialog.confirm_discard = true;
            }
            cx.notify();
            return;
        }
        self.discard_linear_dialog(cx);
    }

    fn discard_linear_dialog(&mut self, cx: &mut Context<Self>) {
        self.linear_dialog = None;
        self.linear_dialog_generation = self.linear_dialog_generation.wrapping_add(1);
        cx.notify();
    }

    fn keep_editing_linear_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = self.linear_dialog.as_mut() {
            dialog.confirm_discard = false;
        }
        cx.notify();
    }

    fn save_linear_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.linear_dialog.as_ref() else {
            return;
        };
        if dialog.saving {
            return;
        }
        let title = dialog.title_input.read(cx).text().trim().to_string();
        if title.is_empty() {
            self.notify("Give the issue a title.", Severity::Warning, cx);
            cx.notify();
            return;
        }
        let description_text = dialog.description_input.read(cx).text().to_string();
        let description = if description_text.trim().is_empty() {
            None
        } else {
            Some(description_text)
        };
        let Some(state_id) = dialog.selected_state.clone() else {
            self.notify(
                "Choose a workflow state for the issue.",
                Severity::Warning,
                cx,
            );
            cx.notify();
            return;
        };
        let assignee_id = dialog.selected_assignee.clone();
        let priority = dialog.selected_priority;
        let mutation = match &dialog.mode {
            LinearDialogMode::Edit { issue, .. } => LinearMutation::Update {
                issue_id: issue.id.clone(),
                input: IssueUpdateInput {
                    title,
                    description,
                    state_id,
                    assignee_id,
                    priority,
                },
            },
            LinearDialogMode::Create { projects, .. } => {
                let Some(project_id) = dialog.selected_project.clone() else {
                    self.notify(
                        "Choose a Linear project for the issue.",
                        Severity::Warning,
                        cx,
                    );
                    cx.notify();
                    return;
                };
                if !projects.iter().any(|(id, _)| id == &project_id) {
                    self.notify(
                        "The chosen Linear project is no longer associated with this project.",
                        Severity::Warning,
                        cx,
                    );
                    cx.notify();
                    return;
                }
                let Some(team_id) = dialog.selected_team.clone() else {
                    self.notify("Choose a team for the issue.", Severity::Warning, cx);
                    cx.notify();
                    return;
                };
                LinearMutation::Create {
                    input: IssueCreateInput {
                        title,
                        description,
                        project_id,
                        team_id,
                        state_id,
                        assignee_id,
                        priority,
                    },
                }
            }
            LinearDialogMode::CreateLoading => return,
        };
        let Some(credentials) = self.linear_connection.clone() else {
            return;
        };
        let dialog_generation = self.linear_dialog_generation;
        if let Some(dialog) = self.linear_dialog.as_mut() {
            dialog.saving = true;
        }
        cx.notify();
        let epoch = self.linear_epoch.clone();
        let task_epoch = epoch.clone();
        let store_lock = self.linear_store_lock.clone();
        let refresh_lock = self.linear_refresh_lock.clone();
        let expected = epoch.load(Ordering::SeqCst);
        let task = cx.background_spawn(async move {
            let mut client = LinearClient::new(credentials).with_epoch_guard(
                task_epoch,
                expected,
                store_lock,
                refresh_lock,
            );
            let result = match mutation {
                LinearMutation::Create { input } => client.create_issue(input),
                LinearMutation::Update { issue_id, input } => client.update_issue(&issue_id, input),
            };
            let credentials = client.credentials().clone();
            (result, credentials)
        });
        cx.spawn(async move |this, cx| {
            let (result, credentials) = task.await;
            let _ = this.update(cx, |this, cx| {
                if epoch.load(Ordering::SeqCst) != expected
                    || this.linear_dialog_generation != dialog_generation
                {
                    return;
                }
                this.apply_linear_credentials(&credentials);
                if let Err(LinearError::SessionExpired(message)) = &result {
                    if this.handle_linear_session_expired(&credentials, Some(message.clone()), cx) {
                        return;
                    }
                    if let Some(dialog) = this.linear_dialog.as_mut() {
                        dialog.saving = false;
                    }
                    this.notify(
                        format!("Could not save the issue: {}", message),
                        Severity::Danger,
                        cx,
                    );
                    cx.notify();
                    return;
                }
                match result {
                    Ok(_) => {
                        this.linear_dialog = None;
                        this.linear_dialog_generation =
                            this.linear_dialog_generation.wrapping_add(1);
                        this.refresh_linear_board_now(cx);
                        cx.notify();
                    }
                    Err(LinearError::Cancelled) => return,
                    Err(error) => {
                        if let Some(dialog) = this.linear_dialog.as_mut() {
                            dialog.saving = false;
                        }
                        this.notify(
                            format!("Could not save the issue: {}", error.message()),
                            Severity::Danger,
                            cx,
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

struct LinearCardDrag;

struct LinearDragGhost;

impl Render for LinearDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size(px(0.0))
    }
}

impl RepoticsApp {
    fn linear_project_summary_list(&self, names: &[String], cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let sm = cx.theme().text_size(TextSize::Sm);
        let row_height = 26.0;
        let height = names.len().clamp(1, 6) as f32 * row_height + 6.0;
        let rows: Vec<AnyElement> = names
            .iter()
            .map(|name| {
                div()
                    .h(px(row_height))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .text_size(sm)
                            .text_color(colors.fg)
                            .child(name.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        ScrollArea::new("linear-card-project-list")
            .vertical()
            .w_full()
            .h(px(height))
            .child(div().flex().flex_col().children(rows))
            .into_any_element()
    }

    fn dashboard_linear_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let sm = cx.theme().text_size(TextSize::Sm);
        let xs = cx.theme().text_size(TextSize::Xs);
        let md = cx.theme().text_size(TextSize::Md);
        let card_radius = cx.theme().radius(Radius::Lg);
        let Some(project) = self.project_dir.as_deref() else {
            return div().into_any_element();
        };
        let stored_associations: Vec<LinearProjectAssociation> =
            self.linear_associations.associations(project).to_vec();
        let current_associations = self.linear_associations_for_current();
        let last_fetched = self
            .linear_associations
            .last_issues_fetched_at(project)
            .map(|timestamp| {
                linear::format_relative_time(linear::credentials::unix_now(), timestamp)
            })
            .unwrap_or_else(|| "Never fetched".to_string());
        let heading = || {
            div()
                .text_size(md)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.fg)
                .child("Linear")
        };

        if let Some(connection) = self.linear_connection.as_ref() {
            let mut header = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(heading());
            if !current_associations.is_empty() {
                header = header.child(
                    Button::new("linear-card-configure", "Configure")
                        .size(ControlSize::Sm)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.open_linear_configuration_dialog(cx);
                        })),
                );
            }
            let mut card = div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded(card_radius)
                .border_1()
                .border_color(colors.border)
                .bg(colors.surface)
                .child(header)
                .child(
                    div()
                        .text_size(sm)
                        .text_color(colors.fg_muted)
                        .child(format!(
                            "Signed in to {} as {}",
                            connection.workspace_name, connection.viewer_name
                        )),
                );
            if current_associations.is_empty() {
                card = card
                    .child(
                        div()
                            .text_size(sm)
                            .text_color(colors.fg_muted)
                            .child(
                                "No Linear projects are associated with this Project yet. Set up the integration to show the Linear tab.",
                            ),
                    )
                    .child(
                        Button::new("linear-card-setup", "Set up Linear integration")
                            .variant(ButtonVariant::Primary)
                            .size(ControlSize::Sm)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.open_linear_configuration_dialog(cx);
                            })),
                    );
            } else {
                let names: Vec<String> = current_associations
                    .iter()
                    .map(|association| association.name.clone())
                    .collect();
                card = card
                    .child(
                        div()
                            .text_size(xs)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.fg_subtle)
                            .child(format!("Associated Linear projects ({})", names.len())),
                    )
                    .child(self.linear_project_summary_list(&names, cx))
                    .child(
                        div()
                            .text_size(sm)
                            .text_color(colors.fg_muted)
                            .child(format!("Issues last fetched: {last_fetched}")),
                    );
            }
            let notice = match &self.linear_metadata {
                LinearLoad::Loading => Some("Refreshing Linear projects…".to_string()),
                LinearLoad::Failed(error) => {
                    Some(format!("Could not refresh Linear projects: {error}"))
                }
                _ => None,
            };
            if let Some(notice) = notice {
                card = card.child(
                    div()
                        .text_size(xs)
                        .text_color(colors.fg_subtle)
                        .child(notice),
                );
            }
            return card.into_any_element();
        }

        let card = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(card_radius)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .child(heading())
            .child(
                div()
                    .text_size(sm)
                    .text_color(colors.fg_muted)
                    .child("Not signed in to Linear."),
            );
        if stored_associations.is_empty() {
            card.child(
                div()
                    .text_size(sm)
                    .text_color(colors.fg_muted)
                    .child(
                        "Connect a Linear workspace to associate Linear projects with this Project and manage issues from Repotics.",
                    ),
            )
            .child(
                Button::new("linear-card-setup", "Set up Linear integration")
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.open_linear_configuration_dialog(cx);
                    })),
            )
            .into_any_element()
        } else {
            let names: Vec<String> = stored_associations
                .iter()
                .map(|association| association.name.clone())
                .collect();
            card.child(
                div()
                    .text_size(xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg_subtle)
                    .child(format!("Associated Linear projects ({})", names.len())),
            )
            .child(self.linear_project_summary_list(&names, cx))
            .child(
                div()
                    .text_size(sm)
                    .text_color(colors.fg_muted)
                    .child(format!("Issues last fetched: {last_fetched}")),
            )
            .child(
                Button::new("linear-card-reconnect", "Sign in to reconnect")
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.open_linear_configuration_dialog(cx);
                    })),
            )
            .into_any_element()
        }
    }

    fn linear_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(connection) = self.linear_connection.as_ref() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let sm = theme.text_size(TextSize::Sm);
        let md = theme.text_size(TextSize::Md);
        let associations = self.linear_associations_for_current();
        let metadata = self.linear_metadata_loaded();
        let active_associations: Vec<&LinearProjectAssociation> = associations
            .iter()
            .filter(|association| match metadata {
                Some(metadata) => metadata
                    .project(&association.project_id)
                    .is_some_and(|project| project.archived_at.is_none()),
                None => true,
            })
            .collect();
        let board = self.linear_board();
        let columns = board.map(|entry| entry.columns.as_slice()).unwrap_or(&[]);
        let selected_project = board
            .and_then(|entry| entry.project_filter.as_deref())
            .unwrap_or_default()
            .to_string();
        let mine_only = board.is_some_and(|entry| entry.mine_only);
        let loading = board.is_some_and(LinearBoardCacheEntry::loading);
        let has_snapshot = board.is_some_and(LinearBoardCacheEntry::has_snapshot);
        let board_error = board.and_then(|entry| entry.error.as_deref());
        let mut project_choices: Vec<Choice> = vec![Choice::new("", "All associated projects")];
        project_choices.extend(active_associations.iter().map(|association| {
            Choice::new(association.project_id.clone(), association.name.clone())
        }));
        let project_filter = Select::new("linear-board-project-filter", project_choices)
            .selected(selected_project)
            .placeholder("All associated projects")
            .label("Linear project")
            .size(ControlSize::Sm)
            .on_change(cx.listener(|this, value: &SharedString, _window, cx| {
                this.set_linear_board_project_filter(value.to_string(), cx);
            }));
        let mine_filter = Checkbox::new("linear-board-mine-filter", mine_only)
            .label("Assigned to me")
            .on_change(cx.processor(|this, checked: bool, _window, cx| {
                this.set_linear_board_mine_only(checked, cx);
            }));
        let toolbar = div()
            .flex()
            .items_center()
            .gap_3()
            .flex_wrap()
            .child(div().w(px(260.0)).max_w_full().child(project_filter))
            .child(mine_filter)
            .child(
                Button::new(
                    "linear-board-refresh",
                    if loading { "Refreshing…" } else { "Refresh" },
                )
                .size(ControlSize::Sm)
                .disabled(loading)
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.refresh_linear_board_now(cx);
                })),
            )
            .child(
                Button::new("linear-issue-create", "New issue")
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Sm)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_linear_create_dialog(window, cx);
                    })),
            );
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px_6()
            .py_3()
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(md)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.fg)
                            .child(format!("Linear · {}", connection.workspace_name)),
                    )
                    .child(
                        div()
                            .text_size(sm)
                            .text_color(colors.fg_muted)
                            .child("Issues in associated Linear projects"),
                    ),
            )
            .child(toolbar);
        let body = if loading && !has_snapshot {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .text_size(sm)
                .text_color(colors.fg_muted)
                .child("Loading issues…")
                .into_any_element()
        } else if let Some(error) = board_error
            && !has_snapshot
        {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_8()
                .child(
                    ErrorView::new(
                        "linear-board-error",
                        IconName::TriangleAlert,
                        "Could not load Linear issues",
                    )
                    .detail(error.to_string())
                    .action(
                        Button::new("linear-board-retry", "Retry")
                            .variant(ButtonVariant::Primary)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.refresh_linear_board_now(cx);
                            })),
                    ),
                )
                .into_any_element()
        } else if columns.is_empty() {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .p_8()
                .child(
                    EmptyState::new("linear-board-empty", IconName::Inbox, "No issues to show")
                        .body("No issues were found for the selected Linear projects."),
                )
                .into_any_element()
        } else {
            let column_elements: Vec<AnyElement> = columns
                .iter()
                .enumerate()
                .map(|(index, column)| self.linear_column_element(index, column, cx))
                .collect();
            div()
                .id("linear-board-scroll")
                .flex()
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap_3()
                        .h_full()
                        .p_4()
                        .children(column_elements),
                )
                .into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn linear_column_element(
        &self,
        index: usize,
        column: &LinearColumnState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let sm = cx.theme().text_size(TextSize::Sm);
        let xs = cx.theme().text_size(TextSize::Xs);
        let column_radius = cx.theme().radius(Radius::Md);
        let cards: Vec<AnyElement> = column
            .issues
            .iter()
            .map(|issue| self.linear_issue_card(issue.clone(), cx))
            .collect();
        let key = column.key.clone();
        let load_more = if column.loading_more {
            div()
                .text_size(xs)
                .text_color(colors.fg_muted)
                .child("Loading more…")
                .into_any_element()
        } else if column.has_more {
            Button::new(("linear-load-more", index), "Load more")
                .size(ControlSize::Sm)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    this.start_linear_load_more(key.clone(), cx);
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let mut list = div().flex().flex_col().gap_2().p_3().children(cards);
        if column.issues.is_empty() && !column.loading_more {
            list = list.child(
                div()
                    .text_size(xs)
                    .text_color(colors.fg_subtle)
                    .child("No issues"),
            );
        }
        if let Some(error) = &column.error {
            list = list.child(
                div()
                    .text_size(xs)
                    .text_color(colors.danger)
                    .child(error.clone()),
            );
        }
        list = list.child(load_more);
        div()
            .flex_none()
            .w(px(284.0))
            .h_full()
            .max_h_full()
            .flex()
            .flex_col()
            .rounded(column_radius)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface)
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(colors.border)
                    .text_size(sm)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.fg)
                    .child(column.label.clone()),
            )
            .child(
                ScrollArea::new(("linear-column-scroll", index))
                    .vertical()
                    .flex_1()
                    .min_h_0()
                    .child(list),
            )
            .into_any_element()
    }

    fn linear_issue_card(&self, issue: LinearIssue, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let sm = theme.text_size(TextSize::Sm);
        let xs = theme.text_size(TextSize::Xs);
        let priority = issue.priority_value();
        let issue_for_click = issue.clone();
        let view = cx.weak_entity();
        let mut card = div()
            .id(format!("linear-issue-card-{}", issue.id))
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded(theme.radius(Radius::Md))
            .border_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .cursor_pointer()
            .hover(|style| style.border_color(colors.fg_subtle))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_linear_edit_dialog(issue_for_click.clone(), window, cx);
            }))
            .on_drag(LinearCardDrag, move |_: &LinearCardDrag, _, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.notify(
                        "Dragging is not supported on the Linear board. Open the issue to change its state.",
                        Severity::Warning,
                        cx,
                    );
                    cx.notify();
                });
                cx.new(|_| LinearDragGhost)
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(xs)
                            .text_color(colors.fg_muted)
                            .child(issue.identifier.clone()),
                    )
                    .when(priority != 0, |row| {
                        let tone = match priority {
                            1 => Tone::Danger,
                            2 => Tone::Warning,
                            3 => Tone::Info,
                            _ => Tone::Neutral,
                        };
                        row.child(
                            Badge::new(linear::priority_label(priority).to_string()).tone(tone),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(sm)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg)
                    .child(issue.title.clone()),
            );
        if let Some(assignee) = issue.assignee.as_ref() {
            card = card.child(
                div()
                    .text_size(xs)
                    .text_color(colors.fg_muted)
                    .child(assignee.label()),
            );
        }
        card.into_any_element()
    }

    fn linear_switch_dialog_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(pending) = self.linear_switch.as_ref() else {
            return div().into_any_element();
        };
        let count = pending.remove_count;
        let associations = if count == 1 {
            "association"
        } else {
            "associations"
        };
        let message = match (&pending.current_workspace, count) {
            (Some(current), 0) => format!(
                "Signing in to {} will replace the current Linear connection to {current}.",
                pending.credentials.workspace_name
            ),
            (Some(current), count) => format!(
                "Signing in to {} will replace the current Linear connection to {current} and remove {count} Linear project {associations}.",
                pending.credentials.workspace_name
            ),
            (None, count) => format!(
                "Signing in to {} will remove {count} Linear project {associations} that belong to another Linear workspace.",
                pending.credentials.workspace_name
            ),
        };
        let view = cx.weak_entity();
        let close_view = view.clone();
        Dialog::new(
            (
                "linear-switch-dialog",
                self.linear_epoch.load(Ordering::SeqCst),
            ),
            "Switch Linear workspace?",
            move |_window, cx| {
                let _ = close_view.update(cx, |this, cx| this.cancel_linear_switch(cx));
            },
        )
        .child(
            div()
                .text_size(cx.theme().text_size(TextSize::Sm))
                .text_color(cx.theme().colors.fg_muted)
                .child(message),
        )
        .action(move |_close| {
            let cancel_view = view.clone();
            let confirm_view = view.clone();
            div()
                .flex()
                .gap_2()
                .child(Button::new("linear-switch-cancel", "Cancel").on_click(
                    move |_, _window, cx| {
                        let _ = cancel_view.update(cx, |this, cx| {
                            this.cancel_linear_switch(cx);
                        });
                    },
                ))
                .child(
                    Button::new("linear-switch-confirm", "Switch workspace")
                        .variant(ButtonVariant::Primary)
                        .on_click(move |_, _window, cx| {
                            let _ = confirm_view.update(cx, |this, cx| {
                                this.confirm_linear_switch(cx);
                            });
                        }),
                )
                .into_any_element()
        })
        .into_any_element()
    }

    fn linear_configuration_dialog_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors.clone();
        let sm = cx.theme().text_size(TextSize::Sm);
        let xs = cx.theme().text_size(TextSize::Xs);
        let title = if self.has_linear_tab() {
            "Configure Linear integration"
        } else {
            "Set up Linear integration"
        };
        let view = cx.weak_entity();
        let close_view = view.clone();
        let dialog = Dialog::new("linear-configuration-dialog", title, move |_window, cx| {
            let _ = close_view.update(cx, |this, cx| {
                this.close_linear_configuration_dialog(cx);
            });
        });
        let mut body = div().flex().flex_col().gap_4();

        if let Some(connection) = self.linear_connection.as_ref() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(sm)
                                    .text_color(colors.fg)
                                    .child(format!("Signed in to {}", connection.workspace_name)),
                            )
                            .child(
                                div()
                                    .text_size(xs)
                                    .text_color(colors.fg_muted)
                                    .child(format!("Signed in as {}", connection.viewer_name)),
                            ),
                    )
                    .child(
                        Button::new("linear-config-sign-out", "Sign out")
                            .size(ControlSize::Sm)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.sign_out_linear(cx);
                            })),
                    ),
            );
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .text_size(xs)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.fg_subtle)
                            .child("Linear projects"),
                    )
                    .child(
                        Button::new("linear-config-refresh", "Refresh")
                            .size(ControlSize::Sm)
                            .disabled(matches!(self.linear_metadata, LinearLoad::Loading))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.start_linear_metadata_refresh(cx);
                            })),
                    ),
            );
            match &self.linear_metadata {
                LinearLoad::Idle | LinearLoad::Loading => {
                    body = body.child(
                        div()
                            .text_size(sm)
                            .text_color(colors.fg_muted)
                            .child("Loading Linear projects…"),
                    );
                }
                LinearLoad::Failed(error) => {
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(sm)
                                    .text_color(colors.danger)
                                    .child(format!("Could not load Linear projects: {error}")),
                            )
                            .child(
                                Button::new("linear-config-retry", "Retry")
                                    .size(ControlSize::Sm)
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.start_linear_metadata_refresh(cx);
                                    })),
                            ),
                    );
                }
                LinearLoad::Loaded(metadata) => {
                    let associations = self.linear_associations_for_current();
                    let mut projects: Vec<&LinearProject> = metadata
                        .projects
                        .iter()
                        .filter(|project| project.archived_at.is_none())
                        .collect();
                    projects.sort_by(|left, right| {
                        left.name
                            .to_ascii_lowercase()
                            .cmp(&right.name.to_ascii_lowercase())
                    });
                    if projects.is_empty() {
                        body = body.child(
                            div()
                                .text_size(sm)
                                .text_color(colors.fg_muted)
                                .child("No active Linear projects in this workspace."),
                        );
                    } else {
                        let rows: Vec<AnyElement> = projects
                            .iter()
                            .map(|project| {
                                let checked = associations
                                    .iter()
                                    .any(|association| association.project_id == project.id);
                                let project_id = project.id.clone();
                                let project_name = project.name.clone();
                                Checkbox::new(format!("linear-project-{}", project.id), checked)
                                    .label(project.name.clone())
                                    .on_change(cx.processor(
                                        move |this, checked: bool, _window, cx| {
                                            this.toggle_linear_association(
                                                project_id.clone(),
                                                project_name.clone(),
                                                checked,
                                                cx,
                                            );
                                        },
                                    ))
                                    .into_any_element()
                            })
                            .collect();
                        let picker_height = projects.len().clamp(1, 10) as f32 * 32.0 + 8.0;
                        body = body.child(
                            ScrollArea::new("linear-config-project-list")
                                .vertical()
                                .w_full()
                                .h(px(picker_height))
                                .child(div().flex().flex_col().gap_1().children(rows)),
                        );
                    }
                    let stale: Vec<&LinearProjectAssociation> = associations
                        .iter()
                        .filter(|association| {
                            metadata.projects.iter().all(|project| {
                                project.id != association.project_id
                                    || project.archived_at.is_some()
                            })
                        })
                        .collect();
                    if !stale.is_empty() {
                        let row_count = stale.len();
                        let rows: Vec<AnyElement> = stale
                            .into_iter()
                            .enumerate()
                            .map(|(index, association)| {
                                let project_id = association.project_id.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(sm)
                                                    .text_color(colors.fg)
                                                    .child(association.name.clone()),
                                            )
                                            .child(Badge::new("Unavailable").tone(Tone::Neutral)),
                                    )
                                    .child(
                                        Button::new(
                                            ("linear-config-remove-unavailable", index),
                                            "Remove",
                                        )
                                        .size(ControlSize::Sm)
                                        .on_click(
                                            cx.listener(move |this, _, _window, cx| {
                                                this.remove_linear_association(
                                                    project_id.clone(),
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                                    .into_any_element()
                            })
                            .collect();
                        let list_height = row_count.clamp(1, 6) as f32 * 32.0 + 8.0;
                        body = body.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(xs)
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.fg_subtle)
                                        .child("Unavailable projects"),
                                )
                                .child(
                                    ScrollArea::new("linear-config-unavailable-list")
                                        .vertical()
                                        .w_full()
                                        .h(px(list_height))
                                        .child(div().flex().flex_col().gap_1().children(rows)),
                                ),
                        );
                    }
                }
            }
        } else {
            body = body.child(
                div()
                    .text_size(sm)
                    .text_color(colors.fg_muted)
                    .child(
                        "Sign in to a Linear workspace to associate Linear projects with this Project and open the Linear tab.",
                    ),
            );
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .text_size(xs)
                            .text_color(colors.fg_subtle)
                            .child("Not signed in to Linear."),
                    )
                    .child(
                        Button::new(
                            "linear-config-sign-in",
                            if self.linear_signing_in {
                                "Waiting for browser…"
                            } else {
                                "Sign in to Linear"
                            },
                        )
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Sm)
                        .loading(self.linear_signing_in)
                        .disabled(self.linear_signing_in)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.start_linear_sign_in(cx);
                        })),
                    ),
            );
            let stored: Vec<LinearProjectAssociation> = self
                .project_dir
                .as_deref()
                .map(|project| self.linear_associations.associations(project).to_vec())
                .unwrap_or_default();
            if !stored.is_empty() {
                let row_count = stored.len();
                let rows: Vec<AnyElement> = stored
                    .iter()
                    .enumerate()
                    .map(|(index, association)| {
                        let project_id = association.project_id.clone();
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(sm)
                                            .text_color(colors.fg)
                                            .child(association.name.clone()),
                                    )
                                    .child(Badge::new("Unavailable").tone(Tone::Neutral)),
                            )
                            .child(
                                Button::new(("linear-config-remove-signed-out", index), "Remove")
                                    .size(ControlSize::Sm)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.remove_linear_association(project_id.clone(), cx);
                                    })),
                            )
                            .into_any_element()
                    })
                    .collect();
                let list_height = row_count.clamp(1, 6) as f32 * 32.0 + 8.0;
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(xs)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.fg_subtle)
                                .child("Unavailable projects"),
                        )
                        .child(
                            ScrollArea::new("linear-config-unavailable-list")
                                .vertical()
                                .w_full()
                                .h(px(list_height))
                                .child(div().flex().flex_col().gap_1().children(rows)),
                        ),
                );
            }
        }

        dialog
            .child(body)
            .action(|close| {
                Button::new("linear-config-close", "Close")
                    .variant(ButtonVariant::Primary)
                    .on_click(move |_, window, cx| close(window, cx))
            })
            .into_any_element()
    }

    fn linear_issue_dialog_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(dialog) = self.linear_dialog.as_ref() else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors.clone();
        let sm = cx.theme().text_size(TextSize::Sm);
        let view = cx.weak_entity();
        if dialog.confirm_discard {
            let keep_view = view.clone();
            let close_keep_view = keep_view.clone();
            let discard_view = view.clone();
            return Dialog::new(
                ("linear-issue-discard", self.linear_dialog_generation),
                "Discard changes?",
                move |_window, cx| {
                    let _ =
                        close_keep_view.update(cx, |this, cx| this.keep_editing_linear_dialog(cx));
                },
            )
            .child(
                div()
                    .text_size(sm)
                    .text_color(colors.fg_muted)
                    .child("Your edits to this issue have not been saved."),
            )
            .action(move |_close| {
                let keep_view = keep_view.clone();
                let discard_view = discard_view.clone();
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("linear-keep-editing", "Keep editing").on_click(
                        move |_, _window, cx| {
                            let _ = keep_view.update(cx, |this, cx| {
                                this.keep_editing_linear_dialog(cx);
                            });
                        },
                    ))
                    .child(
                        Button::new("linear-discard-changes", "Discard")
                            .variant(ButtonVariant::Danger)
                            .on_click(move |_, _window, cx| {
                                let _ = discard_view.update(cx, |this, cx| {
                                    this.discard_linear_dialog(cx);
                                });
                            }),
                    )
                    .into_any_element()
            })
            .into_any_element();
        }
        let (title, detail, submit_label) = match &dialog.mode {
            LinearDialogMode::Edit {
                issue,
                project_name,
                team_name,
                ..
            } => {
                let mut detail = Vec::new();
                if let Some(project) = project_name {
                    detail.push(project.clone());
                }
                if !team_name.trim().is_empty() {
                    detail.push(team_name.clone());
                }
                (
                    issue.identifier.clone(),
                    if detail.is_empty() {
                        "Edit issue".to_string()
                    } else {
                        detail.join(" · ")
                    },
                    "Save",
                )
            }
            LinearDialogMode::Create { .. } | LinearDialogMode::CreateLoading => (
                "New issue".to_string(),
                "Create in an associated Linear project".to_string(),
                "Create",
            ),
        };
        let title_text = dialog.title_input.read(cx).text().to_string();
        let can_submit = !dialog.saving
            && !title_text.trim().is_empty()
            && dialog.selected_state.is_some()
            && match &dialog.mode {
                LinearDialogMode::Edit { .. } => true,
                LinearDialogMode::Create { .. } => {
                    dialog.selected_project.is_some() && dialog.selected_team.is_some()
                }
                LinearDialogMode::CreateLoading => false,
            };
        let saving = dialog.saving;
        let create_metadata_failed = matches!(dialog.mode, LinearDialogMode::CreateLoading)
            && matches!(self.linear_metadata, LinearLoad::Failed(_));
        let form = self.linear_issue_form_body(dialog, cx);
        let close_view = view.clone();
        let action_view = view.clone();
        Dialog::new(
            ("linear-issue-dialog", self.linear_dialog_generation),
            title,
            move |_window, cx| {
                let _ = close_view.update(cx, |this, cx| this.request_close_linear_dialog(cx));
            },
        )
        .detail(detail)
        .child(form)
        .action(move |_close| {
            let cancel_view = action_view.clone();
            let cancel_button = Button::new("linear-issue-cancel", "Cancel")
                .disabled(saving)
                .on_click(move |_, _window, cx| {
                    let _ = cancel_view.update(cx, |this, cx| {
                        this.request_close_linear_dialog(cx);
                    });
                });
            if create_metadata_failed {
                let retry_view = action_view;
                div()
                    .flex()
                    .gap_2()
                    .child(cancel_button)
                    .child(
                        Button::new("linear-create-retry", "Retry")
                            .variant(ButtonVariant::Primary)
                            .on_click(move |_, _window, cx| {
                                let _ = retry_view.update(cx, |this, cx| {
                                    this.start_linear_metadata_refresh(cx);
                                });
                            }),
                    )
                    .into_any_element()
            } else {
                let submit_view = action_view;
                div()
                    .flex()
                    .gap_2()
                    .child(cancel_button)
                    .child(
                        Button::new("linear-issue-submit", submit_label)
                            .variant(ButtonVariant::Primary)
                            .disabled(!can_submit)
                            .loading(saving)
                            .on_click(move |_, _window, cx| {
                                let _ = submit_view.update(cx, |this, cx| {
                                    this.save_linear_dialog(cx);
                                });
                            }),
                    )
                    .into_any_element()
            }
        })
        .into_any_element()
    }

    fn linear_issue_form_body(
        &self,
        dialog: &LinearIssueDialog,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let colors = theme.colors.clone();
        let sm = theme.text_size(TextSize::Sm);
        let xs = theme.text_size(TextSize::Xs);
        if matches!(dialog.mode, LinearDialogMode::CreateLoading) {
            let (message, color) = match &self.linear_metadata {
                LinearLoad::Failed(error) => (
                    format!("Could not load Linear workspace: {error}"),
                    colors.danger,
                ),
                _ => ("Loading Linear workspace…".to_string(), colors.fg_muted),
            };
            return div()
                .text_size(sm)
                .text_color(color)
                .child(message)
                .into_any_element();
        }
        let mut body = div().flex().flex_col().gap_4();
        let title = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg_subtle)
                    .child("Title"),
            )
            .child(Input::new(&dialog.title_input));
        let description = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg_subtle)
                    .child("Description"),
            )
            .child(Input::new(&dialog.description_input));
        body = body.child(title).child(description);

        let mut fields = div().flex().flex_wrap().gap_3();
        match &dialog.mode {
            LinearDialogMode::Edit {
                team_states,
                team_members,
                ..
            } => {
                let state_choices: Vec<Choice> = team_states
                    .iter()
                    .map(|state| Choice::new(state.id.clone(), state.name.clone()))
                    .collect();
                let mut state_select = Select::new("linear-issue-state", state_choices)
                    .label("State")
                    .size(ControlSize::Sm);
                if let Some(selected) = dialog.selected_state.clone() {
                    state_select = state_select.selected(selected);
                }
                state_select = state_select.on_change(cx.listener(
                    |this, value: &SharedString, _window, cx| {
                        if let Some(dialog) = this.linear_dialog.as_mut() {
                            dialog.selected_state = if value.is_empty() {
                                None
                            } else {
                                Some(value.to_string())
                            };
                        }
                        cx.notify();
                    },
                ));
                fields = fields.child(
                    div()
                        .w(px(170.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(xs)
                                .text_color(colors.fg_subtle)
                                .child("State"),
                        )
                        .child(state_select),
                );
                let mut assignee_choices = vec![Choice::new("", "Unassigned")];
                assignee_choices.extend(
                    team_members
                        .iter()
                        .map(|member| Choice::new(member.id.clone(), member.label())),
                );
                let assignee_select = Select::new("linear-issue-assignee", assignee_choices)
                    .label("Assignee")
                    .size(ControlSize::Sm)
                    .selected(dialog.selected_assignee.clone().unwrap_or_default())
                    .on_change(cx.listener(|this, value: &SharedString, _window, cx| {
                        if let Some(dialog) = this.linear_dialog.as_mut() {
                            dialog.selected_assignee = if value.is_empty() {
                                None
                            } else {
                                Some(value.to_string())
                            };
                        }
                        cx.notify();
                    }));
                fields = fields.child(
                    div()
                        .w(px(190.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(xs)
                                .text_color(colors.fg_subtle)
                                .child("Assignee"),
                        )
                        .child(assignee_select),
                );
            }
            LinearDialogMode::CreateLoading => {}
            LinearDialogMode::Create { projects, metadata } => {
                let project_choices: Vec<Choice> = projects
                    .iter()
                    .map(|(id, name)| Choice::new(id.clone(), name.clone()))
                    .collect();
                let mut project_select = Select::new("linear-create-project", project_choices)
                    .placeholder("Select Linear project")
                    .label("Linear project")
                    .size(ControlSize::Sm);
                if let Some(selected) = dialog.selected_project.clone() {
                    project_select = project_select.selected(selected);
                }
                let project_metadata = metadata.clone();
                project_select = project_select.on_change(cx.listener(
                    move |this, value: &SharedString, _window, cx| {
                        if let Some(dialog) = this.linear_dialog.as_mut() {
                            dialog.selected_project = if value.is_empty() {
                                None
                            } else {
                                Some(value.to_string())
                            };
                            let team_id = dialog
                                .selected_project
                                .as_deref()
                                .and_then(|project_id| project_metadata.project(project_id))
                                .and_then(|project| {
                                    let teams: Vec<&LinearTeam> = project
                                        .teams
                                        .iter()
                                        .filter_map(|team| project_metadata.team(&team.id))
                                        .collect();
                                    (teams.len() == 1).then(|| teams[0].id.clone())
                                });
                            dialog.selected_team = team_id;
                            let states = dialog
                                .selected_team
                                .as_deref()
                                .and_then(|team_id| project_metadata.team(team_id))
                                .map(|team| sorted_states(&team.states))
                                .unwrap_or_default();
                            dialog.selected_state = default_state(&states).map(|state| state.id);
                            dialog.selected_assignee = None;
                        }
                        cx.notify();
                    },
                ));
                fields = fields.child(
                    div()
                        .w(px(220.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(xs)
                                .text_color(colors.fg_subtle)
                                .child("Linear project"),
                        )
                        .child(project_select),
                );
                let team_choices: Vec<Choice> = dialog
                    .selected_project
                    .as_deref()
                    .and_then(|project_id| metadata.project(project_id))
                    .map(|project| {
                        project
                            .teams
                            .iter()
                            .map(|team| Choice::new(team.id.clone(), team.name.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut team_select = Select::new("linear-create-team", team_choices)
                    .placeholder("Select team")
                    .label("Team")
                    .size(ControlSize::Sm);
                if let Some(selected) = dialog.selected_team.clone() {
                    team_select = team_select.selected(selected);
                }
                let team_metadata = metadata.clone();
                team_select = team_select.on_change(cx.listener(
                    move |this, value: &SharedString, _window, cx| {
                        if let Some(dialog) = this.linear_dialog.as_mut() {
                            dialog.selected_team = if value.is_empty() {
                                None
                            } else {
                                Some(value.to_string())
                            };
                            let states = dialog
                                .selected_team
                                .as_deref()
                                .and_then(|team_id| team_metadata.team(team_id))
                                .map(|team| sorted_states(&team.states))
                                .unwrap_or_default();
                            dialog.selected_state = default_state(&states).map(|state| state.id);
                            dialog.selected_assignee = None;
                        }
                        cx.notify();
                    },
                ));
                fields = fields.child(
                    div()
                        .w(px(190.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(xs)
                                .text_color(colors.fg_subtle)
                                .child("Team"),
                        )
                        .child(team_select),
                );
                let selected_team = dialog
                    .selected_team
                    .as_deref()
                    .and_then(|team_id| metadata.team(team_id));
                let states = selected_team
                    .map(|team| sorted_states(&team.states))
                    .unwrap_or_default();
                let state_choices: Vec<Choice> = states
                    .iter()
                    .map(|state| Choice::new(state.id.clone(), state.name.clone()))
                    .collect();
                let mut state_select = Select::new("linear-create-state", state_choices)
                    .placeholder("Select state")
                    .label("State")
                    .size(ControlSize::Sm);
                if let Some(selected) = dialog.selected_state.clone() {
                    state_select = state_select.selected(selected);
                }
                state_select = state_select.on_change(cx.listener(
                    |this, value: &SharedString, _window, cx| {
                        if let Some(dialog) = this.linear_dialog.as_mut() {
                            dialog.selected_state = if value.is_empty() {
                                None
                            } else {
                                Some(value.to_string())
                            };
                        }
                        cx.notify();
                    },
                ));
                fields = fields.child(
                    div()
                        .w(px(170.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(xs)
                                .text_color(colors.fg_subtle)
                                .child("State"),
                        )
                        .child(state_select),
                );
                let members = selected_team.map(active_members).unwrap_or_default();
                let mut assignee_choices = vec![Choice::new("", "Unassigned")];
                assignee_choices.extend(
                    members
                        .iter()
                        .map(|member| Choice::new(member.id.clone(), member.label())),
                );
                let assignee_select = Select::new("linear-create-assignee", assignee_choices)
                    .label("Assignee")
                    .size(ControlSize::Sm)
                    .selected(dialog.selected_assignee.clone().unwrap_or_default())
                    .on_change(cx.listener(|this, value: &SharedString, _window, cx| {
                        if let Some(dialog) = this.linear_dialog.as_mut() {
                            dialog.selected_assignee = if value.is_empty() {
                                None
                            } else {
                                Some(value.to_string())
                            };
                        }
                        cx.notify();
                    }));
                fields = fields.child(
                    div()
                        .w(px(190.0))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(xs)
                                .text_color(colors.fg_subtle)
                                .child("Assignee"),
                        )
                        .child(assignee_select),
                );
            }
        }
        let priority_choices: Vec<Choice> = priority_choices()
            .into_iter()
            .map(|(value, label)| Choice::new(value, label))
            .collect();
        let priority_select = Select::new("linear-issue-priority", priority_choices)
            .label("Priority")
            .size(ControlSize::Sm)
            .selected(dialog.selected_priority.to_string())
            .on_change(cx.listener(|this, value: &SharedString, _window, cx| {
                if let Some(dialog) = this.linear_dialog.as_mut() {
                    dialog.selected_priority = value.parse::<i32>().unwrap_or(0);
                }
                cx.notify();
            }));
        fields = fields.child(
            div()
                .w(px(170.0))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(xs)
                        .text_color(colors.fg_subtle)
                        .child("Priority"),
                )
                .child(priority_select),
        );
        body = body.child(fields);

        if matches!(dialog.mode, LinearDialogMode::Edit { .. }) {
            let mut comments_section = div().flex().flex_col().gap_2().child(
                div()
                    .text_size(xs)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg_subtle)
                    .child("Comments"),
            );
            if dialog.comments_loading {
                comments_section = comments_section.child(
                    div()
                        .text_size(sm)
                        .text_color(colors.fg_muted)
                        .child("Loading comments…"),
                );
            } else if let Some(error) = dialog.comments_error.as_ref() {
                let view = cx.weak_entity();
                comments_section = comments_section.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .min_w_0()
                                .text_size(sm)
                                .text_color(colors.danger)
                                .child(format!("Could not load comments: {error}")),
                        )
                        .child(
                            Button::new("linear-comments-retry", "Retry")
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let _ = view.update(cx, |this, cx| {
                                        this.retry_linear_comments(cx);
                                    });
                                }),
                        ),
                );
            } else if dialog.comments.is_empty() {
                comments_section = comments_section.child(
                    div()
                        .text_size(sm)
                        .text_color(colors.fg_muted)
                        .child("No comments."),
                );
            } else {
                let rows: Vec<AnyElement> = dialog
                    .comments
                    .iter()
                    .map(|comment| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_3()
                            .rounded(theme.radius(Radius::Md))
                            .bg(colors.sunken)
                            .child(
                                div()
                                    .text_size(xs)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors.fg)
                                    .child(
                                        comment
                                            .user
                                            .as_ref()
                                            .map(LinearUser::label)
                                            .unwrap_or_else(|| "Unknown user".to_string()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(sm)
                                    .text_color(colors.fg_muted)
                                    .child(comment.body.clone()),
                            )
                            .into_any_element()
                    })
                    .collect();
                comments_section =
                    comments_section.child(div().flex().flex_col().gap_2().children(rows));
            }
            body = body.child(comments_section);
        }
        body.into_any_element()
    }
}

impl Render for RepoticsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.cleanup_hidden_find_focus(window, cx);
        self.reconcile_external_link_confirmation(window, cx);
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
            return self.window_frame(content, window, cx);
        }
        if self.project_dir.is_none() {
            let body = self.wizard_page(cx);
            return self.window_frame(body, window, cx);
        }
        self.reveal_active_header_tab();
        let body = if let Some(error) = &self.load_error
            && !matches!(self.page, AppPage::Dashboard | AppPage::Linear)
        {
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
                AppPage::Documentation => self.docs_page(window, cx),
                AppPage::Linear => self.linear_page(cx),
                AppPage::ClosableTab => self.closable_tab_page(window, cx),
            }
        };

        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.header(cx))
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element();
        self.window_frame(content, window, cx)
    }
}

fn step_header_tab_index(current: usize, count: usize, forward: bool) -> Option<usize> {
    if count < 2 || current >= count {
        return None;
    }
    Some(if forward {
        (current + 1) % count
    } else if current == 0 {
        count - 1
    } else {
        current - 1
    })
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
            title: Some(window_title(None).into()),

            ..TitlebarOptions::default()
        }),
        window_min_size: Some(Size::new(px(960.0), px(620.0))),
        ..WindowOptions::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_fragments_match_slugs_and_duplicates() {
        let headings = vec![
            document_view::DocHeading {
                label: "Second section".into(),
                depth: 1,
                source: 10..25,
            },
            document_view::DocHeading {
                label: "Second section".into(),
                depth: 1,
                source: 30..45,
            },
            document_view::DocHeading {
                label: "API & Data".into(),
                depth: 1,
                source: 50..60,
            },
        ];
        assert_eq!(
            document_view::heading_source_for_fragment(&headings, "second-section"),
            Some(10..25)
        );
        assert_eq!(
            document_view::heading_source_for_fragment(&headings, "second-section-1"),
            Some(30..45)
        );
        assert_eq!(
            document_view::heading_source_for_fragment(&headings, "api-data"),
            Some(50..60)
        );
        assert_eq!(
            document_view::heading_source_for_fragment(&headings, "missing"),
            None
        );
    }

    #[test]
    fn files_open_with_an_encoded_file_url() {
        assert_eq!(
            file_url(Path::new("/tmp/guide one.md")),
            "file:///tmp/guide%20one.md"
        );
    }

    fn project_file(path: &str) -> project_index::ProjectFile {
        project_index::ProjectFile {
            path: path.to_string(),
            kind: ProjectFileKind::Document,
            title: path.to_string(),
            adr_number: None,
            fingerprint: Fingerprint::default(),
        }
    }

    fn project_adr(path: &str, title: &str, number: &str) -> project_index::ProjectFile {
        project_index::ProjectFile {
            path: path.to_string(),
            kind: ProjectFileKind::Adr,
            title: title.to_string(),
            adr_number: Some(number.to_string()),
            fingerprint: Fingerprint::default(),
        }
    }

    fn doc_section(key: &str, title: &str, scope: &str) -> DocSection {
        DocSection {
            key: key.to_string(),
            scope_key: "scope".to_string(),
            scope_label: scope.to_string(),
            title: title.to_string(),
            filename: format!("{key}.md"),
            order: 0,
            content: String::new(),
            status: None,
            date: None,
        }
    }

    fn decision(key: &str, scope: &str, title: &str) -> Decision {
        Decision {
            key: key.to_string(),
            scope_key: format!("scope:{scope}"),
            scope_label: scope.to_string(),
            number: key.to_string(),
            title: title.to_string(),
            date: String::new(),
            status: String::new(),
            content: String::new(),
            links: Vec::new(),
        }
    }

    fn paths(files: Vec<&project_index::ProjectFile>) -> Vec<&str> {
        files.into_iter().map(|file| file.path.as_str()).collect()
    }

    #[test]
    fn folder_helpers_separate_direct_and_descendant_documents() {
        let files = [
            project_file("README.md"),
            project_file("docs/api/nested/inner.md"),
            project_file("docs/guide.md"),
        ];
        let docs: Vec<&project_index::ProjectFile> = files.iter().collect();

        assert!(folder_has_direct_markdown(&docs, ""));
        assert!(!folder_has_direct_markdown(&docs, "docs/api"));
        assert!(folder_has_direct_markdown(&docs, "docs"));
        assert!(folder_has_direct_markdown(&docs, "docs/api/nested"));

        assert_eq!(paths(folder_markdown(&docs, "", false)), ["README.md"]);
        assert_eq!(
            paths(folder_markdown(&docs, "", true)),
            ["README.md", "docs/api/nested/inner.md", "docs/guide.md"]
        );
        assert_eq!(
            paths(folder_markdown(&docs, "docs", false)),
            ["docs/guide.md"]
        );
        assert_eq!(
            paths(folder_markdown(&docs, "docs", true)),
            ["docs/api/nested/inner.md", "docs/guide.md"]
        );
        assert!(!document_in_folder(
            "docs/api/nested/inner.md",
            "docs",
            false
        ));
        assert!(document_in_folder("docs/api/nested/inner.md", "docs", true));
        assert!(document_in_folder("docs/guide.md", "docs", false));
    }

    #[test]
    fn default_selection_prefers_sections_then_project_docs_then_adrs() {
        let section = doc_section("workspace:section:0", "Overview", "Workspace");
        let nested = project_file("docs/architecture/overview.md");
        let root = project_file("README.md");
        let adr = project_adr("docs/adr/0001-first.md", "First", "0001");
        let workspace_adr = decision("1", "Workspace", "Workspace ADR");
        let nested_docs = vec![&nested];
        let root_docs = vec![&root, &nested];
        let project_adrs = vec![&adr];

        assert_eq!(
            default_document_selection(
                Some("workspace.json"),
                std::slice::from_ref(&section),
                &[&workspace_adr],
                &root_docs,
            ),
            Some((
                SelectedDocument::WorkspaceSection("workspace:section:0".into()),
                DocumentLocation::WorkspaceFile("workspace.json".into())
            ))
        );
        assert_eq!(
            default_document_selection(Some("workspace.json"), &[], &[&workspace_adr], &root_docs,),
            Some((
                SelectedDocument::ProjectDocument("README.md".into()),
                DocumentLocation::ProjectFolder(String::new())
            ))
        );
        assert_eq!(
            default_document_selection(
                Some("workspace.json"),
                &[],
                &[&workspace_adr],
                &project_adrs,
            ),
            Some((
                SelectedDocument::WorkspaceAdr("1".into()),
                DocumentLocation::WorkspaceAdrs("workspace.json".into())
            ))
        );
        assert_eq!(
            default_document_selection(Some("workspace.json"), &[], &[], &project_adrs),
            Some((
                SelectedDocument::ProjectAdr("docs/adr/0001-first.md".into()),
                DocumentLocation::ProjectFolder("docs/adr".into())
            ))
        );
        assert_eq!(
            default_document_selection(None, &[], &[], &nested_docs),
            Some((
                SelectedDocument::ProjectDocument("docs/architecture/overview.md".into()),
                DocumentLocation::ProjectFolder("docs/architecture".into())
            ))
        );
        assert_eq!(default_document_selection(None, &[], &[], &[]), None);
    }

    #[test]
    fn tree_select_nodes_disambiguate_colliding_labels_and_keep_hierarchy() {
        let project = Path::new("/tmp/project");
        let files = [
            project_file("README.md"),
            project_file("docs/architecture/overview.md"),
            project_file("docs/guide.md"),
            project_file("other/docs/note.md"),
        ];
        let docs: Vec<&project_index::ProjectFile> = files.iter().collect();
        assert_eq!(
            project_folder_tree_nodes(project, &docs),
            vec![
                TreeNode::new("folder:", "project")
                    .child(
                        TreeNode::new("folder:docs", "docs — docs")
                            .child(TreeNode::new("folder:docs/architecture", "architecture"))
                    )
                    .child(
                        TreeNode::new("folder:other", "other")
                            .child(TreeNode::new("folder:other/docs", "docs — other/docs"))
                    )
            ]
        );

        let workspace_files = [
            PathBuf::from("/tmp/project/workspace.json"),
            PathBuf::from("/tmp/project/sub/model.dsl"),
        ];
        assert_eq!(
            workspace_file_tree_nodes(
                project,
                &workspace_files,
                Some(Path::new("/tmp/project/workspace.json"))
            ),
            vec![
                TreeNode::new("workspace:workspace.json", "workspace.json")
                    .child(TreeNode::new("workspace-adrs:workspace.json", "ADRs")),
                TreeNode::new("workspace:sub/model.dsl", "sub/model.dsl"),
            ]
        );
    }

    #[test]
    fn selected_document_file_maps_documents_to_their_source_files() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "repotics-app-doc-file-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let workspace_path = root.join("workspace.json");
        let workspace_text = r##"{
            "name": "Example",
            "model": {
                "people": [{
                    "id": "1", "name": "Alice", "tags": "Element,Person",
                    "relationships": []
                }],
                "softwareSystems": []
            },
            "views": {},
            "documentation": {
                "sections": [{
                    "filename": "01-intro.md", "order": 1, "content": "# Intro"
                }],
                "decisions": [{
                    "id": "1", "title": "Use rust", "status": "Accepted",
                    "content": "# 1. Use rust"
                }]
            }
        }"##;
        std::fs::write(&workspace_path, workspace_text).unwrap();
        let workspace = LoadedWorkspace::from_text(workspace_path.clone(), workspace_text).unwrap();
        let document_path = root.join("README.md");
        std::fs::write(&document_path, "# Readme\n").unwrap();

        assert_eq!(
            selected_document_file(
                Some(&root),
                Some(&workspace),
                &SelectedDocument::WorkspaceSection(workspace.sections[0].key.clone())
            ),
            Some(workspace_path.clone())
        );
        assert_eq!(
            selected_document_file(
                Some(&root),
                Some(&workspace),
                &SelectedDocument::WorkspaceAdr(workspace.decisions[0].key.clone())
            ),
            Some(workspace_path.clone())
        );
        assert_eq!(
            selected_document_file(
                Some(&root),
                Some(&workspace),
                &SelectedDocument::ProjectDocument("README.md".into())
            ),
            Some(document_path)
        );
        assert_eq!(
            selected_document_file(
                Some(&root),
                Some(&workspace),
                &SelectedDocument::WorkspaceSection("missing".into())
            ),
            None
        );
        assert_eq!(
            selected_document_file(
                Some(&root),
                Some(&workspace),
                &SelectedDocument::ProjectAdr("missing.md".into())
            ),
            None
        );

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn document_location_keys_round_trip() {
        for location in [
            DocumentLocation::WorkspaceFile("workspace.json".into()),
            DocumentLocation::WorkspaceAdrs("workspace.json".into()),
            DocumentLocation::ProjectFolder(String::new()),
            DocumentLocation::ProjectFolder("docs/architecture".into()),
        ] {
            let key = document_location_key(&location);
            assert_eq!(document_location_from_key(&key), Some(location));
        }
        assert_eq!(document_location_from_key("unknown"), None);
    }

    #[test]
    fn startup_page_parses_adrs_aliases() {
        assert_eq!(StartupPage::from_slug("adrs"), Some(StartupPage::Adrs));
        assert_eq!(StartupPage::from_slug("decisions"), Some(StartupPage::Adrs));
        assert_eq!(
            StartupPage::from_slug("docs"),
            Some(StartupPage::Documentation)
        );
        assert_eq!(StartupPage::from_slug("linear"), Some(StartupPage::Linear));
        assert_eq!(AppPage::Linear.slug(), "linear");
        assert_eq!(StartupPage::from_slug("unknown"), None);
    }

    #[test]
    fn header_tab_cycle_wraps_in_both_directions() {
        assert_eq!(step_header_tab_index(0, 3, true), Some(1));
        assert_eq!(step_header_tab_index(2, 3, true), Some(0));
        assert_eq!(step_header_tab_index(0, 3, false), Some(2));
        assert_eq!(step_header_tab_index(1, 3, false), Some(0));
        assert_eq!(step_header_tab_index(0, 2, false), Some(1));
        assert_eq!(step_header_tab_index(0, 1, true), None);
        assert_eq!(step_header_tab_index(3, 3, true), None);
    }

    fn linear_issue(id: &str) -> LinearIssue {
        LinearIssue {
            id: id.to_string(),
            identifier: id.to_string(),
            title: id.to_string(),
            description: None,
            priority: 0.0,
            state: None,
            assignee: None,
            team: None,
            project: None,
        }
    }

    fn linear_board_column(kind: &str, name: &str, issue_ids: &[&str]) -> LinearColumnState {
        LinearColumnState {
            key: StateKey::new(kind, name),
            label: name.to_string(),
            issues: issue_ids.iter().map(|id| linear_issue(id)).collect(),
            has_more: false,
            end_cursor: None,
            loading_more: false,
            error: None,
        }
    }

    #[test]
    fn linear_board_cache_auto_refresh_uses_freshness_and_failure_backoff() {
        assert!(linear_board_auto_refresh_allowed(None, None, 1_000));
        assert!(!linear_board_auto_refresh_allowed(
            Some(1_000),
            Some(1_000),
            1_299
        ));
        assert!(linear_board_auto_refresh_allowed(
            Some(1_000),
            Some(1_000),
            1_300
        ));

        // A failed automatic refresh keeps the old snapshot but delays the next attempt.
        assert!(!linear_board_auto_refresh_allowed(
            Some(1_000),
            Some(1_500),
            1_600
        ));
        assert!(linear_board_auto_refresh_allowed(
            Some(1_000),
            Some(1_500),
            1_800
        ));

        // A failed first load also waits before retrying automatically.
        assert!(!linear_board_auto_refresh_allowed(None, Some(2_000), 2_299));
        assert!(linear_board_auto_refresh_allowed(None, Some(2_000), 2_300));
    }

    #[test]
    fn linear_board_cache_keeps_cached_issues_on_refresh_failure() {
        let mut entry = LinearBoardCacheEntry::default();
        entry.begin_refresh(1);
        assert!(entry.loading());
        entry.apply_refresh_success(
            vec![linear_board_column("unstarted", "Todo", &["issue-1"])],
            1_000,
        );
        assert!(entry.has_snapshot());
        assert!(!entry.loading());

        entry.begin_refresh(2);
        assert!(entry.loading());
        assert!(entry.apply_refresh_failure("offline".into(), 1_200));
        assert!(entry.has_snapshot());
        assert_eq!(entry.columns.len(), 1);
        assert_eq!(entry.columns[0].issues[0].id, "issue-1");
        assert_eq!(entry.last_success_at, Some(1_000));
        assert_eq!(entry.last_attempt_at, Some(1_200));
        assert_eq!(entry.error, None);
        assert!(!entry.loading());
    }

    #[test]
    fn linear_board_cache_caches_empty_results_but_not_errors() {
        let mut empty = LinearBoardCacheEntry::default();
        empty.begin_refresh(1);
        empty.apply_refresh_success(Vec::new(), 1_000);
        assert!(empty.has_snapshot());
        assert!(empty.columns.is_empty());
        assert_eq!(empty.last_success_at, Some(1_000));

        let mut failed = LinearBoardCacheEntry::default();
        failed.begin_refresh(1);
        assert!(!failed.apply_refresh_failure("offline".into(), 1_000));
        assert!(!failed.has_snapshot());
        assert_eq!(failed.error.as_deref(), Some("offline"));
        assert_eq!(failed.last_attempt_at, Some(1_000));
    }

    #[test]
    fn linear_board_cache_filter_changes_invalidate_the_snapshot() {
        let mut entry = LinearBoardCacheEntry::default();
        entry.begin_refresh(1);
        entry.apply_refresh_success(
            vec![linear_board_column("unstarted", "Todo", &["issue-1"])],
            1_000,
        );
        assert!(entry.set_project_filter(Some("project-1".into())));
        assert!(!entry.has_snapshot());
        assert!(entry.columns.is_empty());
        assert!(!entry.loading());
        assert_eq!(entry.project_filter.as_deref(), Some("project-1"));
        assert_eq!(entry.last_success_at, None);
        assert_eq!(entry.last_attempt_at, None);
        assert!(!entry.set_project_filter(Some("project-1".into())));
        assert!(entry.set_mine_only(true));
        assert_eq!(entry.project_filter.as_deref(), Some("project-1"));
        assert!(entry.mine_only);
    }

    #[test]
    fn linear_board_cache_load_more_keeps_freshness() {
        let mut entry = LinearBoardCacheEntry::default();
        let key = StateKey::new("started", "In Progress");
        let mut column = linear_board_column("started", "In Progress", &["issue-1"]);
        column.has_more = true;
        column.end_cursor = Some("cursor-1".into());
        entry.begin_refresh(1);
        entry.apply_refresh_success(vec![column], 1_000);
        entry.columns[0].loading_more = true;
        entry.apply_load_more(
            &key,
            linear::IssuePage {
                issues: vec![linear_issue("issue-2")],
                has_more: false,
                end_cursor: None,
            },
        );
        assert_eq!(entry.columns[0].issues.len(), 2);
        assert!(!entry.columns[0].loading_more);
        assert_eq!(entry.last_success_at, Some(1_000));
        assert_eq!(entry.last_attempt_at, Some(1_000));
    }

    #[test]
    fn linear_board_cache_tracks_in_flight_requests() {
        let mut entry = LinearBoardCacheEntry::default();
        entry.begin_refresh(7);
        assert!(entry.loading());
        entry.cancel_in_flight(6);
        assert!(entry.loading());
        entry.cancel_in_flight(7);
        assert!(!entry.loading());
        entry.begin_refresh(8);
        entry.begin_refresh(9);
        assert_eq!(entry.in_flight, Some(9));
        entry.cancel_in_flight(8);
        assert_eq!(entry.in_flight, Some(9));
    }

    #[test]
    fn external_document_links_require_confirmation_only_for_browser_schemes() {
        assert!(is_external_document_link("http://example.com"));
        assert!(is_external_document_link(
            "https://example.com/docs?q=1#top"
        ));
        assert!(is_external_document_link("mailto:reader@example.com"));
        assert!(!is_external_document_link("docs/guide.md"));
        assert!(!is_external_document_link("#heading"));
        assert!(!is_external_document_link("file:///tmp/guide.md"));
    }

    #[test]
    fn external_link_popup_clamps_to_the_viewport() {
        assert_eq!(
            external_link_popup_width(px(1000.0), px(440.0), px(8.0)),
            px(440.0)
        );
        assert_eq!(
            external_link_popup_width(px(300.0), px(440.0), px(8.0)),
            px(284.0)
        );
        assert_eq!(
            external_link_popup_x(px(500.0), px(1000.0), px(440.0), px(8.0)),
            px(500.0)
        );
        assert_eq!(
            external_link_popup_x(px(950.0), px(1000.0), px(440.0), px(8.0)),
            px(552.0)
        );
        assert_eq!(
            external_link_popup_x(px(2.0), px(1000.0), px(440.0), px(8.0)),
            px(8.0)
        );
    }
}
