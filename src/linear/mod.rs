//! The initial Linear integration: OAuth sign-in, encrypted credentials, project
//! associations, and the Linear board/issue API.

use std::fmt;

use serde::Deserialize;

pub mod api;
pub mod credentials;
pub mod oauth;
pub mod store;

pub use api::{
    ColumnIssues, IssueCreateInput, IssuePage, IssueQuery, IssueUpdateInput, LinearClient,
};
pub use credentials::LinearCredentials;
pub use store::{LinearAssociations, LinearProjectAssociation};

/// A user-visible failure from the Linear integration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinearError {
    /// The refresh token expired or was revoked; the connection must be signed out.
    SessionExpired(String),
    /// A background operation was superseded by a connection change.
    Cancelled,
    /// Any other failure, suitable for a toast or in-tab error state.
    Other(String),
}

impl LinearError {
    pub fn message(&self) -> String {
        match self {
            Self::SessionExpired(message) | Self::Other(message) => message.clone(),
            Self::Cancelled => "The Linear operation was cancelled.".to_string(),
        }
    }
}

impl fmt::Display for LinearError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for LinearError {}

impl From<anyhow::Error> for LinearError {
    fn from(error: anyhow::Error) -> Self {
        Self::Other(format!("{error:#}"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinearUser {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_true")]
    pub active: bool,
}

fn default_true() -> bool {
    true
}

impl LinearUser {
    pub fn label(&self) -> String {
        let display = self.display_name.trim();
        if !display.is_empty() {
            display.to_string()
        } else if !self.name.trim().is_empty() {
            self.name.trim().to_string()
        } else {
            "Unknown user".to_string()
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WorkflowState {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub position: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StateKey {
    pub kind: String,
    pub name: String,
}

impl StateKey {
    pub fn new(kind: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            name: name.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LinearTeamRef {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinearProjectRef {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinearProject {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub archived_at: Option<String>,
    #[serde(default)]
    pub teams: Vec<LinearTeamRef>,
}

/// One Linear team with its workflow states and active members.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearTeam {
    pub id: String,
    pub name: String,
    pub states: Vec<WorkflowState>,
    pub members: Vec<LinearUser>,
}

/// Workspace-wide data fetched once per connection for the picker, board columns and
/// create-issue form.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearMetadata {
    pub projects: Vec<LinearProject>,
    pub teams: Vec<LinearTeam>,
}

impl LinearMetadata {
    pub fn team(&self, id: &str) -> Option<&LinearTeam> {
        self.teams.iter().find(|team| team.id == id)
    }

    pub fn project(&self, id: &str) -> Option<&LinearProject> {
        self.projects.iter().find(|project| project.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LinearIssue {
    pub id: String,
    pub identifier: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: f64,
    #[serde(default)]
    pub state: Option<WorkflowState>,
    #[serde(default)]
    pub assignee: Option<LinearUser>,
    #[serde(default)]
    pub team: Option<LinearTeamRef>,
    #[serde(default)]
    pub project: Option<LinearProjectRef>,
}

impl LinearIssue {
    pub fn priority_value(&self) -> i32 {
        priority_value(self.priority)
    }

    pub fn state(&self) -> Option<&WorkflowState> {
        self.state.as_ref()
    }

    pub fn team_id(&self) -> Option<&str> {
        self.team.as_ref().map(|team| team.id.as_str())
    }

    pub fn description_text(&self) -> &str {
        self.description.as_deref().unwrap_or("")
    }
}

/// Formats a stored Unix timestamp as relative freshness for the Dashboard card.
pub fn format_relative_time(now: u64, timestamp: u64) -> String {
    let elapsed = now.saturating_sub(timestamp);
    match elapsed {
        0..60 => "just now".to_string(),
        60..3600 => {
            let minutes = elapsed / 60;
            if minutes == 1 {
                "1 minute ago".to_string()
            } else {
                format!("{minutes} minutes ago")
            }
        }
        3600..86_400 => {
            let hours = elapsed / 3600;
            if hours == 1 {
                "1 hour ago".to_string()
            } else {
                format!("{hours} hours ago")
            }
        }
        _ => {
            let days = elapsed / 86_400;
            if days == 1 {
                "1 day ago".to_string()
            } else {
                format!("{days} days ago")
            }
        }
    }
}

pub fn priority_value(priority: f64) -> i32 {
    priority.round().clamp(0.0, 4.0) as i32
}

pub fn priority_label(priority: i32) -> &'static str {
    match priority {
        1 => "Urgent",
        2 => "High",
        3 => "Medium",
        4 => "Low",
        _ => "No priority",
    }
}

pub fn priority_choices() -> Vec<(String, String)> {
    (0..=4)
        .map(|value| (value.to_string(), priority_label(value).to_string()))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinearComment {
    pub id: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub user: Option<LinearUser>,
}

/// A workflow-state column of the Linear board, aggregated by state type and name
/// across the teams of the associated Linear projects.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardColumnSpec {
    pub key: StateKey,
    pub label: String,
}

/// Collects the board columns from the teams of `project_ids` in `metadata`.
pub fn column_specs(metadata: &LinearMetadata, project_ids: &[String]) -> Vec<BoardColumnSpec> {
    let team_ids: std::collections::HashSet<&str> = metadata
        .projects
        .iter()
        .filter(|project| project_ids.iter().any(|id| id == &project.id))
        .flat_map(|project| project.teams.iter().map(|team| team.id.as_str()))
        .collect();
    if team_ids.is_empty() {
        return Vec::new();
    }
    let mut columns: std::collections::HashMap<StateKey, f64> = std::collections::HashMap::new();
    for team in &metadata.teams {
        if !team_ids.contains(team.id.as_str()) {
            continue;
        }
        for state in &team.states {
            let key = StateKey::new(&state.kind, &state.name);
            columns
                .entry(key)
                .and_modify(|position| {
                    if state.position < *position {
                        *position = state.position;
                    }
                })
                .or_insert(state.position);
        }
    }
    let mut columns: Vec<(StateKey, f64)> = columns.into_iter().collect();
    columns.sort_by(|(left_key, left_pos), (right_key, right_pos)| {
        state_type_rank(&left_key.kind)
            .cmp(&state_type_rank(&right_key.kind))
            .then_with(|| left_pos.total_cmp(right_pos))
            .then_with(|| left_key.name.cmp(&right_key.name))
    });
    columns
        .into_iter()
        .map(|(key, _)| BoardColumnSpec {
            label: key.name.clone(),
            key,
        })
        .collect()
}

pub fn state_type_rank(kind: &str) -> usize {
    match kind.to_ascii_lowercase().as_str() {
        "triage" => 0,
        "backlog" => 1,
        "unstarted" => 2,
        "started" => 3,
        "completed" => 4,
        "canceled" => 5,
        "duplicate" => 6,
        _ => 7,
    }
}

/// Orders a team's workflow states by position for pickers.
pub fn sorted_states(states: &[WorkflowState]) -> Vec<WorkflowState> {
    let mut states = states.to_vec();
    states.sort_by(|left, right| {
        left.position
            .total_cmp(&right.position)
            .then_with(|| left.name.cmp(&right.name))
    });
    states
}

/// The first unstarted state by position, or the first state otherwise.
pub fn default_state(states: &[WorkflowState]) -> Option<WorkflowState> {
    let states = sorted_states(states);
    states
        .iter()
        .find(|state| state.kind == "unstarted")
        .or_else(|| states.first())
        .cloned()
}

/// Active team members in display order.
pub fn active_members(team: &LinearTeam) -> Vec<LinearUser> {
    let mut members: Vec<LinearUser> = team
        .members
        .iter()
        .filter(|member| member.is_active())
        .cloned()
        .collect();
    members.sort_by(|left, right| {
        left.label()
            .to_ascii_lowercase()
            .cmp(&right.label().to_ascii_lowercase())
    });
    members
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(id: &str, states: &[(&str, &str, f64)]) -> LinearTeam {
        LinearTeam {
            id: id.to_string(),
            name: id.to_string(),
            states: states
                .iter()
                .map(|(id, name, position)| WorkflowState {
                    id: (*id).to_string(),
                    name: (*name).to_string(),
                    kind: if name.starts_with("Done") {
                        "completed".to_string()
                    } else if name.starts_with("Todo") {
                        "unstarted".to_string()
                    } else {
                        "started".to_string()
                    },
                    position: *position,
                })
                .collect(),
            members: Vec::new(),
        }
    }

    #[test]
    fn columns_merge_same_type_and_name_across_teams_in_type_order() {
        let metadata = LinearMetadata {
            projects: vec![
                LinearProject {
                    id: "p1".into(),
                    name: "One".into(),
                    archived_at: None,
                    teams: vec![
                        LinearTeamRef {
                            id: "t1".into(),
                            name: "A".into(),
                        },
                        LinearTeamRef {
                            id: "t2".into(),
                            name: "B".into(),
                        },
                    ],
                },
                LinearProject {
                    id: "other".into(),
                    name: "Other".into(),
                    archived_at: None,
                    teams: vec![LinearTeamRef {
                        id: "t3".into(),
                        name: "C".into(),
                    }],
                },
            ],
            teams: vec![
                team(
                    "t1",
                    &[
                        ("s1", "Todo", 1.0),
                        ("s2", "In Progress", 2.0),
                        ("s3", "Done", 3.0),
                    ],
                ),
                team("t2", &[("s4", "Todo", 5.0), ("s5", "In Review", 4.0)]),
                team("t3", &[("s6", "Backlog", 0.0)]),
            ],
        };
        let columns = column_specs(&metadata, &["p1".to_string()]);
        let labels: Vec<&str> = columns.iter().map(|column| column.label.as_str()).collect();
        assert_eq!(labels, ["Todo", "In Progress", "In Review", "Done"]);
        assert_eq!(columns[0].key.kind, "unstarted");
    }

    #[test]
    fn columns_are_empty_without_a_known_project() {
        let metadata = LinearMetadata {
            projects: Vec::new(),
            teams: Vec::new(),
        };
        assert!(column_specs(&metadata, &["missing".to_string()]).is_empty());
    }

    #[test]
    fn default_state_prefers_first_unstarted_state() {
        let states = vec![
            WorkflowState {
                id: "a".into(),
                name: "Backlog".into(),
                kind: "backlog".into(),
                position: 1.0,
            },
            WorkflowState {
                id: "b".into(),
                name: "Todo".into(),
                kind: "unstarted".into(),
                position: 2.0,
            },
            WorkflowState {
                id: "c".into(),
                name: "Other todo".into(),
                kind: "unstarted".into(),
                position: 3.0,
            },
        ];
        assert_eq!(default_state(&states).unwrap().id, "b");
    }

    #[test]
    fn relative_time_formats_minutes_hours_and_days() {
        assert_eq!(format_relative_time(100, 100), "just now");
        assert_eq!(format_relative_time(159, 100), "just now");
        assert_eq!(format_relative_time(160, 100), "1 minute ago");
        assert_eq!(format_relative_time(400, 100), "5 minutes ago");
        assert_eq!(format_relative_time(7_300, 100), "2 hours ago");
        assert_eq!(format_relative_time(172_900, 100), "2 days ago");
        assert_eq!(format_relative_time(100, 200), "just now");
    }

    #[test]
    fn priority_values_round_and_clamp() {
        assert_eq!(priority_value(1.0), 1);
        assert_eq!(priority_value(4.9), 4);
        assert_eq!(priority_label(0), "No priority");
        assert_eq!(priority_label(1), "Urgent");
    }
}
