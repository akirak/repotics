//! Per-project SQLite index and filtered project-file discovery.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow};
use ely_gpui_component::navigation::fuzzy;
use ignore::WalkBuilder;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::{document, model::LoadedWorkspace, project};

const SCHEMA_VERSION: i64 = 2;
const CACHE_DIRECTORY: &str = "project-cache";
const FORCED_SKIPPED_DIRECTORIES: &[&str] = &["target", "node_modules", ".git"];

/// The role of one project file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectFileKind {
    File,
    Document,
    Adr,
    Workspace,
}

impl ProjectFileKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Document => "document",
            Self::Adr => "adr",
            Self::Workspace => "workspace",
        }
    }

    fn from_str(value: &str) -> Self {
        match value {
            "document" => Self::Document,
            "adr" => Self::Adr,
            "workspace" => Self::Workspace,
            _ => Self::File,
        }
    }
}

/// Size and modification time of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fingerprint {
    pub size: u64,
    pub modified_ns: i64,
}

/// One file in the project index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub path: String,
    pub kind: ProjectFileKind,
    pub title: String,
    pub adr_number: Option<String>,
    pub fingerprint: Fingerprint,
}

/// One workspace object that Quick open can open directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceObjectKind {
    View,
    Documentation,
    Decision,
}

impl WorkspaceObjectKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Documentation => "documentation",
            Self::Decision => "decision",
        }
    }

    fn from_str(value: &str) -> Self {
        match value {
            "documentation" => Self::Documentation,
            "decision" => Self::Decision,
            _ => Self::View,
        }
    }
}

/// One cached workspace object entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceObject {
    pub workspace_path: String,
    pub kind: WorkspaceObjectKind,
    pub object_key: String,
    pub title: String,
    pub detail: String,
}

/// Workspace objects held in memory for a workspace loaded this session.
#[derive(Debug, Clone)]
pub struct SessionWorkspace {
    pub workspace: PathBuf,
    pub fingerprint: Fingerprint,
    pub objects: Vec<WorkspaceObject>,
}

/// The searchable contents of one project.
#[derive(Debug, Clone, Default)]
pub struct ProjectSnapshot {
    pub files: Vec<ProjectFile>,
    pub workspace_objects: Vec<WorkspaceObject>,
}

impl ProjectSnapshot {
    /// Non-ADR project documents, in relative-path order.
    pub fn project_documents(&self) -> Vec<&ProjectFile> {
        self.files
            .iter()
            .filter(|file| file.kind == ProjectFileKind::Document)
            .collect()
    }

    /// Project documents and Project ADRs, in project-relative path order.
    pub fn project_markdown_files(&self) -> Vec<&ProjectFile> {
        self.files
            .iter()
            .filter(|file| matches!(file.kind, ProjectFileKind::Document | ProjectFileKind::Adr))
            .collect()
    }

    /// Project ADRs, numbered ones descending by number then by path.
    pub fn project_adrs(&self) -> Vec<&ProjectFile> {
        let mut adrs: Vec<&ProjectFile> = self
            .files
            .iter()
            .filter(|file| file.kind == ProjectFileKind::Adr)
            .collect();
        adrs.sort_by(|left, right| match (&left.adr_number, &right.adr_number) {
            (Some(left_number), Some(right_number)) => numeric_text(right_number)
                .cmp(&numeric_text(left_number))
                .then_with(|| left.path.cmp(&right.path)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => left.path.cmp(&right.path),
        });
        adrs
    }

    pub fn file(&self, path: &str) -> Option<&ProjectFile> {
        self.files.iter().find(|file| file.path == path)
    }
}

fn numeric_text(value: &str) -> u64 {
    value.trim_start_matches('0').parse().unwrap_or(0)
}

/// One Quick open result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickOpenItem {
    File(ProjectFile),
    WorkspaceObject(WorkspaceObject),
}

