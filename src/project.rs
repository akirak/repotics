//! Project workspace discovery, explicit workspace resolution, recent projects and DSL export.

use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::model::LoadedWorkspace;

const RECENT_LIMIT: usize = 10;
const VISITED_LIMIT: usize = 20;
const RECENTLY_VISITED_SHARE_DEFAULT: f32 = 0.3;
/// Project-root documents that open in closable tabs by default, in order.
pub(crate) const CLOSABLE_TAB_DEFAULTS: [&str; 2] = ["README.md", "GLOSSARY.md"];
const SKIPPED_DIRECTORIES: &[&str] = &["target", "node_modules"];

/// The storage format of a workspace file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceKind {
    Json,
    Dsl,
}

impl WorkspaceKind {
    /// Classifies an explicit workspace file by its extension.
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?;
        if extension.eq_ignore_ascii_case("dsl") {
            Some(Self::Dsl)
        } else if extension.eq_ignore_ascii_case("json") {
            Some(Self::Json)
        } else {
            None
        }
    }
}

/// Finds every `workspace.json` and `*.dsl` file under `project`, recursively.
pub fn discover_workspace_files(project: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![project.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if file_type.is_dir() {
                if !should_skip_directory(&name) {
                    pending.push(entry.path());
                }
            } else if file_type.is_file() && is_discovered_workspace_file(&name) {
                found.push(entry.path());
            }
        }
    }
    sort_workspace_files(&mut found);
    found
}

/// Puts `workspace.json` and `workspace.dsl` before other matches.
pub fn sort_workspace_files(files: &mut Vec<PathBuf>) {
    files.sort_by(|left, right| sort_key(left).cmp(&sort_key(right)));
}

fn sort_key(path: &Path) -> (u8, String) {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let rank = if name == "workspace.json" || name == "workspace.dsl" {
        0
    } else {
        1
    };
    (rank, path.to_string_lossy().into_owned())
}

fn should_skip_directory(name: &str) -> bool {
    name.starts_with('.') || SKIPPED_DIRECTORIES.contains(&name)
}

fn is_discovered_workspace_file(name: &str) -> bool {
    name == "workspace.json"
        || Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dsl"))
}

/// Resolves the `-w` path against the project directory and validates it.
pub fn resolve_explicit_workspace(project: &Path, given: &Path) -> Result<PathBuf> {
    let candidate = if given.is_absolute() {
        given.to_path_buf()
    } else {
        project.join(given)
    };
    if !candidate.is_file() {
        bail!("Workspace file not found: {}", candidate.display());
    }
    if WorkspaceKind::of(&candidate).is_none() {
        bail!(
            "Workspace file must be JSON or DSL: {}",
            candidate.display()
        );
    }
    candidate
        .canonicalize()
        .with_context(|| format!("Resolving workspace file {}", candidate.display()))
}

/// Loads a JSON or DSL workspace file, converting DSL through Structurizr's tools.
pub fn load_workspace(path: &Path) -> Result<(LoadedWorkspace, WorkspaceKind)> {
    let cli = env::var_os("STRUCTURIZR_CLI").filter(|value| !value.is_empty());
    load_workspace_with_cli(path, cli)
}

fn load_workspace_with_cli(
    path: &Path,
    cli: Option<OsString>,
) -> Result<(LoadedWorkspace, WorkspaceKind)> {
    let kind = WorkspaceKind::of(path)
        .ok_or_else(|| anyhow!("Workspace file must be JSON or DSL: {}", path.display()))?;
    match kind {
        WorkspaceKind::Json => Ok((LoadedWorkspace::load(path)?, kind)),
        WorkspaceKind::Dsl => {
            let text = export_dsl_to_json(path, cli)?;
            let workspace = LoadedWorkspace::from_text(path.to_path_buf(), &text)?;
            Ok((workspace, kind))
        }
    }
}

fn export_dsl_to_json(dsl: &Path, cli: Option<OsString>) -> Result<String> {
    let temp = TempDir::new("repotics-dsl")?;
    let output_dir = temp.path().join("output");
    fs::create_dir_all(&output_dir)
        .with_context(|| format!("Creating temporary directory {}", output_dir.display()))?;
    let dsl_argument = dsl.canonicalize().unwrap_or_else(|_| dsl.to_path_buf());
    let mut args: Vec<OsString> = vec!["export".into(), "-f".into(), "json".into()];
    args.push("-o".into());
    args.push(output_dir.as_os_str().to_os_string());
    args.push("-w".into());
    args.push(dsl_argument.into_os_string());

    let mut command = structurizr_command(cli);
    command.args(&args);
    if let Some(parent) = dsl.parent() {
        command.current_dir(parent);
    }
    let output = command.output().with_context(|| {
        format!(
            "Running Structurizr tools to export {}; set STRUCTURIZR_CLI or install structurizr-cli on PATH",
            dsl.display()
        )
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("exit status {}", output.status)
        };
        bail!(
            "structurizr-cli could not export {}: {detail}",
            dsl.display()
        );
    }
    let exported = output_dir.join("workspace.json");
    fs::read_to_string(&exported)
        .with_context(|| format!("Reading exported workspace from {}", exported.display()))
}

/// Starts an external editor on `path`, appending the canonical path as its final argument.
pub(crate) fn spawn_editor(editor: &str, path: &Path) -> Result<Child> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut command = editor_command(editor);
    command.arg(&path);
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Starting editor `{editor}` for {}", path.display()))
}

fn editor_command(editor: &str) -> Command {
    #[cfg(unix)]
    {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(format!("{editor} \"$@\""))
            .arg("repotics-editor");
        command
    }
    #[cfg(not(unix))]
    {
        let mut parts = editor.split_whitespace().map(OsString::from);
        if let Some(program) = parts.next() {
            let mut command = Command::new(program);
            command.args(parts);
            command
        } else {
            Command::new(editor)
        }
    }
}

