//! Per-user Linear project associations and issue-fetch freshness, stored in XDG
//! data keyed by canonical Project path.

use std::{
    collections::BTreeMap,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::project::{canonical_project, data_dir, project_store_key};

/// One association from a Repotics Project to a Linear project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearProjectAssociation {
    pub workspace_id: String,
    pub project_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectLinearState {
    #[serde(default)]
    associations: Vec<LinearProjectAssociation>,
    #[serde(default)]
    last_issues_fetched_at: Option<u64>,
}

/// The persisted format before fetch timestamps were added was a bare array.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredProject {
    Legacy(Vec<LinearProjectAssociation>),
    Record(ProjectLinearState),
}

/// Associations and issue-fetch freshness for every configured Repotics Project.
#[derive(Debug)]
pub struct LinearAssociations {
    store_path: Option<PathBuf>,
    projects: BTreeMap<String, ProjectLinearState>,
}

impl LinearAssociations {
    /// Loads state from `$XDG_DATA_HOME/repotics/linear-projects.json`.
    pub fn open() -> Self {
        let store_path = data_dir().map(|dir| dir.join("repotics").join("linear-projects.json"));
        Self::load_from(store_path)
    }

    fn load_from(store_path: Option<PathBuf>) -> Self {
        let mut projects: BTreeMap<String, ProjectLinearState> = BTreeMap::new();
        let mut rewrite = false;
        if let Some(store_path) = &store_path {
            let text = match fs::read_to_string(store_path) {
                Ok(text) => Some(text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => {
                    log::warn!(
                        "Could not read Linear project associations at {}: {error}",
                        store_path.display()
                    );
                    None
                }
            };
            if let Some(text) = text {
                match serde_json::from_str::<BTreeMap<String, StoredProject>>(&text) {
                    Ok(stored) => {
                        for (raw_project, stored_project) in stored {
                            let Some(project) = canonical_project(Path::new(&raw_project)) else {
                                rewrite = true;
                                continue;
                            };
                            let key = project_store_key(&project);
                            if key != raw_project {
                                rewrite = true;
                            }
                            let (associations, last_issues_fetched_at) = match stored_project {
                                StoredProject::Legacy(associations) => {
                                    rewrite = true;
                                    (associations, None)
                                }
                                StoredProject::Record(record) => {
                                    (record.associations, record.last_issues_fetched_at)
                                }
                            };
                            let before = associations.len();
                            let mut unique = Vec::new();
                            for association in associations {
                                if association.project_id.trim().is_empty() {
                                    rewrite = true;
                                    continue;
                                }
                                if unique.iter().any(|existing: &LinearProjectAssociation| {
                                    existing.project_id == association.project_id
                                }) {
                                    rewrite = true;
                                    continue;
                                }
                                unique.push(association);
                            }
                            if unique.len() != before {
                                rewrite = true;
                            }
                            if unique.is_empty() {
                                rewrite = true;
                                continue;
                            }
                            projects.insert(
                                key,
                                ProjectLinearState {
                                    associations: unique,
                                    last_issues_fetched_at,
                                },
                            );
                        }
                    }
                    Err(error) => {
                        log::warn!(
                            "Could not parse Linear project associations at {}: {error}; leaving the file untouched",
                            store_path.display()
                        );
                    }
                }
            }
        }
        let store = Self {
            store_path,
            projects,
        };
        if rewrite && let Err(error) = store.save() {
            log::warn!("Could not persist Linear project associations: {error:#}");
        }
        store
    }

    /// The stored associations for `project`, in stored order.
    pub fn associations(&self, project: &Path) -> &[LinearProjectAssociation] {
        self.projects
            .get(&project_store_key(project))
            .map(|state| state.associations.as_slice())
            .unwrap_or(&[])
    }

    /// The stored associations whose workspace is `workspace_id`.
    pub fn associations_for_workspace<'a>(
        &'a self,
        project: &Path,
        workspace_id: &'a str,
    ) -> impl Iterator<Item = &'a LinearProjectAssociation> + 'a {
        self.associations(project)
            .iter()
            .filter(move |association| association.workspace_id == workspace_id)
    }

    /// When issues for this Project were last successfully fetched from Linear.
    pub fn last_issues_fetched_at(&self, project: &Path) -> Option<u64> {
        self.projects
            .get(&project_store_key(project))
            .and_then(|state| state.last_issues_fetched_at)
    }

    /// Records a successful issue fetch for `project` in Unix seconds.
    pub fn set_last_issues_fetched_at(&mut self, project: &Path, timestamp: u64) -> Result<()> {
        let key = project_store_key(project);
        let Some(state) = self.projects.get_mut(&key) else {
            return Ok(());
        };
        if state.associations.is_empty() || state.last_issues_fetched_at == Some(timestamp) {
            return Ok(());
        }
        state.last_issues_fetched_at = Some(timestamp);
        self.save()
    }