/// Filters files and workspace objects with the palette's fuzzy scoring.
pub fn quick_open_items(snapshot: &ProjectSnapshot, query: &str) -> Vec<QuickOpenItem> {
    let query = query.trim();
    if query.is_empty() {
        return snapshot
            .files
            .iter()
            .cloned()
            .map(QuickOpenItem::File)
            .chain(
                snapshot
                    .workspace_objects
                    .iter()
                    .cloned()
                    .map(QuickOpenItem::WorkspaceObject),
            )
            .collect();
    }

    let mut ranked: Vec<(usize, i32, QuickOpenItem)> = Vec::new();
    let mut order = 0;
    for file in &snapshot.files {
        let name = Path::new(&file.path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&file.path);
        let candidates = [name, file.path.as_str(), file.title.as_str()];
        if let Some(score) = best_score(query, &candidates) {
            ranked.push((order, score, QuickOpenItem::File(file.clone())));
        }
        order += 1;
    }
    for object in &snapshot.workspace_objects {
        let candidates = [
            object.title.as_str(),
            object.object_key.as_str(),
            object.detail.as_str(),
            object.workspace_path.as_str(),
        ];
        if let Some(score) = best_score(query, &candidates) {
            ranked.push((order, score, QuickOpenItem::WorkspaceObject(object.clone())));
        }
        order += 1;
    }
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    ranked.into_iter().map(|(_, _, item)| item).collect()
}

fn best_score(query: &str, candidates: &[&str]) -> Option<i32> {
    candidates
        .iter()
        .filter_map(|candidate| fuzzy(query, candidate).map(|fit| fit.score))
        .max()
}

/// A project's SQLite index handle.
#[derive(Debug, Clone)]
pub struct ProjectIndex {
    db_path: PathBuf,
    project: PathBuf,
}

impl ProjectIndex {
    /// The index location under the XDG data directory.
    pub fn for_project(project: &Path) -> Result<Self> {
        let data =
            project::data_dir().ok_or_else(|| anyhow!("No XDG data directory is available"))?;
        Ok(Self::in_data_dir(&data, project))
    }

    /// An index in the given data directory, used by tests and path injection.
    pub fn in_data_dir(data_dir: &Path, project: &Path) -> Self {
        Self {
            db_path: cache_db_path_in(data_dir, project),
            project: project.to_path_buf(),
        }
    }

    #[cfg(test)]
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn connection(&self) -> Result<Connection> {
        open_or_rebuild_at(&self.db_path, &self.project)
    }

    /// Reads the current cached snapshot without walking the project.
    pub fn load_snapshot(&self) -> Result<ProjectSnapshot> {
        let connection = self.connection()?;
        read_snapshot(&connection)
    }

    /// Walks the project, updates file metadata, and returns a fresh snapshot.
    pub fn refresh(&self) -> Result<ProjectSnapshot> {
        let mut connection = self.connection()?;
        refresh_with_connection(&mut connection, &self.project)
    }

    /// Stores workspace objects and refreshes the project file index.
    pub fn index_workspace_and_refresh(
        &self,
        workspace_file: &Path,
        objects: &[WorkspaceObject],
        fingerprint: Fingerprint,
    ) -> Result<ProjectSnapshot> {
        let mut connection = self.connection()?;
        store_workspace_objects(
            &mut connection,
            &self.project,
            workspace_file,
            objects,
            fingerprint,
        )?;
        refresh_with_connection(&mut connection, &self.project)
    }
}

/// The deterministic SQLite path for a project under a data directory.
pub fn cache_db_path_in(data_dir: &Path, project: &Path) -> PathBuf {
    let digest = Sha256::digest(project.as_os_str().as_encoded_bytes());
    data_dir
        .join("repotics")
        .join(CACHE_DIRECTORY)
        .join(format!("{digest:x}.sqlite"))
}

/// Removes index databases whose recorded project directory no longer exists.
pub fn prune_orphans(data_dir: &Path) {
    let directory = data_dir.join("repotics").join(CACHE_DIRECTORY);
    let Ok(entries) = fs::read_dir(&directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("sqlite") {
            continue;
        }
        match orphan_project_path(&path) {
            Ok(Some(project)) => {
                if let Err(error) = remove_cache_files(&path) {
                    log::warn!(
                        "Could not prune project index for {}: {error:#}",
                        project.display()
                    );
                }
            }
            Ok(None) => {}
            Err(error) => log::debug!(
                "Skipping unreadable project index {}: {error:#}",
                path.display()
            ),
        }
    }
}

/// Prunes orphan indexes in the application's XDG data directory.
pub fn prune_application_orphans() {
    if let Some(data) = project::data_dir() {
        prune_orphans(&data);
    }
}

fn orphan_project_path(db: &Path) -> Result<Option<PathBuf>> {
    let connection = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let stored: Option<String> = connection
        .query_row(
            "SELECT value FROM metadata WHERE key = 'project_path'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(stored
        .map(PathBuf::from)
        .filter(|project| !project.is_dir()))
}