fn structurizr_command(cli: Option<OsString>) -> Command {
    match cli {
        Some(cli) => {
            #[cfg(unix)]
            {
                let mut command = Command::new("sh");
                command
                    .arg("-c")
                    .arg(format!("{} \"$@\"", cli.to_string_lossy()))
                    .arg("repotics-structurizr-cli");
                command
            }
            #[cfg(not(unix))]
            {
                let mut parts = cli.to_string_lossy().split_whitespace().map(OsString::from);
                if let Some(program) = parts.next() {
                    let mut command = Command::new(program);
                    command.args(parts);
                    command
                } else {
                    Command::new("structurizr-cli")
                }
            }
        }
        None => Command::new("structurizr-cli"),
    }
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let path =
            env::temp_dir().join(format!("{prefix}-{}-{nanos}-{serial}", std::process::id()));
        fs::create_dir(&path)
            .with_context(|| format!("Creating temporary directory {}", path.display()))?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The per-user list of recently opened projects.
#[derive(Debug)]
pub struct RecentProjects {
    store_path: Option<PathBuf>,
    entries: Vec<PathBuf>,
}

impl RecentProjects {
    /// Loads the recent list from the app's data directory under `XDG_DATA_HOME`.
    pub fn open() -> Self {
        let store_path = data_dir().map(|dir| dir.join("repotics").join("recent-projects.json"));
        Self::load_from(store_path)
    }

    fn load_from(store_path: Option<PathBuf>) -> Self {
        let mut entries = Vec::new();
        let mut rewrite = false;
        if let Some(store_path) = &store_path
            && let Ok(text) = fs::read_to_string(store_path)
        {
            match serde_json::from_str::<Vec<String>>(&text) {
                Ok(paths) => {
                    for raw in paths {
                        if let Some(canonical) = canonical_project(&PathBuf::from(raw)) {
                            if entries.contains(&canonical) {
                                rewrite = true;
                            } else {
                                entries.push(canonical);
                            }
                        } else {
                            rewrite = true;
                        }
                    }
                    if entries.len() > RECENT_LIMIT {
                        entries.truncate(RECENT_LIMIT);
                        rewrite = true;
                    }
                }
                Err(_) => rewrite = true,
            }
        }
        let recent = Self {
            store_path,
            entries,
        };

        if rewrite && let Err(error) = recent.save() {
            log::warn!("Could not persist recent projects: {error:#}");
        }
        recent
    }

    /// The project directories, newest first.
    pub fn entries(&self) -> &[PathBuf] {
        &self.entries
    }

    /// Records a successfully opened project, moving it to the top.
    pub fn record(&mut self, project: &Path) -> Result<()> {
        let canonical = canonical_project(project)
            .ok_or_else(|| anyhow!("Project directory not found: {}", project.display()))?;
        self.entries.retain(|entry| entry != &canonical);
        self.entries.insert(0, canonical);
        self.entries.truncate(RECENT_LIMIT);
        self.save()
    }

    /// Removes a project that no longer exists from the list.
    pub fn remove(&mut self, project: &Path) {
        let canonical = canonical_project(project).unwrap_or_else(|| project.to_path_buf());
        self.entries
            .retain(|entry| entry != project && entry != &canonical);
        if let Err(error) = self.save() {
            log::warn!("Could not persist recent projects: {error:#}");
        }
    }

    fn save(&self) -> Result<()> {
        let Some(store_path) = &self.store_path else {
            return Ok(());
        };
        if let Some(parent) = store_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating data directory {}", parent.display()))?;
        }
        let paths: Vec<String> = self
            .entries
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let text = serde_json::to_string_pretty(&paths)?;
        fs::write(store_path, format!("{text}\n"))
            .with_context(|| format!("Writing recent projects {}", store_path.display()))
    }
}

/// One workspace file the author loaded before, with the project it was opened under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentWorkspace {
    project: PathBuf,
    workspace: PathBuf,
}

impl RecentWorkspace {
    /// The project directory the workspace file was opened under.
    pub fn project(&self) -> &Path {
        &self.project
    }

    /// The workspace file.
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
}

/// The per-user list of recently loaded workspace files.
#[derive(Debug)]
pub struct RecentWorkspaces {
    store_path: Option<PathBuf>,
    entries: Vec<RecentWorkspace>,
}

impl RecentWorkspaces {
    /// Loads the recent list from the app's data directory under `XDG_DATA_HOME`.
    pub fn open() -> Self {
        let store_path =
            data_dir().map(|dir| dir.join("repotics").join("recent-workspace-files.json"));
        Self::load_from(store_path)
    }

    fn load_from(store_path: Option<PathBuf>) -> Self {
        let mut entries = Vec::new();
        let mut rewrite = false;
        if let Some(store_path) = &store_path
            && let Ok(text) = fs::read_to_string(store_path)
        {
            match serde_json::from_str::<Vec<RecentWorkspace>>(&text) {
                Ok(stored) => {
                    for entry in stored {
                        let Some(project) = canonical_project(&entry.project) else {
                            rewrite = true;
                            continue;
                        };
                        let Some(workspace) = canonical_workspace_file(&entry.workspace) else {
                            rewrite = true;
                            continue;
                        };
                        if entries
                            .iter()
                            .any(|existing: &RecentWorkspace| existing.workspace == workspace)
                        {
                            rewrite = true;
                            continue;
                        }
                        if entries.len() == RECENT_LIMIT {
                            rewrite = true;
                            continue;
                        }
                        entries.push(RecentWorkspace { project, workspace });
                    }
                }
                Err(_) => rewrite = true,
            }
        }
        let recent = Self {
            store_path,
            entries,
        };

        if rewrite && let Err(error) = recent.save() {
            log::warn!("Could not persist recent workspace files: {error:#}");
        }
        recent
    }

    /// The workspace files, newest first.
    pub fn entries(&self) -> &[RecentWorkspace] {
        &self.entries
    }

    /// Records a successfully loaded workspace file under its project, moving it to the top.
    pub fn record(&mut self, project: &Path, workspace: &Path) -> Result<()> {
        let project = canonical_project(project)
            .ok_or_else(|| anyhow!("Project directory not found: {}", project.display()))?;
        let workspace = canonical_workspace_file(workspace)
            .ok_or_else(|| anyhow!("Workspace file not found: {}", workspace.display()))?;
        self.entries.retain(|entry| entry.workspace != workspace);
        self.entries
            .insert(0, RecentWorkspace { project, workspace });
        self.entries.truncate(RECENT_LIMIT);
        self.save()
    }

    /// Removes a workspace file that no longer exists from the list.
    pub fn remove(&mut self, workspace: &Path) {
        let canonical = workspace.canonicalize().ok();
        self.entries.retain(|entry| {
            entry.workspace != workspace && Some(&entry.workspace) != canonical.as_ref()
        });
        if let Err(error) = self.save() {
            log::warn!("Could not persist recent workspace files: {error:#}");
        }
    }

    /// Removes every workspace file recorded under a project that no longer exists.
    pub fn remove_project(&mut self, project: &Path) {
        let canonical = project.canonicalize().ok();
        self.entries
            .retain(|entry| entry.project != project && Some(&entry.project) != canonical.as_ref());
        if let Err(error) = self.save() {
            log::warn!("Could not persist recent workspace files: {error:#}");
        }
    }

    fn save(&self) -> Result<()> {
        let Some(store_path) = &self.store_path else {
            return Ok(());
        };
        if let Some(parent) = store_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating data directory {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&self.entries)?;
        fs::write(store_path, format!("{text}\n"))
            .with_context(|| format!("Writing recent workspace files {}", store_path.display()))
    }
}

/// One documentation document the reader opened in a Project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum VisitedDocument {
    /// A documentation section carried by a Workspace file.
    Workspace {
        /// The Workspace file, relative to the Project when inside it.
        workspace: String,
        /// The section key in that Workspace file.
        key: String,
        /// The section title when last visited.
        title: String,
        /// The documentation scope label when last visited.
        scope: String,
    },
    /// An ADR carried by a Workspace file.
    WorkspaceAdr {
        /// The Workspace file, relative to the Project when inside it.
        workspace: String,
        /// The ADR key in that Workspace file.
        key: String,
        /// The ADR title when last visited.
        title: String,
        /// The documentation scope label when last visited.
        scope: String,
    },
    /// A Markdown document in the Project.
    Project {
        /// The document path, relative to the Project when inside it.
        path: String,
        /// The document title when last visited.
        title: String,
    },
}

impl VisitedDocument {
    /// A visited Workspace documentation section.
    pub fn workspace(
        workspace: impl Into<String>,
        key: impl Into<String>,
        title: impl Into<String>,
        scope: impl Into<String>,
    ) -> Self {
        Self::Workspace {
            workspace: workspace.into(),
            key: key.into(),
            title: title.into(),
            scope: scope.into(),
        }
    }

    /// A visited Workspace ADR.
    pub fn workspace_adr(
        workspace: impl Into<String>,
        key: impl Into<String>,
        title: impl Into<String>,
        scope: impl Into<String>,
    ) -> Self {
        Self::WorkspaceAdr {
            workspace: workspace.into(),
            key: key.into(),
            title: title.into(),
            scope: scope.into(),
        }
    }