    /// Adds an association unless that Linear project is already associated.
    pub fn add(&mut self, project: &Path, association: LinearProjectAssociation) -> Result<()> {
        let project = canonical_project(project)
            .ok_or_else(|| anyhow::anyhow!("Project directory not found: {}", project.display()))?;
        let key = project_store_key(&project);
        let state = self
            .projects
            .entry(key)
            .or_insert_with(|| ProjectLinearState {
                associations: Vec::new(),
                last_issues_fetched_at: None,
            });
        if let Some(existing) = state
            .associations
            .iter_mut()
            .find(|existing| existing.project_id == association.project_id)
        {
            if existing == &association {
                return Ok(());
            }
            *existing = association;
        } else {
            state.associations.push(association);
        }
        state.last_issues_fetched_at = None;
        self.save()
    }

    /// Removes one association by Linear project id.
    pub fn remove(&mut self, project: &Path, project_id: &str) -> Result<()> {
        let key = project_store_key(project);
        let Some(state) = self.projects.get_mut(&key) else {
            return Ok(());
        };
        let before = state.associations.len();
        state
            .associations
            .retain(|association| association.project_id != project_id);
        if state.associations.len() == before {
            return Ok(());
        }
        if state.associations.is_empty() {
            self.projects.remove(&key);
        } else {
            state.last_issues_fetched_at = None;
        }
        self.save()
    }

    /// Removes all associations outside `workspace_id`, returning how many were removed.
    pub fn remove_all_except_workspace(&mut self, workspace_id: &str) -> Result<usize> {
        let mut removed = 0;
        let mut changed = false;
        let mut empty_keys = Vec::new();
        for (key, state) in &mut self.projects {
            let before = state.associations.len();
            state
                .associations
                .retain(|association| association.workspace_id == workspace_id);
            removed += before - state.associations.len();
            if state.associations.len() != before {
                changed = true;
                state.last_issues_fetched_at = None;
            }
            if state.associations.is_empty() {
                empty_keys.push(key.clone());
            }
        }
        for key in empty_keys {
            self.projects.remove(&key);
        }
        if changed {
            self.save()?;
        }
        Ok(removed)
    }

    /// Counts associations belonging to workspaces other than `workspace_id`.
    pub fn count_other_workspaces(&self, workspace_id: &str) -> usize {
        self.projects
            .values()
            .flat_map(|state| state.associations.iter())
            .filter(|association| association.workspace_id != workspace_id)
            .count()
    }

    /// Updates cached Linear project names for `workspace_id`; returns whether anything changed.
    pub fn update_names(
        &mut self,
        workspace_id: &str,
        projects: &[(String, String)],
    ) -> Result<bool> {
        let mut changed = false;
        for state in self.projects.values_mut() {
            for association in &mut state.associations {
                if association.workspace_id != workspace_id {
                    continue;
                }
                if let Some((_, name)) = projects
                    .iter()
                    .find(|(id, _)| id == &association.project_id)
                    && association.name != *name
                {
                    association.name = name.clone();
                    changed = true;
                }
            }
        }
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    fn save(&self) -> Result<()> {
        let Some(store_path) = &self.store_path else {
            return Ok(());
        };
        if let Some(parent) = store_path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Creating data directory {}", parent.display()))?;
        }
        let text = format!("{}\n", serde_json::to_string_pretty(&self.projects)?);
        write_atomic(store_path, &text).with_context(|| {
            format!(
                "Writing Linear project associations {}",
                store_path.display()
            )
        })
    }
}