fn cache_sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_cache_files(db: &Path) -> Result<()> {
    for path in [
        db.to_path_buf(),
        cache_sidecar(db, "-journal"),
        cache_sidecar(db, "-wal"),
        cache_sidecar(db, "-shm"),
    ] {
        if path.exists() {
            fs::remove_file(&path)
                .with_context(|| format!("Removing project index file {}", path.display()))?;
        }
    }
    Ok(())
}

fn open_or_rebuild_at(db: &Path, project: &Path) -> Result<Connection> {
    if let Some(parent) = db.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Creating project index directory {}", parent.display()))?;
    }
    match open_existing(db, project) {
        Ok(connection) => Ok(connection),
        Err(first) => {
            remove_cache_files(db).with_context(|| {
                format!("Rebuilding project index {} after {first:#}", db.display())
            })?;
            open_existing(db, project)
                .with_context(|| format!("Opening project index {} after rebuild", db.display()))
        }
    }
}

fn open_existing(db: &Path, project: &Path) -> Result<Connection> {
    let mut connection = Connection::open(db)?;
    connection.busy_timeout(Duration::from_millis(500))?;
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version != SCHEMA_VERSION {
        rebuild_schema(&mut connection, project)?;
        return Ok(connection);
    }
    let stored: Option<String> = connection
        .query_row(
            "SELECT value FROM metadata WHERE key = 'project_path'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if stored.as_deref() != Some(project.to_string_lossy().as_ref()) {
        rebuild_schema(&mut connection, project)?;
    }
    Ok(connection)
}

fn rebuild_schema(connection: &mut Connection, project: &Path) -> Result<()> {
    connection.execute_batch(
        "DROP TABLE IF EXISTS workspace_objects;
         DROP TABLE IF EXISTS files;
         DROP TABLE IF EXISTS metadata;
         CREATE TABLE metadata (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );
         CREATE TABLE files (
             path TEXT PRIMARY KEY,
             kind TEXT NOT NULL,
             size INTEGER NOT NULL,
             modified_ns INTEGER NOT NULL,
             title TEXT NOT NULL,
             adr_number TEXT
         );
         CREATE TABLE workspace_objects (
             workspace_path TEXT NOT NULL,
             kind TEXT NOT NULL,
             object_key TEXT NOT NULL,
             title TEXT NOT NULL,
             detail TEXT NOT NULL,
             source_size INTEGER NOT NULL,
             source_modified_ns INTEGER NOT NULL,
             PRIMARY KEY (workspace_path, kind, object_key)
         );
         PRAGMA user_version = 2;",
    )?;
    connection.execute(
        "INSERT INTO metadata (key, value) VALUES ('project_path', ?1)",
        params![project.to_string_lossy()],
    )?;
    Ok(())
}

fn refresh_with_connection(connection: &mut Connection, project: &Path) -> Result<ProjectSnapshot> {
    refresh_files(connection, project)?;
    read_snapshot(connection)
}

fn read_snapshot(connection: &Connection) -> Result<ProjectSnapshot> {
    let mut files = Vec::new();
    {
        let mut statement = connection.prepare(
            "SELECT path, kind, size, modified_ns, title, adr_number
             FROM files ORDER BY path",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let path: String = row.get(0)?;
            let kind = ProjectFileKind::from_str(&row.get::<_, String>(1)?);
            let size = row.get::<_, i64>(2)?.max(0) as u64;
            let modified_ns: i64 = row.get(3)?;
            let title: String = row.get(4)?;
            let adr_number: Option<String> = row.get(5)?;
            files.push(ProjectFile {
                path,
                kind,
                title,
                adr_number,
                fingerprint: Fingerprint { size, modified_ns },
            });
        }
    }
    let fingerprints: HashMap<String, Fingerprint> = files
        .iter()
        .map(|file| (file.path.clone(), file.fingerprint))
        .collect();

    let mut workspace_objects = Vec::new();
    {
        let mut statement = connection.prepare(
            "SELECT workspace_path, kind, object_key, title, detail,
                    source_size, source_modified_ns
             FROM workspace_objects",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let workspace_path: String = row.get(0)?;
            let Some(file) = fingerprints.get(&workspace_path) else {
                continue;
            };
            let source_size = row.get::<_, i64>(5)?.max(0) as u64;
            let source_modified_ns: i64 = row.get(6)?;
            if file.size != source_size || file.modified_ns != source_modified_ns {
                continue;
            }
            workspace_objects.push(WorkspaceObject {
                workspace_path,
                kind: WorkspaceObjectKind::from_str(&row.get::<_, String>(1)?),
                object_key: row.get(2)?,
                title: row.get(3)?,
                detail: row.get(4)?,
            });
        }
    }
    sort_workspace_objects(&mut workspace_objects);
    Ok(ProjectSnapshot {
        files,
        workspace_objects,
    })
}