    /// A visited Project document.
    pub fn project(path: impl Into<String>, title: impl Into<String>) -> Self {
        Self::Project {
            path: path.into(),
            title: title.into(),
        }
    }

    /// Whether two documents identify the same target.
    pub fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Workspace {
                    workspace: left_workspace,
                    key: left_key,
                    ..
                },
                Self::Workspace {
                    workspace: right_workspace,
                    key: right_key,
                    ..
                },
            ) => left_workspace == right_workspace && left_key == right_key,
            (
                Self::WorkspaceAdr {
                    workspace: left_workspace,
                    key: left_key,
                    ..
                },
                Self::WorkspaceAdr {
                    workspace: right_workspace,
                    key: right_key,
                    ..
                },
            ) => left_workspace == right_workspace && left_key == right_key,
            (Self::Project { path: left, .. }, Self::Project { path: right, .. }) => left == right,
            _ => false,
        }
    }
}

/// The per-Project list of documents visited on the Documentation page.
#[derive(Debug)]
pub struct RecentDocuments {
    store_path: Option<PathBuf>,
    projects: BTreeMap<String, Vec<VisitedDocument>>,
}

impl RecentDocuments {
    /// Loads visited documents from the app's data directory under `XDG_DATA_HOME`.
    pub fn open() -> Self {
        let store_path = data_dir().map(|dir| dir.join("repotics").join("recently-visited.json"));
        Self::load_from(store_path)
    }

    fn load_from(store_path: Option<PathBuf>) -> Self {
        let mut projects: BTreeMap<String, Vec<VisitedDocument>> = BTreeMap::new();
        let mut rewrite = false;
        if let Some(store_path) = &store_path
            && let Ok(text) = fs::read_to_string(store_path)
        {
            match serde_json::from_str::<BTreeMap<String, Vec<VisitedDocument>>>(&text) {
                Ok(stored) => {
                    for (raw_project, stored_entries) in stored {
                        let Some(project) = canonical_project(Path::new(&raw_project)) else {
                            rewrite = true;
                            continue;
                        };
                        let key = project_store_key(&project);
                        if key != raw_project {
                            rewrite = true;
                        }
                        let mut entries = Vec::new();
                        for entry in stored_entries {
                            if !visited_document_exists(&project, &entry) {
                                rewrite = true;
                                continue;
                            }
                            if entries
                                .iter()
                                .any(|existing: &VisitedDocument| existing.same_target(&entry))
                            {
                                rewrite = true;
                                continue;
                            }
                            entries.push(entry);
                        }
                        if entries.is_empty() {
                            rewrite = true;
                            continue;
                        }
                        projects.entry(key).or_insert(entries);
                    }
                }
                Err(_) => rewrite = true,
            }
        }
        let recent = Self {
            store_path,
            projects,
        };
        if rewrite && let Err(error) = recent.save() {
            log::warn!("Could not persist recently visited documents: {error:#}");
        }
        recent
    }