fn write_atomic(store_path: &Path, text: &str) -> std::io::Result<()> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let temp = store_path.with_file_name(format!(
        ".linear-projects-{}-{nanos}.tmp",
        std::process::id()
    ));
    let result = (|| -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, store_path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let root = std::env::temp_dir().join(format!(
            "repotics-linear-assoc-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn association(workspace: &str, project: &str, name: &str) -> LinearProjectAssociation {
        LinearProjectAssociation {
            workspace_id: workspace.to_string(),
            project_id: project.to_string(),
            name: name.to_string(),
        }
    }

    #[test]
    fn associations_persist_and_prune_missing_projects() {
        let root = temp_root("persist");
        let project_a = root.join("a");
        let project_b = root.join("b");
        fs::create_dir_all(&project_a).unwrap();
        fs::create_dir_all(&project_b).unwrap();
        let store_path = root.join("linear-projects.json");
        let mut store = LinearAssociations::load_from(Some(store_path.clone()));
        store
            .add(&project_a, association("w1", "lp1", "One"))
            .unwrap();
        store
            .add(&project_a, association("w1", "lp2", "Two"))
            .unwrap();
        store
            .add(&project_b, association("w1", "lp3", "Three"))
            .unwrap();
        let canonical_a = project_a.canonicalize().unwrap();
        let canonical_b = project_b.canonicalize().unwrap();

        let reloaded = LinearAssociations::load_from(Some(store_path.clone()));
        assert_eq!(reloaded.associations(&canonical_a).len(), 2);
        assert_eq!(reloaded.associations(&canonical_b).len(), 1);

        fs::remove_dir_all(&project_b).unwrap();
        let pruned = LinearAssociations::load_from(Some(store_path.clone()));
        assert!(pruned.associations(&canonical_b).is_empty());
        let saved = fs::read_to_string(&store_path).unwrap();
        assert!(!saved.contains(&*canonical_b.to_string_lossy()));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn legacy_array_format_migrates_on_load() {
        let root = temp_root("legacy");
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let canonical = project.canonicalize().unwrap();
        let key = project_store_key(&canonical);
        let store_path = root.join("linear-projects.json");
        let legacy = serde_json::json!({
            key.clone(): [association("w1", "lp1", "One")]
        });
        fs::write(&store_path, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

        let store = LinearAssociations::load_from(Some(store_path.clone()));
        assert_eq!(store.associations(&canonical).len(), 1);
        assert_eq!(store.last_issues_fetched_at(&canonical), None);
        let saved = fs::read_to_string(&store_path).unwrap();
        assert!(saved.contains("\"associations\""));
        assert!(saved.contains("\"last_issues_fetched_at\""));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn fetch_timestamp_persists_and_clears_when_associations_change() {
        let root = temp_root("freshness");
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let canonical = project.canonicalize().unwrap();
        let store_path = root.join("linear-projects.json");
        let mut store = LinearAssociations::load_from(Some(store_path.clone()));
        store
            .add(&project, association("w1", "lp1", "One"))
            .unwrap();
        store
            .set_last_issues_fetched_at(&canonical, 1_700_000_000)
            .unwrap();
        assert_eq!(
            LinearAssociations::load_from(Some(store_path.clone()))
                .last_issues_fetched_at(&canonical),
            Some(1_700_000_000)
        );

        assert!(
            store
                .update_names("w1", &[("lp1".into(), "Renamed".into())])
                .unwrap()
        );
        assert_eq!(
            store.last_issues_fetched_at(&canonical),
            Some(1_700_000_000),
            "renaming a cached Linear project name does not clear freshness"
        );

        store
            .add(&project, association("w1", "lp2", "Two"))
            .unwrap();
        assert_eq!(store.last_issues_fetched_at(&canonical), None);

        store
            .set_last_issues_fetched_at(&canonical, 1_700_000_050)
            .unwrap();
        store.remove(&canonical, "lp1").unwrap();
        assert_eq!(store.last_issues_fetched_at(&canonical), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn remove_other_workspaces_and_update_names() {
        let root = temp_root("switch");
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let canonical = project.canonicalize().unwrap();
        let store_path = root.join("linear-projects.json");
        let mut store = LinearAssociations::load_from(Some(store_path));
        store
            .add(&project, association("w1", "lp1", "Old"))
            .unwrap();
        store
            .add(&project, association("w2", "lp2", "Keep"))
            .unwrap();
        store
            .set_last_issues_fetched_at(&canonical, 1_700_000_100)
            .unwrap();
        assert_eq!(store.count_other_workspaces("w2"), 1);

        let changed = store
            .update_names("w2", &[("lp2".into(), "Renamed".into())])
            .unwrap();
        assert!(changed);
        assert_eq!(store.associations(&canonical)[1].name, "Renamed");
        assert_eq!(
            store.last_issues_fetched_at(&canonical),
            Some(1_700_000_100)
        );

        let removed = store.remove_all_except_workspace("w2").unwrap();
        assert_eq!(removed, 1);
        assert_eq!(store.associations(&canonical).len(), 1);
        assert_eq!(store.associations(&canonical)[0].project_id, "lp2");
        assert_eq!(store.associations(&canonical)[0].name, "Renamed");
        assert_eq!(store.last_issues_fetched_at(&canonical), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn malformed_store_is_preserved_and_not_overwritten() {
        let root = temp_root("corrupt");
        let store_path = root.join("linear-projects.json");
        let corrupted = "{ not valid json";
        fs::write(&store_path, corrupted).unwrap();
        let store = LinearAssociations::load_from(Some(store_path.clone()));
        assert!(store.associations(Path::new("/nonexistent")).is_empty());
        assert_eq!(fs::read_to_string(&store_path).unwrap(), corrupted);
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn saved_store_is_private() {
        use std::os::unix::fs::PermissionsExt;

        let root = temp_root("mode");
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let store_path = root.join("linear-projects.json");
        let mut store = LinearAssociations::load_from(Some(store_path.clone()));
        store
            .add(&project, association("w1", "lp1", "One"))
            .unwrap();
        let mode = fs::metadata(&store_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn remove_last_association_removes_project_entry() {
        let root = temp_root("remove");
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let canonical = project.canonicalize().unwrap();
        let store_path = root.join("linear-projects.json");
        let mut store = LinearAssociations::load_from(Some(store_path));
        store
            .add(&project, association("w1", "lp1", "One"))
            .unwrap();
        store.remove(&canonical, "lp1").unwrap();
        assert!(store.associations(&canonical).is_empty());
        assert!(!store.projects.contains_key(&project_store_key(&canonical)));
        fs::remove_dir_all(&root).unwrap();
    }
}