#[derive(Debug, Clone)]
struct DiscoveredFile {
    path: String,
    absolute: PathBuf,
    kind: ProjectFileKind,
    fingerprint: Fingerprint,
}

#[derive(Debug, Clone)]
struct ExistingFile {
    kind: ProjectFileKind,
    size: u64,
    modified_ns: i64,
    title: String,
    adr_number: Option<String>,
}

fn refresh_files(connection: &mut Connection, project: &Path) -> Result<()> {
    let existing = load_existing_files(connection)?;
    let discovered = discover_project_files(project);
    let mut seen = HashSet::new();
    let mut upserts: Vec<(ProjectFile, bool)> = Vec::new();

    for discovered in discovered {
        let reused = existing.get(&discovered.path).filter(|old| {
            old.kind == discovered.kind
                && old.size == discovered.fingerprint.size
                && old.modified_ns == discovered.fingerprint.modified_ns
        });
        let (title, adr_number) = match reused {
            Some(old) => (old.title.clone(), old.adr_number.clone()),
            None if matches!(
                discovered.kind,
                ProjectFileKind::Document | ProjectFileKind::Adr
            ) =>
            {
                read_markdown_metadata(&discovered.absolute, &discovered.path, discovered.kind)
            }
            None => (String::new(), None),
        };
        let file = ProjectFile {
            path: discovered.path.clone(),
            kind: discovered.kind,
            title,
            adr_number,
            fingerprint: discovered.fingerprint,
        };
        let changed = existing.get(&discovered.path).is_none_or(|old| {
            old.kind != file.kind
                || old.size != file.fingerprint.size
                || old.modified_ns != file.fingerprint.modified_ns
                || old.title != file.title
                || old.adr_number != file.adr_number
        });
        if changed {
            upserts.push((file, true));
        }
        seen.insert(discovered.path);
    }

    let transaction = connection.transaction()?;
    for (file, _) in upserts {
        transaction.execute(
            "INSERT INTO files (path, kind, size, modified_ns, title, adr_number)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(path) DO UPDATE SET
                 kind = excluded.kind,
                 size = excluded.size,
                 modified_ns = excluded.modified_ns,
                 title = excluded.title,
                 adr_number = excluded.adr_number",
            params![
                file.path,
                file.kind.as_str(),
                file.fingerprint.size as i64,
                file.fingerprint.modified_ns,
                file.title,
                file.adr_number,
            ],
        )?;
    }
    for path in existing.keys() {
        if !seen.contains(path) {
            transaction.execute("DELETE FROM files WHERE path = ?1", params![path])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

fn load_existing_files(connection: &Connection) -> Result<HashMap<String, ExistingFile>> {
    let mut existing = HashMap::new();
    let mut statement =
        connection.prepare("SELECT path, kind, size, modified_ns, title, adr_number FROM files")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        existing.insert(
            row.get(0)?,
            ExistingFile {
                kind: ProjectFileKind::from_str(&row.get::<_, String>(1)?),
                size: row.get::<_, i64>(2)?.max(0) as u64,
                modified_ns: row.get(3)?,
                title: row.get(4)?,
                adr_number: row.get(5)?,
            },
        );
    }
    Ok(existing)
}

fn store_workspace_objects(
    connection: &mut Connection,
    project: &Path,
    workspace_file: &Path,
    objects: &[WorkspaceObject],
    fingerprint: Fingerprint,
) -> Result<()> {
    let workspace_path = path_key(project, workspace_file);
    let transaction = connection.transaction()?;
    transaction.execute(
        "INSERT INTO files (path, kind, size, modified_ns, title, adr_number)
         VALUES (?1, 'workspace', ?2, ?3, '', NULL)
         ON CONFLICT(path) DO UPDATE SET
             kind = 'workspace',
             size = excluded.size,
             modified_ns = excluded.modified_ns",
        params![
            workspace_path,
            fingerprint.size as i64,
            fingerprint.modified_ns,
        ],
    )?;
    transaction.execute(
        "DELETE FROM workspace_objects WHERE workspace_path = ?1",
        params![workspace_path],
    )?;
    for object in objects {
        transaction.execute(
            "INSERT INTO workspace_objects
                (workspace_path, kind, object_key, title, detail, source_size, source_modified_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                object.workspace_path,
                object.kind.as_str(),
                object.object_key,
                object.title,
                object.detail,
                fingerprint.size as i64,
                fingerprint.modified_ns,
            ],
        )?;
    }
    transaction.commit()?;
    Ok(())
}

/// Builds workspace object entries from a successfully loaded workspace.
pub fn workspace_objects_for(
    project: &Path,
    workspace_file: &Path,
    workspace: &LoadedWorkspace,
) -> Vec<WorkspaceObject> {
    let workspace_path = path_key(project, workspace_file);
    let mut objects = Vec::new();
    for view in &workspace.views {
        objects.push(WorkspaceObject {
            workspace_path: workspace_path.clone(),
            kind: WorkspaceObjectKind::View,
            object_key: view.key.clone(),
            title: view.title.clone(),
            detail: view.view_type.label().to_string(),
        });
    }
    for section in &workspace.sections {
        objects.push(WorkspaceObject {
            workspace_path: workspace_path.clone(),
            kind: WorkspaceObjectKind::Documentation,
            object_key: section.key.clone(),
            title: section.title.clone(),
            detail: section.scope_label.clone(),
        });
    }
    for decision in &workspace.decisions {
        objects.push(WorkspaceObject {
            workspace_path: workspace_path.clone(),
            kind: WorkspaceObjectKind::Decision,
            object_key: decision.key.clone(),
            title: decision.title.clone(),
            detail: format!("ADR {} · {}", decision.number, decision.scope_label),
        });
    }
    sort_workspace_objects(&mut objects);
    objects
}

/// Merges session workspace objects into a snapshot, keeping only fresh fingerprints.
pub fn merge_session_objects(
    snapshot: &mut ProjectSnapshot,
    project: &Path,
    sessions: &[SessionWorkspace],
) {
    for session in sessions {
        if file_fingerprint(&session.workspace) != Some(session.fingerprint) {
            continue;
        }
        let key = path_key(project, &session.workspace);
        if let Some(file) = snapshot.files.iter_mut().find(|file| file.path == key) {
            file.kind = ProjectFileKind::Workspace;
            file.fingerprint = session.fingerprint;
        } else {
            snapshot.files.push(ProjectFile {
                path: key.clone(),
                kind: ProjectFileKind::Workspace,
                title: String::new(),
                adr_number: None,
                fingerprint: session.fingerprint,
            });
        }
        snapshot
            .workspace_objects
            .retain(|object| object.workspace_path != key);
        snapshot
            .workspace_objects
            .extend(session.objects.iter().cloned());
    }
    snapshot
        .files
        .sort_by(|left, right| left.path.cmp(&right.path));
    sort_workspace_objects(&mut snapshot.workspace_objects);
}

fn sort_workspace_objects(objects: &mut [WorkspaceObject]) {
    objects.sort_by(|left, right| {
        left.workspace_path
            .cmp(&right.workspace_path)
            .then_with(|| {
                left.title
                    .to_ascii_lowercase()
                    .cmp(&right.title.to_ascii_lowercase())
            })
            .then_with(|| left.kind.as_str().cmp(right.kind.as_str()))
            .then_with(|| left.object_key.cmp(&right.object_key))
    });
}

fn read_markdown_metadata(
    path: &Path,
    filename: &str,
    kind: ProjectFileKind,
) -> (String, Option<String>) {
    let content = fs::read_to_string(path).unwrap_or_default();
    let parts = document::parse_document(&content, None, filename);
    let adr_number = (kind == ProjectFileKind::Adr)
        .then(|| {
            parts
                .front_matter
                .adr
                .as_deref()
                .map(str::trim)
                .filter(|number| !number.is_empty())
                .map(str::to_string)
                .or_else(|| document::adr_number(filename))
        })
        .flatten();
    (parts.title, adr_number)
}

/// Discovers filtered project files and reads metadata without touching SQLite.
pub fn scan_project_snapshot(project: &Path) -> ProjectSnapshot {
    let files = discover_project_files(project)
        .into_iter()
        .map(|discovered| {
            let (title, adr_number) = if matches!(
                discovered.kind,
                ProjectFileKind::Document | ProjectFileKind::Adr
            ) {
                read_markdown_metadata(&discovered.absolute, &discovered.path, discovered.kind)
            } else {
                (String::new(), None)
            };
            ProjectFile {
                path: discovered.path,
                kind: discovered.kind,
                title,
                adr_number,
                fingerprint: discovered.fingerprint,
            }
        })
        .collect();
    ProjectSnapshot {
        files,
        workspace_objects: Vec::new(),
    }
}

fn discover_project_files(project: &Path) -> Vec<DiscoveredFile> {
    let mut files: BTreeMap<String, DiscoveredFile> = BTreeMap::new();
    let mut builder = WalkBuilder::new(project);
    builder
        .hidden(true)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(false)
        .parents(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            !(entry
                .file_type()
                .is_some_and(|file_type| file_type.is_dir())
                && FORCED_SKIPPED_DIRECTORIES
                    .iter()
                    .any(|skipped| name == *skipped))
        });
    for result in builder.build() {
        let entry = match result {
            Ok(entry) => entry,
            Err(error) => {
                log::warn!("Project walk error: {error}");
                continue;
            }
        };
        if entry
            .file_type()
            .is_none_or(|file_type| !file_type.is_file())
        {
            continue;
        }
        let path = entry.path().to_path_buf();
        let key = path_key(project, &path);
        let kind = if is_markdown_path(&path) {
            if is_adr_path(&key) {
                ProjectFileKind::Adr
            } else {
                ProjectFileKind::Document
            }
        } else {
            ProjectFileKind::File
        };
        if let Some(fingerprint) = file_fingerprint(&path) {
            files.insert(
                key.clone(),
                DiscoveredFile {
                    path: key,
                    absolute: path,
                    kind,
                    fingerprint,
                },
            );
        }
    }

    // Workspace discovery keeps ADR 36's filter and stays independent of `.gitignore`.
    for path in project::discover_workspace_files(project) {
        if let Some(fingerprint) = file_fingerprint(&path) {
            let key = path_key(project, &path);
            files.insert(
                key.clone(),
                DiscoveredFile {
                    path: key,
                    absolute: path,
                    kind: ProjectFileKind::Workspace,
                    fingerprint,
                },
            );
        }
    }
    files.into_values().collect()
}

fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

fn is_adr_path(path_key: &str) -> bool {
    let mut components = Path::new(path_key).components();
    let docs = match components.next() {
        Some(Component::Normal(name)) => name,
        _ => return false,
    };
    let adr = match components.next() {
        Some(Component::Normal(name)) => name,
        _ => return false,
    };
    docs.to_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("docs"))
        && adr
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("adr"))
        && components.next().is_some()
}