    /// The documents visited in `project`, newest first.
    pub fn entries(&self, project: &Path) -> &[VisitedDocument] {
        self.projects
            .get(&project_store_key(project))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Records a document as visited, moving it to the top of the Project's history.
    pub fn record(&mut self, project: &Path, document: VisitedDocument) -> Result<()> {
        self.record_preserving(project, document, &[])
    }

    /// Records an ordinary visit while keeping the sticky entries of tabbed documents in place.
    pub fn record_preserving(
        &mut self,
        project: &Path,
        document: VisitedDocument,
        sticky: &[VisitedDocument],
    ) -> Result<()> {
        if sticky.iter().any(|tab| tab.same_target(&document)) {
            return Ok(());
        }
        let project = canonical_project(project)
            .ok_or_else(|| anyhow!("Project directory not found: {}", project.display()))?;
        let entries = self
            .projects
            .entry(project_store_key(&project))
            .or_default();
        if entries.first().is_some_and(|first| first == &document) {
            return Ok(());
        }
        if let Some(first) = entries.first_mut()
            && first.same_target(&document)
        {
            *first = document;
            limit_ordinary_entries(entries, sticky, VISITED_LIMIT);
            return self.save();
        }
        entries.retain(|entry| !entry.same_target(&document));
        entries.insert(0, document);
        limit_ordinary_entries(entries, sticky, VISITED_LIMIT);
        self.save()
    }

    /// Ensures a tabbed document has one sticky entry without moving an existing entry.
    pub fn ensure_sticky_entry(&mut self, project: &Path, document: VisitedDocument) -> Result<()> {
        let project = canonical_project(project)
            .ok_or_else(|| anyhow!("Project directory not found: {}", project.display()))?;
        let entries = self
            .projects
            .entry(project_store_key(&project))
            .or_default();
        if let Some(existing) = entries
            .iter_mut()
            .find(|entry| entry.same_target(&document))
        {
            if existing != &document {
                *existing = document;
                return self.save();
            }
            return Ok(());
        }
        entries.insert(0, document);
        self.save()
    }

    /// Trims ordinary history entries to `VISITED_LIMIT`, keeping sticky entries.
    pub fn limit_ordinary(&mut self, project: &Path, sticky: &[VisitedDocument]) -> Result<()> {
        let Some(project) = canonical_project(project) else {
            return Ok(());
        };
        let key = project_store_key(&project);
        let Some(entries) = self.projects.get_mut(&key) else {
            return Ok(());
        };
        let before = entries.len();
        limit_ordinary_entries(entries, sticky, VISITED_LIMIT);
        let changed = entries.len() != before;
        if entries.is_empty() {
            self.projects.remove(&key);
        }
        if changed { self.save() } else { Ok(()) }
    }

    /// Keeps only the entries for `project` that `keep` accepts.
    pub fn retain_for_project(
        &mut self,
        project: &Path,
        keep: impl Fn(&VisitedDocument) -> bool,
    ) -> Result<()> {
        let Some(project) = canonical_project(project) else {
            return Ok(());
        };
        let key = project_store_key(&project);
        let Some(entries) = self.projects.get_mut(&key) else {
            return Ok(());
        };
        let before = entries.len();
        entries.retain(|entry| keep(entry));
        let changed = entries.len() != before;
        if entries.is_empty() {
            self.projects.remove(&key);
        }
        if changed { self.save() } else { Ok(()) }
    }

    /// Removes one document from a Project's history.
    pub fn remove(&mut self, project: &Path, document: &VisitedDocument) -> Result<()> {
        self.retain_for_project(project, |entry| !entry.same_target(document))
    }

    fn save(&self) -> Result<()> {
        let Some(store_path) = &self.store_path else {
            return Ok(());
        };
        if let Some(parent) = store_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating data directory {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&self.projects)?;
        fs::write(store_path, format!("{text}\n")).with_context(|| {
            format!(
                "Writing recently visited documents {}",
                store_path.display()
            )
        })
    }
}

fn limit_ordinary_entries(
    entries: &mut Vec<VisitedDocument>,
    sticky: &[VisitedDocument],
    limit: usize,
) {
    let mut ordinary = 0;
    entries.retain(|entry| {
        if sticky.iter().any(|tab| tab.same_target(entry)) {
            return true;
        }
        if ordinary < limit {
            ordinary += 1;
            true
        } else {
            false
        }
    });
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct StoredProjectTabs {
    #[serde(default)]
    open: Vec<VisitedDocument>,
    #[serde(default)]
    closed_defaults: Vec<String>,
}

/// The per-Project open closable tabs and defaults the reader closed.
#[derive(Debug)]
pub struct ClosableTabs {
    store_path: Option<PathBuf>,
    projects: BTreeMap<String, StoredProjectTabs>,
}

impl ClosableTabs {
    /// Loads closable-tab state from the app's data directory under `XDG_DATA_HOME`.
    pub fn open() -> Self {
        let store_path = data_dir().map(|dir| dir.join("repotics").join("closable-tabs.json"));
        Self::load_from(store_path)
    }

    fn load_from(store_path: Option<PathBuf>) -> Self {
        let mut projects: BTreeMap<String, StoredProjectTabs> = BTreeMap::new();
        let mut rewrite = false;
        if let Some(store_path) = &store_path
            && let Ok(text) = fs::read_to_string(store_path)
        {
            match serde_json::from_str::<BTreeMap<String, StoredProjectTabs>>(&text) {
                Ok(stored) => {
                    for (raw_project, project_tabs) in stored {
                        let Some(project) = canonical_project(Path::new(&raw_project)) else {
                            rewrite = true;
                            continue;
                        };
                        let key = project_store_key(&project);
                        if key != raw_project {
                            rewrite = true;
                        }
                        let mut open = Vec::new();
                        for tab in project_tabs.open {
                            if !visited_document_exists(&project, &tab) {
                                rewrite = true;
                                continue;
                            }
                            if open
                                .iter()
                                .any(|existing: &VisitedDocument| existing.same_target(&tab))
                            {
                                rewrite = true;
                                continue;
                            }
                            open.push(tab);
                        }
                        let mut closed_defaults = Vec::new();
                        for path in project_tabs.closed_defaults {
                            if !CLOSABLE_TAB_DEFAULTS.contains(&path.as_str()) {
                                rewrite = true;
                                continue;
                            }
                            if closed_defaults.contains(&path) {
                                rewrite = true;
                                continue;
                            }
                            if open.iter().any(|tab| {
                                matches!(
                                    tab,
                                    VisitedDocument::Project { path: open_path, .. }
                                        if open_path == &path
                                )
                            }) {
                                rewrite = true;
                                continue;
                            }
                            closed_defaults.push(path);
                        }
                        if open.is_empty() && closed_defaults.is_empty() {
                            rewrite = true;
                            continue;
                        }
                        projects.entry(key).or_insert(StoredProjectTabs {
                            open,
                            closed_defaults,
                        });
                    }
                }
                Err(_) => rewrite = true,
            }
        }
        let tabs = Self {
            store_path,
            projects,
        };
        if rewrite && let Err(error) = tabs.save() {
            log::warn!("Could not persist closable tabs: {error:#}");
        }
        tabs
    }

    /// The open closable tabs in `project`, in Header order.
    pub fn tabs(&self, project: &Path) -> &[VisitedDocument] {
        self.projects
            .get(&project_store_key(project))
            .map(|stored| stored.open.as_slice())
            .unwrap_or(&[])
    }

    /// The default Project document paths the reader explicitly closed in `project`.
    pub fn closed_defaults(&self, project: &Path) -> &[String] {
        self.projects
            .get(&project_store_key(project))
            .map(|stored| stored.closed_defaults.as_slice())
            .unwrap_or(&[])
    }

    /// Whether `path` is a default closable tab the reader explicitly closed.
    pub fn is_default_closed(&self, project: &Path, path: &str) -> bool {
        self.closed_defaults(project)
            .iter()
            .any(|closed| closed == path)
    }

    /// Appends a tab if absent and clears its closed-default mark when it is reopened.
    pub fn add_tab(&mut self, project: &Path, tab: VisitedDocument) -> Result<()> {
        let project = canonical_project(project)
            .ok_or_else(|| anyhow!("Project directory not found: {}", project.display()))?;
        let stored = self
            .projects
            .entry(project_store_key(&project))
            .or_default();
        let mut changed = false;
        if let VisitedDocument::Project { path, .. } = &tab {
            let before = stored.closed_defaults.len();
            stored.closed_defaults.retain(|closed| closed != path);
            changed |= stored.closed_defaults.len() != before;
        }
        if let Some(existing) = stored
            .open
            .iter_mut()
            .find(|existing| existing.same_target(&tab))
        {
            if existing != &tab {
                *existing = tab;
                changed = true;
            }
        } else {
            stored.open.push(tab);
            changed = true;
        }
        if changed { self.save() } else { Ok(()) }
    }

    /// Removes a tab and optionally remembers that a default tab was explicitly closed.
    pub fn close_tab(
        &mut self,
        project: &Path,
        tab: &VisitedDocument,
        closed_default: Option<String>,
    ) -> Result<()> {
        let project = canonical_project(project)
            .ok_or_else(|| anyhow!("Project directory not found: {}", project.display()))?;
        let key = project_store_key(&project);
        let Some(stored) = self.projects.get_mut(&key) else {
            return Ok(());
        };
        let before = stored.open.len();
        stored.open.retain(|entry| !entry.same_target(tab));
        let mut changed = stored.open.len() != before;
        if let Some(path) = closed_default
            && !stored.closed_defaults.contains(&path)
        {
            stored.closed_defaults.push(path);
            changed = true;
        }
        if stored.open.is_empty() && stored.closed_defaults.is_empty() {
            self.projects.remove(&key);
            return if changed { self.save() } else { Ok(()) };
        }
        if changed { self.save() } else { Ok(()) }
    }

    /// Replaces a Project's open tabs and closed defaults after pruning or syncing defaults.
    pub fn replace_project(
        &mut self,
        project: &Path,
        open: Vec<VisitedDocument>,
        closed_defaults: Vec<String>,
    ) -> Result<()> {
        let project = canonical_project(project)
            .ok_or_else(|| anyhow!("Project directory not found: {}", project.display()))?;
        let key = project_store_key(&project);
        let mut deduped = Vec::new();
        for tab in open {
            if !deduped
                .iter()
                .any(|existing: &VisitedDocument| existing.same_target(&tab))
            {
                deduped.push(tab);
            }
        }
        let mut closed = Vec::new();
        for path in closed_defaults {
            if !CLOSABLE_TAB_DEFAULTS.contains(&path.as_str()) || closed.contains(&path) {
                continue;
            }
            if deduped.iter().any(|tab| {
                matches!(
                    tab,
                    VisitedDocument::Project { path: open_path, .. } if open_path == &path
                )
            }) {
                continue;
            }
            closed.push(path);
        }
        if deduped.is_empty() && closed.is_empty() {
            if self.projects.remove(&key).is_some() {
                return self.save();
            }
            return Ok(());
        }
        let stored = StoredProjectTabs {
            open: deduped,
            closed_defaults: closed,
        };
        if self.projects.get(&key) == Some(&stored) {
            return Ok(());
        }
        self.projects.insert(key, stored);
        self.save()
    }

    fn save(&self) -> Result<()> {
        let Some(store_path) = &self.store_path else {
            return Ok(());
        };
        if let Some(parent) = store_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating data directory {}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&self.projects)?;
        fs::write(store_path, format!("{text}\n"))
            .with_context(|| format!("Writing closable tabs {}", store_path.display()))
    }
}

/// Inserts present default Project documents into `open` at the default-tab positions,
/// respecting explicitly closed defaults, and returns the normalized tabs and closed paths.
pub(crate) fn sync_default_closable_tabs(
    open: Vec<VisitedDocument>,
    closed_defaults: Vec<String>,
    present: impl Fn(&str) -> bool,
    title_for: impl Fn(&str) -> String,
) -> (Vec<VisitedDocument>, Vec<String>) {
    let mut tabs = open;
    let mut closed: Vec<String> = closed_defaults
        .into_iter()
        .filter(|path| CLOSABLE_TAB_DEFAULTS.contains(&path.as_str()))
        .collect();
    closed.retain(|path| {
        !tabs.iter().any(|tab| {
            matches!(tab, VisitedDocument::Project { path: open_path, .. } if open_path == path)
        })
    });
    for (rank, default_path) in CLOSABLE_TAB_DEFAULTS.iter().enumerate() {
        let default_path = *default_path;
        if !present(default_path) {
            continue;
        }
        if closed.iter().any(|closed_path| closed_path == default_path) {
            continue;
        }
        if tabs
            .iter()
            .any(|tab| matches!(tab, VisitedDocument::Project { path, .. } if path == default_path))
        {
            continue;
        }
        let tab = VisitedDocument::project(default_path, title_for(default_path));
        let mut insert_at = tabs.len();
        for (index, existing) in tabs.iter().enumerate() {
            if let VisitedDocument::Project { path, .. } = existing
                && let Some(existing_rank) = CLOSABLE_TAB_DEFAULTS
                    .iter()
                    .position(|candidate| candidate == &path.as_str())
            {
                if existing_rank > rank {
                    insert_at = index;
                    break;
                }
            } else {
                insert_at = index;
                break;
            }
        }
        tabs.insert(insert_at, tab);
    }
    (tabs, closed)
}

/// The application-wide split between the Documentation location list and Recently visited.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentationSplit {
    store_path: Option<PathBuf>,
    recently_visited_share: f32,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredDocumentationSplit {
    recently_visited_share: f32,
}

impl DocumentationSplit {
    /// Loads the split from the app's data directory under `XDG_DATA_HOME`.
    pub fn open() -> Self {
        let store_path =
            data_dir().map(|dir| dir.join("repotics").join("documentation-sidebar.json"));
        Self::load_from(store_path)
    }

    fn load_from(store_path: Option<PathBuf>) -> Self {
        let share = store_path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<StoredDocumentationSplit>(&text).ok())
            .map(|stored| stored.recently_visited_share)
            .filter(|share| valid_split_share(*share))
            .unwrap_or(RECENTLY_VISITED_SHARE_DEFAULT);
        Self {
            store_path,
            recently_visited_share: share,
        }
    }

    /// The bottom pane's share of the sidebar area below the toolbar.
    pub fn recently_visited_share(&self) -> f32 {
        self.recently_visited_share
    }

    /// Sets the bottom pane's share and writes it to the data directory.
    pub fn set_recently_visited_share(&mut self, share: f32) -> Result<()> {
        if !valid_split_share(share) {
            bail!("Documentation split share must be between 0 and 1, got {share}");
        }
        if share == self.recently_visited_share {
            return Ok(());
        }
        self.recently_visited_share = share;
        self.save()
    }

    fn save(&self) -> Result<()> {
        let Some(store_path) = &self.store_path else {
            return Ok(());
        };
        if let Some(parent) = store_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating data directory {}", parent.display()))?;
        }
        let stored = StoredDocumentationSplit {
            recently_visited_share: self.recently_visited_share,
        };
        let text = serde_json::to_string_pretty(&stored)?;
        fs::write(store_path, format!("{text}\n")).with_context(|| {
            format!(
                "Writing documentation sidebar split {}",
                store_path.display()
            )
        })
    }
}

fn valid_split_share(share: f32) -> bool {
    share.is_finite() && share > 0.0 && share < 1.0
}

pub(crate) fn project_store_key(project: &Path) -> String {
    project.to_string_lossy().into_owned()
}

fn visited_document_path(project: &Path, relative: &str) -> PathBuf {
    let path = Path::new(relative);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        project.join(path)
    }
}

pub(crate) fn visited_document_exists(project: &Path, document: &VisitedDocument) -> bool {
    match document {
        VisitedDocument::Workspace { workspace, .. }
        | VisitedDocument::WorkspaceAdr { workspace, .. } => {
            visited_document_path(project, workspace).is_file()
        }
        VisitedDocument::Project { path, .. } => visited_document_path(project, path).is_file(),
    }
}

pub(crate) fn canonical_project(path: &Path) -> Option<PathBuf> {
    if !path.is_dir() {
        return None;
    }
    path.canonicalize().ok()
}

fn canonical_workspace_file(path: &Path) -> Option<PathBuf> {
    if !path.is_file() {
        return None;
    }
    path.canonicalize().ok()
}

pub(crate) fn data_dir() -> Option<PathBuf> {
    data_dir_from(env::var_os("XDG_DATA_HOME"), env::var_os("HOME"))
}