/// A project-relative `/`-separated key, or an absolute path when outside the project.
pub fn path_key(project: &Path, path: &Path) -> String {
    if let Ok(relative) = path.strip_prefix(project) {
        let relative = relative.to_string_lossy().replace('\\', "/");
        if !relative.is_empty() {
            return relative;
        }
    }
    path.to_string_lossy().into_owned()
}

/// Resolves an index key back to an absolute path.
pub fn key_path(project: &Path, key: &str) -> PathBuf {
    let path = Path::new(key);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        project.join(path)
    }
}

/// Resolves a local Markdown link relative to the document that carries it.
pub fn resolve_relative_path(source_file: &Path, target: &str) -> Option<PathBuf> {
    let target = Path::new(target);
    let joined = if target.is_absolute() {
        target.to_path_buf()
    } else {
        source_file.parent()?.join(target)
    };
    Some(normalize_path(&joined))
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => output.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = output.pop();
            }
            Component::Normal(_) => output.push(component.as_os_str()),
        }
    }
    output
}

/// A file's current fingerprint.
pub fn file_fingerprint(path: &Path) -> Option<Fingerprint> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified_ns = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    Some(Fingerprint {
        size: metadata.len(),
        modified_ns,
    })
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

    fn temporary_project(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "repotics-index-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    #[test]
    fn discovers_filtered_files_and_classifies_documents_and_adrs() {
        let root = temporary_project("discovery");
        write(
            &root.join(".gitignore"),
            "ignored/\n*.tmp\n!important.tmp\n",
        );
        write(&root.join("docs/.gitignore"), "drafts/\n");
        write(&root.join("docs/drafts/drop.md"), "# Draft\n");
        write(&root.join("README.md"), "# Read me\n");
        write(&root.join(".hidden.md"), "# Hidden\n");
        write(&root.join(".hidden-dir/guide.md"), "# Hidden dir\n");
        write(&root.join("ignored/skip.md"), "# Ignored\n");
        write(&root.join("notes.tmp"), "tmp");
        write(&root.join("important.tmp"), "kept? hidden test no");
        write(
            &root.join("docs/adr/0002-second.md"),
            "---\ntitle: Front second\nadr: 7\n---\n# Second\n",
        );
        write(&root.join("Docs/ADR/0003-third.md"), "# Third\n");
        write(&root.join("ADR/0001-first.MD"), "# First\n");
        write(&root.join("docs/adr/nested/0001-nested.md"), "# Nested\n");
        write(&root.join("notes/adr/0004-other.md"), "# Other\n");
        write(&root.join("target/out.md"), "# Target\n");
        write(&root.join("node_modules/pkg/readme.md"), "# Node\n");
        write(&root.join("workspace.json"), "{}");
        write(&root.join("ignored/workspace.dsl"), "workspace {}");
        write(&root.join("generated.txt"), "generated");

        let snapshot = scan_project_snapshot(&root);
        let paths: Vec<&str> = snapshot
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        assert!(paths.contains(&"README.md"));
        assert!(paths.contains(&"important.tmp"));
        assert!(paths.contains(&"docs/adr/0002-second.md"));
        assert!(paths.contains(&"Docs/ADR/0003-third.md"));
        assert!(paths.contains(&"ADR/0001-first.MD"));
        assert!(paths.contains(&"docs/adr/nested/0001-nested.md"));
        assert!(paths.contains(&"notes/adr/0004-other.md"));
        assert!(paths.contains(&"workspace.json"));
        assert!(paths.contains(&"ignored/workspace.dsl"));
        assert!(!paths.contains(&".hidden.md"));
        assert!(!paths.contains(&".hidden-dir/guide.md"));
        assert!(!paths.contains(&"ignored/skip.md"));
        assert!(!paths.contains(&"docs/drafts/drop.md"));
        assert!(!paths.contains(&"notes.tmp"));
        assert!(!paths.contains(&"target/out.md"));
        assert!(!paths.contains(&"node_modules/pkg/readme.md"));

        let readme = snapshot.file("README.md").unwrap();
        assert_eq!(readme.kind, ProjectFileKind::Document);
        assert_eq!(readme.title, "Read me");
        let first = snapshot.file("ADR/0001-first.MD").unwrap();
        assert_eq!(first.kind, ProjectFileKind::Document);
        assert_eq!(first.title, "First");
        assert_eq!(first.adr_number, None);
        let other = snapshot.file("notes/adr/0004-other.md").unwrap();
        assert_eq!(other.kind, ProjectFileKind::Document);
        let second = snapshot.file("docs/adr/0002-second.md").unwrap();
        assert_eq!(second.kind, ProjectFileKind::Adr);
        assert_eq!(second.title, "Front second");
        assert_eq!(second.adr_number.as_deref(), Some("7"));
        let third = snapshot.file("Docs/ADR/0003-third.md").unwrap();
        assert_eq!(third.kind, ProjectFileKind::Adr);
        assert_eq!(third.title, "Third");
        assert_eq!(third.adr_number.as_deref(), Some("0003"));
        let nested = snapshot.file("docs/adr/nested/0001-nested.md").unwrap();
        assert_eq!(nested.kind, ProjectFileKind::Adr);
        assert_eq!(nested.title, "Nested");
        let workspace = snapshot.file("workspace.json").unwrap();
        assert_eq!(workspace.kind, ProjectFileKind::Workspace);

        let adrs: Vec<&str> = snapshot
            .project_adrs()
            .into_iter()
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(
            adrs,
            vec![
                "docs/adr/0002-second.md",
                "Docs/ADR/0003-third.md",
                "docs/adr/nested/0001-nested.md",
            ]
        );
    }

    #[test]
    fn index_persists_files_and_filters_stale_workspace_objects() {
        let project = temporary_project("persist");
        let data = project.join("data");
        let workspace_file = project.join("workspace.json");
        write(&workspace_file, "{}");
        write(&project.join("docs/guide.md"), "# Guide\n\nText\n");
        let index = ProjectIndex::in_data_dir(&data, &project);
        let snapshot = index.refresh().unwrap();
        assert!(snapshot.file("workspace.json").is_some());
        assert!(snapshot.file("docs/guide.md").is_some());

        let fingerprint = file_fingerprint(&workspace_file).unwrap();
        let objects = vec![WorkspaceObject {
            workspace_path: "workspace.json".into(),
            kind: WorkspaceObjectKind::View,
            object_key: "Containers".into(),
            title: "Containers".into(),
            detail: "Container".into(),
        }];
        let snapshot = index
            .index_workspace_and_refresh(&workspace_file, &objects, fingerprint)
            .unwrap();
        assert_eq!(snapshot.workspace_objects.len(), 1);

        write(&workspace_file, "{\"changed\": true}");
        let stale = index.refresh().unwrap();
        assert!(stale.workspace_objects.is_empty());
    }

    #[test]
    fn quick_open_filters_files_and_objects_and_keeps_empty_order() {
        let snapshot = ProjectSnapshot {
            files: vec![
                ProjectFile {
                    path: "README.md".into(),
                    kind: ProjectFileKind::Document,
                    title: "Read me".into(),
                    adr_number: None,
                    fingerprint: Fingerprint::default(),
                },
                ProjectFile {
                    path: "src/main.rs".into(),
                    kind: ProjectFileKind::File,
                    title: String::new(),
                    adr_number: None,
                    fingerprint: Fingerprint::default(),
                },
            ],
            workspace_objects: vec![WorkspaceObject {
                workspace_path: "workspace.json".into(),
                kind: WorkspaceObjectKind::View,
                object_key: "Containers".into(),
                title: "Containers".into(),
                detail: "Container".into(),
            }],
        };
        let all = quick_open_items(&snapshot, "");
        assert!(matches!(&all[0], QuickOpenItem::File(file) if file.path == "README.md"));
        assert!(matches!(&all[1], QuickOpenItem::File(file) if file.path == "src/main.rs"));
        assert!(
            matches!(&all[2], QuickOpenItem::WorkspaceObject(object) if object.title == "Containers")
        );

        let readme = quick_open_items(&snapshot, "readme");
        assert_eq!(readme.len(), 1);
        assert!(matches!(&readme[0], QuickOpenItem::File(file) if file.path == "README.md"));
        let view = quick_open_items(&snapshot, "cont");
        assert!(
            matches!(&view[0], QuickOpenItem::WorkspaceObject(object) if object.object_key == "Containers")
        );
    }

    #[test]
    fn workspace_objects_cover_views_docs_decisions_and_session_merge() {
        let project = temporary_project("objects");
        let workspace_file = project.join("workspace.json");
        write(&workspace_file, "{}");
        let workspace = LoadedWorkspace::from_text(
            workspace_file.clone(),
            r##"{
                "name": "Example",
                "model": {
                    "softwareSystems": [{"id": "2", "name": "Shop", "tags": "Element,Software System"}]
                },
                "views": {
                    "systemContextViews": [{
                        "key": "Context", "description": "Context view",
                        "softwareSystemId": "2", "elements": [{"id": "2", "x": 0, "y": 0}]
                    }]
                },
                "documentation": {
                    "sections": [{"filename": "01-intro.md", "order": 1, "content": "# Intro\n\nHello."}],
                    "decisions": [{"id": "1", "title": "Use rust", "status": "Accepted", "content": "# 1. Use rust"}]
                }
            }"##,
        )
        .unwrap();
        let objects = workspace_objects_for(&project, &workspace_file, &workspace);
        assert!(objects.iter().any(|object| {
            object.kind == WorkspaceObjectKind::View && object.object_key == "Context"
        }));
        assert!(
            objects
                .iter()
                .any(|object| object.kind == WorkspaceObjectKind::Documentation
                    && object.title == "Intro")
        );
        assert!(objects.iter().any(
            |object| object.kind == WorkspaceObjectKind::Decision && object.title == "Use rust"
        ));

        let fingerprint = file_fingerprint(&workspace_file).unwrap();
        let mut snapshot = ProjectSnapshot::default();
        let sessions = vec![SessionWorkspace {
            workspace: workspace_file.clone(),
            fingerprint,
            objects: objects.clone(),
        }];
        merge_session_objects(&mut snapshot, &project, &sessions);
        assert!(snapshot.file("workspace.json").is_some());
        assert_eq!(snapshot.workspace_objects.len(), objects.len());
    }

    #[test]
    fn cache_path_prunes_missing_projects_and_rebuilds_corruption() {
        let root = temporary_project("cache");
        let data = root.join("data");
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let project = project.canonicalize().unwrap();
        let index = ProjectIndex::in_data_dir(&data, &project);
        index.refresh().unwrap();
        let db_path = index.db_path().to_path_buf();
        assert!(db_path.starts_with(data.join("repotics/project-cache")));
        fs::write(&db_path, "not sqlite").unwrap();
        let snapshot = index.refresh().unwrap();
        assert!(snapshot.files.is_empty());

        let gone = root.join("gone");
        fs::create_dir_all(&gone).unwrap();
        let gone = gone.canonicalize().unwrap();
        let gone_index = ProjectIndex::in_data_dir(&data, &gone);
        gone_index.refresh().unwrap();
        fs::remove_dir_all(&gone).unwrap();
        prune_orphans(&data);
        assert!(!gone_index.db_path().exists());
        assert!(db_path.exists());
    }
}