fn data_dir_from(xdg_data_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    if let Some(dir) = xdg_data_home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(dir);
        if path.is_absolute() {
            return Some(path);
        }
    }
    home.filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join(".local/share"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn labels(project: &Path, files: &[PathBuf]) -> Vec<String> {
        files
            .iter()
            .map(|path| {
                path.strip_prefix(project)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn discovers_workspace_files_and_skips_generated_directories() {
        let temp = TempDir::new("repotics-discovery").unwrap();
        let root = temp.path();
        write(&root.join("workspace.json"), "{}");
        write(&root.join("architecture/workspace.json"), "{}");
        write(&root.join("architecture/workspace.dsl"), "");
        write(&root.join("teams/orders.dsl"), "");
        write(&root.join("other.json"), "{}");
        write(&root.join("target/workspace.json"), "{}");
        write(&root.join("node_modules/workspace.json"), "{}");
        write(&root.join(".hidden/workspace.json"), "{}");

        let found = discover_workspace_files(root);
        assert_eq!(
            labels(root, &found),
            vec![
                "architecture/workspace.dsl",
                "architecture/workspace.json",
                "workspace.json",
                "teams/orders.dsl",
            ]
        );
    }

    #[test]
    fn resolves_explicit_workspace_against_project() {
        let temp = TempDir::new("repotics-explicit").unwrap();
        let root = temp.path();
        write(&root.join("architecture/workspace.dsl"), "");
        write(&root.join("notes.txt"), "");

        let resolved =
            resolve_explicit_workspace(root, Path::new("architecture/workspace.dsl")).unwrap();
        assert_eq!(
            resolved,
            root.join("architecture/workspace.dsl")
                .canonicalize()
                .unwrap()
        );
        assert!(resolve_explicit_workspace(root, Path::new("missing.json")).is_err());
        assert!(resolve_explicit_workspace(root, Path::new("notes.txt")).is_err());
    }

    #[test]
    fn data_dir_prefers_xdg_data_home_then_home_fallback() {
        assert_eq!(
            data_dir_from(
                Some(OsString::from("/tmp/xdg-data")),
                Some(OsString::from("/home/akira"))
            ),
            Some(PathBuf::from("/tmp/xdg-data"))
        );
        assert_eq!(
            data_dir_from(None, Some(OsString::from("/home/akira"))),
            Some(PathBuf::from("/home/akira/.local/share"))
        );
        assert_eq!(
            data_dir_from(Some(OsString::new()), Some(OsString::from("/home/akira"))),
            Some(PathBuf::from("/home/akira/.local/share"))
        );
        assert_eq!(
            data_dir_from(
                Some(OsString::from("relative/data")),
                Some(OsString::from("/home/akira"))
            ),
            Some(PathBuf::from("/home/akira/.local/share"))
        );
        assert_eq!(data_dir_from(None, None), None);
    }

    #[test]
    fn recent_projects_dedupe_cap_and_prune() {
        let temp = TempDir::new("repotics-recent").unwrap();
        let store = temp.path().join("data/recent-projects.json");
        let mut recent = RecentProjects::load_from(Some(store.clone()));
        assert!(recent.entries().is_empty());

        let mut projects = Vec::new();
        for index in 0..12 {
            let project = temp.path().join(format!("project-{index}"));
            fs::create_dir_all(&project).unwrap();
            projects.push(project.canonicalize().unwrap());
        }
        for project in &projects {
            recent.record(project).unwrap();
        }
        assert_eq!(recent.entries().len(), RECENT_LIMIT);
        assert_eq!(recent.entries()[0], projects[11]);
        assert!(!recent.entries().contains(&projects[0]));
        assert!(!recent.entries().contains(&projects[1]));

        recent.record(&projects[5]).unwrap();
        assert_eq!(recent.entries().len(), RECENT_LIMIT);
        assert_eq!(recent.entries()[0], projects[5]);
        assert_eq!(
            recent
                .entries()
                .iter()
                .filter(|entry| **entry == projects[5])
                .count(),
            1
        );

        fs::remove_dir_all(&projects[3]).unwrap();
        let reloaded = RecentProjects::load_from(Some(store.clone()));
        assert!(!reloaded.entries().contains(&projects[3]));
        let saved: Vec<String> =
            serde_json::from_str(&fs::read_to_string(&store).unwrap()).unwrap();
        assert!(!saved.iter().any(|entry| entry.ends_with("project-3")));
    }

    #[test]
    fn recent_workspace_files_dedupe_cap_update_and_prune() {
        let temp = TempDir::new("repotics-recent-workspaces").unwrap();
        let root = temp.path().canonicalize().unwrap();
        let store = root.join("data/recent-workspace-files.json");
        let mut recent = RecentWorkspaces::load_from(Some(store.clone()));
        assert!(recent.entries().is_empty());

        let project = root.join("project");
        let alternate = root.join("alternate");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&alternate).unwrap();
        let mut files = Vec::new();
        for index in 0..12 {
            let file = project.join(format!("workspace-{index}.json"));
            write(&file, "{}");
            files.push(file.canonicalize().unwrap());
            recent.record(&project, &file).unwrap();
        }
        assert_eq!(recent.entries().len(), RECENT_LIMIT);
        assert_eq!(recent.entries()[0].workspace(), files[11].as_path());
        assert_eq!(recent.entries()[0].project(), project.as_path());
        assert!(
            !recent
                .entries()
                .iter()
                .any(|entry| entry.workspace() == files[0])
        );
        assert!(
            !recent
                .entries()
                .iter()
                .any(|entry| entry.workspace() == files[1])
        );

        recent.record(&alternate, &files[5]).unwrap();
        assert_eq!(recent.entries().len(), RECENT_LIMIT);
        assert_eq!(recent.entries()[0].workspace(), files[5].as_path());
        assert_eq!(recent.entries()[0].project(), alternate.as_path());
        assert_eq!(
            recent
                .entries()
                .iter()
                .filter(|entry| entry.workspace() == files[5])
                .count(),
            1
        );

        recent.remove_project(&alternate);
        assert!(
            !recent
                .entries()
                .iter()
                .any(|entry| entry.project() == alternate.as_path())
        );

        recent.record(&project, &files[3]).unwrap();
        recent.remove(&files[3]);
        assert!(
            !recent
                .entries()
                .iter()
                .any(|entry| entry.workspace() == files[3].as_path())
        );

        fs::remove_file(&files[4]).unwrap();
        let reloaded = RecentWorkspaces::load_from(Some(store.clone()));
        assert!(
            !reloaded
                .entries()
                .iter()
                .any(|entry| entry.workspace() == files[4].as_path())
        );
        let saved: Vec<RecentWorkspace> =
            serde_json::from_str(&fs::read_to_string(&store).unwrap()).unwrap();
        assert!(!saved.iter().any(|entry| entry.workspace() == files[4]));

        let gone = root.join("gone");
        fs::create_dir_all(&gone).unwrap();
        let gone_file = gone.join("workspace.json");
        write(&gone_file, "{}");
        recent.record(&gone, &gone_file).unwrap();
        fs::remove_dir_all(&gone).unwrap();
        let reloaded = RecentWorkspaces::load_from(Some(store));
        assert!(!reloaded.entries().iter().any(|entry| {
            entry.workspace()
                == gone_file
                    .canonicalize()
                    .unwrap_or(gone_file.clone())
                    .as_path()
        }));
    }

    #[test]
    fn recently_visited_documents_dedupe_cap_persist_and_prune() {
        let temp = TempDir::new("repotics-visited").unwrap();
        let root = temp.path().canonicalize().unwrap();
        let store = root.join("data/recently-visited.json");
        let mut recent = RecentDocuments::load_from(Some(store.clone()));
        assert!(recent.entries(&root).is_empty());

        let project_a = root.join("project-a");
        let project_b = root.join("project-b");
        fs::create_dir_all(&project_a).unwrap();
        fs::create_dir_all(&project_b).unwrap();
        let project_a = project_a.canonicalize().unwrap();
        let project_b = project_b.canonicalize().unwrap();
        let workspace = project_a.join("workspace.json");
        write(&workspace, "{}");

        for index in 0..22 {
            let path = format!("docs-{index}.md");
            write(&project_a.join(&path), "# Doc\n");
            recent
                .record(
                    &project_a,
                    VisitedDocument::project(path, format!("Doc {index}")),
                )
                .unwrap();
        }
        assert_eq!(recent.entries(&project_a).len(), VISITED_LIMIT);
        assert_eq!(
            recent.entries(&project_a)[0],
            VisitedDocument::project("docs-21.md", "Doc 21")
        );
        assert!(
            !recent
                .entries(&project_a)
                .iter()
                .any(|entry| matches!(entry, VisitedDocument::Project { path, .. } if path == "docs-0.md" || path == "docs-1.md"))
        );

        recent
            .record(
                &project_a,
                VisitedDocument::project("docs-10.md", "Doc 10 updated"),
            )
            .unwrap();
        assert_eq!(
            recent.entries(&project_a)[0],
            VisitedDocument::project("docs-10.md", "Doc 10 updated")
        );
        assert_eq!(
            recent
                .entries(&project_a)
                .iter()
                .filter(|entry| matches!(entry, VisitedDocument::Project { path, .. } if path == "docs-10.md"))
                .count(),
            1
        );
        assert_eq!(recent.entries(&project_a).len(), VISITED_LIMIT);

        recent
            .record(
                &project_a,
                VisitedDocument::workspace("workspace.json", "section:0", "Overview", "Workspace"),
            )
            .unwrap();
        assert_eq!(recent.entries(&project_a).len(), VISITED_LIMIT);
        assert_eq!(
            recent.entries(&project_a)[0],
            VisitedDocument::workspace("workspace.json", "section:0", "Overview", "Workspace")
        );

        write(&project_b.join("b.md"), "# B\n");
        recent
            .record(&project_b, VisitedDocument::project("b.md", "B"))
            .unwrap();
        assert_eq!(recent.entries(&project_b).len(), 1);
        assert_eq!(recent.entries(&project_a).len(), VISITED_LIMIT);

        let recent = RecentDocuments::load_from(Some(store.clone()));
        assert_eq!(recent.entries(&project_b).len(), 1);
        assert_eq!(
            recent.entries(&project_a)[0],
            VisitedDocument::workspace("workspace.json", "section:0", "Overview", "Workspace")
        );

        let victim = recent
            .entries(&project_a)
            .iter()
            .find_map(|entry| match entry {
                VisitedDocument::Project { path, .. } => Some(path.clone()),
                _ => None,
            })
            .unwrap();
        fs::remove_file(project_a.join(&victim)).unwrap();
        let recent = RecentDocuments::load_from(Some(store.clone()));
        assert!(!recent.entries(&project_a).iter().any(
            |entry| matches!(entry, VisitedDocument::Project { path, .. } if path == &victim)
        ));

        fs::remove_file(&workspace).unwrap();
        let mut recent = RecentDocuments::load_from(Some(store.clone()));
        assert!(
            !recent
                .entries(&project_a)
                .iter()
                .any(|entry| matches!(entry, VisitedDocument::Workspace { .. }))
        );
        let kept = recent
            .entries(&project_a)
            .first()
            .and_then(|entry| match entry {
                VisitedDocument::Project { path, .. } => Some(path.clone()),
                _ => None,
            })
            .unwrap();
        recent
            .retain_for_project(
                &project_a,
                |entry| matches!(entry, VisitedDocument::Project { path, .. } if path == &kept),
            )
            .unwrap();
        assert_eq!(recent.entries(&project_a).len(), 1);
        assert_eq!(recent.entries(&project_b).len(), 1);
        let reloaded = RecentDocuments::load_from(Some(store));
        assert_eq!(reloaded.entries(&project_a).len(), 1);
        assert_eq!(reloaded.entries(&project_b).len(), 1);
    }

    #[test]
    fn recent_workspace_adrs_dedupe_and_prune_with_workspace_file() {
        let temp = TempDir::new("repotics-visited-adrs").unwrap();
        let root = temp.path().canonicalize().unwrap();
        let store = root.join("data/recently-visited.json");
        let mut recent = RecentDocuments::load_from(Some(store.clone()));
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let project = project.canonicalize().unwrap();
        let workspace = project.join("workspace.json");
        write(&workspace, "{}");

        recent
            .record(
                &project,
                VisitedDocument::workspace_adr("workspace.json", "1", "ADR 1", "Workspace"),
            )
            .unwrap();
        recent
            .record(
                &project,
                VisitedDocument::workspace_adr("workspace.json", "1", "ADR 1 updated", "Workspace"),
            )
            .unwrap();
        assert_eq!(recent.entries(&project).len(), 1);
        assert_eq!(
            recent.entries(&project)[0],
            VisitedDocument::workspace_adr("workspace.json", "1", "ADR 1 updated", "Workspace")
        );

        let reloaded = RecentDocuments::load_from(Some(store.clone()));
        assert_eq!(reloaded.entries(&project).len(), 1);
        fs::remove_file(&workspace).unwrap();
        let reloaded = RecentDocuments::load_from(Some(store));
        assert!(reloaded.entries(&project).is_empty());
    }

    #[test]
    fn documentation_split_persists_and_falls_back_to_default() {
        let temp = TempDir::new("repotics-docs-split").unwrap();
        let store = temp.path().join("data/documentation-sidebar.json");
        let mut split = DocumentationSplit::load_from(Some(store.clone()));
        assert_eq!(
            split.recently_visited_share(),
            RECENTLY_VISITED_SHARE_DEFAULT
        );

        split.set_recently_visited_share(0.42).unwrap();
        let reloaded = DocumentationSplit::load_from(Some(store.clone()));
        assert_eq!(reloaded.recently_visited_share(), 0.42);

        for invalid in [0.0, 1.0, -0.2, 1.5, f32::NAN, f32::INFINITY] {
            assert!(split.set_recently_visited_share(invalid).is_err());
        }
        assert_eq!(split.recently_visited_share(), 0.42);

        fs::write(&store, "{not json").unwrap();
        assert_eq!(
            DocumentationSplit::load_from(Some(store.clone())).recently_visited_share(),
            RECENTLY_VISITED_SHARE_DEFAULT
        );
        fs::write(&store, "{\"recently_visited_share\": 1.5}").unwrap();
        assert_eq!(
            DocumentationSplit::load_from(Some(store)).recently_visited_share(),
            RECENTLY_VISITED_SHARE_DEFAULT
        );
    }

    fn tab_label(tab: &VisitedDocument) -> String {
        match tab {
            VisitedDocument::Project { path, .. } => path.clone(),
            VisitedDocument::Workspace { key, .. } => format!("section:{key}"),
            VisitedDocument::WorkspaceAdr { key, .. } => format!("adr:{key}"),
        }
    }

    #[test]
    fn closable_tabs_persist_close_defaults_reopen_and_prune() {
        let temp = TempDir::new("repotics-tabs").unwrap();
        let root = temp.path().canonicalize().unwrap();
        let store = root.join("data/closable-tabs.json");
        let project = root.join("project");
        fs::create_dir_all(project.join("docs")).unwrap();
        let project = project.canonicalize().unwrap();
        write(&project.join("README.md"), "# Readme\n");
        write(&project.join("GLOSSARY.md"), "# Glossary\n");
        write(&project.join("docs/guide.md"), "# Guide\n");
        write(&project.join("workspace.json"), "{}");

        let readme = VisitedDocument::project("README.md", "Repotics");
        let guide = VisitedDocument::project("docs/guide.md", "Guide");
        let workspace =
            VisitedDocument::workspace("workspace.json", "section:0", "Overview", "Workspace");
        let mut tabs = ClosableTabs::load_from(Some(store.clone()));
        assert!(tabs.tabs(&project).is_empty());

        tabs.add_tab(&project, readme.clone()).unwrap();
        tabs.add_tab(&project, guide.clone()).unwrap();
        tabs.add_tab(&project, workspace.clone()).unwrap();
        assert_eq!(
            tabs.tabs(&project).to_vec(),
            vec![readme.clone(), guide.clone(), workspace.clone()]
        );
        tabs.add_tab(&project, readme.clone()).unwrap();
        assert_eq!(tabs.tabs(&project).len(), 3);

        tabs.close_tab(&project, &readme, Some("README.md".into()))
            .unwrap();
        assert_eq!(
            tabs.tabs(&project).to_vec(),
            vec![guide.clone(), workspace.clone()]
        );
        assert!(tabs.is_default_closed(&project, "README.md"));
        assert!(!tabs.is_default_closed(&project, "GLOSSARY.md"));

        let mut reloaded = ClosableTabs::load_from(Some(store.clone()));
        assert_eq!(
            reloaded.tabs(&project).to_vec(),
            vec![guide.clone(), workspace.clone()]
        );
        assert!(reloaded.is_default_closed(&project, "README.md"));

        reloaded.add_tab(&project, readme.clone()).unwrap();
        assert_eq!(
            reloaded.tabs(&project).to_vec(),
            vec![guide.clone(), workspace.clone(), readme.clone()]
        );
        assert!(!reloaded.is_default_closed(&project, "README.md"));

        reloaded.close_tab(&project, &guide, None).unwrap();
        assert_eq!(
            reloaded.tabs(&project).to_vec(),
            vec![workspace.clone(), readme.clone()]
        );
        assert!(!reloaded.is_default_closed(&project, "docs/guide.md"));

        fs::remove_file(project.join("workspace.json")).unwrap();
        let reloaded = ClosableTabs::load_from(Some(store.clone()));
        assert_eq!(reloaded.tabs(&project).to_vec(), vec![readme.clone()]);

        fs::remove_file(project.join("README.md")).unwrap();
        let reloaded = ClosableTabs::load_from(Some(store));
        assert!(reloaded.tabs(&project).is_empty());
        assert!(!reloaded.is_default_closed(&project, "README.md"));
    }

    #[test]
    fn default_closable_tabs_keep_order_closed_state_and_reopened_position() {
        let present = |path: &str| path == "README.md" || path == "GLOSSARY.md";
        let title = |path: &str| path.to_string();
        let (tabs, closed) = sync_default_closable_tabs(Vec::new(), Vec::new(), present, title);
        assert_eq!(
            tabs.iter().map(tab_label).collect::<Vec<_>>(),
            vec!["README.md", "GLOSSARY.md"]
        );
        assert!(closed.is_empty());

        let (tabs, closed) = sync_default_closable_tabs(
            Vec::new(),
            vec!["README.md".into(), "other.md".into()],
            present,
            title,
        );
        assert_eq!(
            tabs.iter().map(tab_label).collect::<Vec<_>>(),
            vec!["GLOSSARY.md"]
        );
        assert_eq!(closed, vec!["README.md"]);

        let guide = VisitedDocument::project("docs/guide.md", "Guide");
        let (tabs, _) = sync_default_closable_tabs(vec![guide.clone()], Vec::new(), present, title);
        assert_eq!(
            tabs.iter().map(tab_label).collect::<Vec<_>>(),
            vec!["README.md", "GLOSSARY.md", "docs/guide.md"]
        );

        let readme = VisitedDocument::project("README.md", "Readme");
        let only_readme = |path: &str| path == "README.md";
        let (tabs, _) = sync_default_closable_tabs(
            vec![guide.clone(), readme.clone()],
            Vec::new(),
            only_readme,
            title,
        );
        assert_eq!(
            tabs.iter().map(tab_label).collect::<Vec<_>>(),
            vec!["docs/guide.md", "README.md"]
        );
    }

    #[test]
    fn recent_documents_sticky_entries_never_move_and_avoid_ordinary_cap() {
        let temp = TempDir::new("repotics-sticky").unwrap();
        let root = temp.path().canonicalize().unwrap();
        let store = root.join("data/recently-visited.json");
        let project = root.join("project");
        fs::create_dir_all(project.join("docs")).unwrap();
        let project = project.canonicalize().unwrap();
        let mut recent = RecentDocuments::load_from(Some(store.clone()));

        for index in 0..20 {
            let path = format!("docs/doc-{index}.md");
            write(&project.join(&path), "# Doc\n");
            recent
                .record(
                    &project,
                    VisitedDocument::project(path, format!("Doc {index}")),
                )
                .unwrap();
        }
        assert_eq!(recent.entries(&project).len(), VISITED_LIMIT);

        write(&project.join("sticky.md"), "# Sticky\n");
        let sticky = VisitedDocument::project("sticky.md", "Sticky");
        recent
            .ensure_sticky_entry(&project, sticky.clone())
            .unwrap();
        assert_eq!(recent.entries(&project)[0], sticky);
        assert_eq!(recent.entries(&project).len(), VISITED_LIMIT + 1);

        recent
            .record_preserving(
                &project,
                VisitedDocument::project("sticky.md", "Changed"),
                std::slice::from_ref(&sticky),
            )
            .unwrap();
        assert_eq!(recent.entries(&project)[0], sticky);
        assert_eq!(recent.entries(&project).len(), VISITED_LIMIT + 1);

        write(&project.join("extra.md"), "# Extra\n");
        let extra = VisitedDocument::project("extra.md", "Extra");
        recent
            .record_preserving(&project, extra.clone(), std::slice::from_ref(&sticky))
            .unwrap();
        assert_eq!(recent.entries(&project)[0], extra);
        assert_eq!(recent.entries(&project).len(), VISITED_LIMIT + 1);
        assert!(
            recent
                .entries(&project)
                .iter()
                .any(|entry| entry == &sticky)
        );
        assert!(!recent.entries(&project).iter().any(
            |entry| matches!(entry, VisitedDocument::Project { path, .. } if path == "docs/doc-0.md")
        ));

        let before = recent
            .entries(&project)
            .iter()
            .position(|entry| {
                matches!(entry, VisitedDocument::Project { path, .. } if path == "docs/doc-10.md")
            })
            .unwrap();
        let updated = VisitedDocument::project("docs/doc-10.md", "Doc 10 updated");
        recent
            .ensure_sticky_entry(&project, updated.clone())
            .unwrap();
        assert_eq!(recent.entries(&project)[before], updated);
        assert_eq!(
            recent.entries(&project).iter().position(|entry| {
                matches!(entry, VisitedDocument::Project { path, .. } if path == "docs/doc-10.md")
            }),
            Some(before)
        );

        let reloaded = RecentDocuments::load_from(Some(store));
        assert_eq!(reloaded.entries(&project).len(), VISITED_LIMIT + 1);
    }

    #[cfg(unix)]
    #[test]
    fn launches_editor_with_quoted_command_path_and_parent_cwd() {
        use std::os::unix::fs::PermissionsExt;

        let temp = TempDir::new("repotics-editor").unwrap();
        let root = temp.path().canonicalize().unwrap();
        let docs = root.join("docs");
        fs::create_dir_all(&docs).unwrap();
        let file = docs.join("guide one.md");
        write(&file, "# Guide\n");
        let recorded = root.join("recorded.txt");
        let editor_dir = root.join("my editor");
        fs::create_dir_all(&editor_dir).unwrap();
        let script = editor_dir.join("fake editor");
        write(
            &script,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$PWD\" \"$@\" > '{}'\n",
                recorded.display()
            ),
        );
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let editor = format!("'{}'", script.display());
        let mut child = spawn_editor(&editor, &file).unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(
            fs::read_to_string(&recorded).unwrap(),
            format!(
                "{}\n{}\n",
                docs.canonicalize().unwrap().display(),
                file.canonicalize().unwrap().display()
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn exports_dsl_through_configured_command() {
        use std::os::unix::fs::PermissionsExt;

        let temp = TempDir::new("repotics-dsl").unwrap();

        let dsl = temp.path().join("architecture/workspace.dsl");
        write(&dsl, "workspace { }");
        let script = temp.path().join("fake-structurizr");
        write(
            &script,
            "#!/bin/sh\n\
             out=\"\"\n\
             while [ $# -gt 0 ]; do\n\
               case \"$1\" in -o) shift; out=\"$1\";; esac\n\
               shift\n\
             done\n\
             mkdir -p \"$out\"\n\
             printf '{\"name\":\"Converted\"}' > \"$out/workspace.json\"\n",
        );
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let (workspace, kind) =
            load_workspace_with_cli(&dsl, Some(script.into_os_string())).unwrap();
        assert_eq!(kind, WorkspaceKind::Dsl);
        assert_eq!(workspace.workspace.name, "Converted");

        let failing = temp.path().join("failing-structurizr");
        write(&failing, "#!/bin/sh\necho boom >&2\nexit 3\n");
        fs::set_permissions(&failing, fs::Permissions::from_mode(0o755)).unwrap();
        let error = load_workspace_with_cli(&dsl, Some(failing.into_os_string()))
            .unwrap_err()
            .to_string();
        assert!(error.contains("boom"), "unexpected error: {error}");
    }
}
