//! Linear GraphQL client: metadata, board issue pages, comments and issue mutations.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{
    LinearError, LinearIssue, LinearMetadata, LinearProject, LinearTeam, LinearTeamRef, LinearUser,
    StateKey, WorkflowState,
    credentials::{self, LinearCredentials},
    oauth,
};

const GRAPHQL_URL: &str = "https://api.linear.app/graphql";
const PAGE_SIZE: usize = 50;
const ISSUE_FIELDS: &str = "id identifier title description priority state { id name type position } assignee { id name displayName active } team { id name } project { id name }";
const MAX_PAGINATION_PAGES: usize = 100;

pub fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .build()
}

enum GraphqlFailure {
    Unauthorized,
    Other(LinearError),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewerIdentity {
    pub workspace_id: String,
    pub workspace_name: String,
    pub viewer_id: String,
    pub viewer_name: String,
}

/// Performs one GraphQL request with a bearer token.
fn request_graphql(
    agent: &ureq::Agent,
    access_token: &str,
    query: &str,
    variables: Value,
) -> Result<Value, GraphqlFailure> {
    let response = agent
        .post(GRAPHQL_URL)
        .set("Authorization", &format!("Bearer {access_token}"))
        .set("Accept", "application/json")
        .send_json(json!({ "query": query, "variables": variables }));
    let response = match response {
        Ok(response) => response,
        Err(ureq::Error::Status(401, _)) => return Err(GraphqlFailure::Unauthorized),
        Err(ureq::Error::Status(status, response)) => {
            let text = response.into_string().unwrap_or_default();
            let detail = graphql_error_messages(&text).unwrap_or_else(|| text.trim().to_string());
            let detail = if detail.is_empty() {
                "no error detail".to_string()
            } else {
                detail
            };
            return Err(GraphqlFailure::Other(LinearError::Other(format!(
                "Linear returned HTTP {status}: {detail}"
            ))));
        }
        Err(ureq::Error::Transport(error)) => {
            return Err(GraphqlFailure::Other(LinearError::Other(format!(
                "Could not reach Linear: {error}"
            ))));
        }
    };
    let body: Value = response.into_json().map_err(|error| {
        GraphqlFailure::Other(LinearError::Other(format!(
            "Linear returned an unreadable response: {error}"
        )))
    })?;
    if let Some(errors) = body.get("errors").and_then(Value::as_array)
        && !errors.is_empty()
    {
        let unauthorized = errors.iter().any(|error| {
            error
                .get("extensions")
                .and_then(|extensions| extensions.get("code"))
                .and_then(Value::as_str)
                == Some("AUTHENTICATION_ERROR")
                || error
                    .get("extensions")
                    .and_then(|extensions| extensions.get("type"))
                    .and_then(Value::as_str)
                    == Some("authentication error")
        });
        if unauthorized {
            return Err(GraphqlFailure::Unauthorized);
        }
        let messages: Vec<String> = errors
            .iter()
            .filter_map(|error| error.get("message").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        let message = if messages.is_empty() {
            "Linear rejected the request.".to_string()
        } else {
            format!("Linear API error: {}", messages.join("; "))
        };
        return Err(GraphqlFailure::Other(LinearError::Other(message)));
    }
    body.get("data").cloned().ok_or_else(|| {
        GraphqlFailure::Other(LinearError::Other("Linear returned no data.".to_string()))
    })
}

fn graphql_error_messages(text: &str) -> Option<String> {
    let body: Value = serde_json::from_str(text).ok()?;
    let errors = body.get("errors")?.as_array()?;
    let messages: Vec<String> = errors
        .iter()
        .filter_map(|error| error.get("message").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    if messages.is_empty() {
        None
    } else {
        Some(messages.join("; "))
    }
}

/// Fetches the workspace and viewer identity for a fresh access token.
pub fn fetch_viewer_identity(
    agent: &ureq::Agent,
    access_token: &str,
) -> Result<ViewerIdentity, LinearError> {
    #[derive(Deserialize)]
    struct IdentityData {
        viewer: IdentityViewer,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct IdentityViewer {
        id: String,
        name: String,
        #[serde(default)]
        display_name: String,
        organization: IdentityWorkspace,
    }
    #[derive(Deserialize)]
    struct IdentityWorkspace {
        id: String,
        name: String,
    }
    let query = "query ViewerIdentity { viewer { id name displayName organization { id name } } }";
    let data =
        request_graphql(agent, access_token, query, json!({})).map_err(
            |failure| match failure {
                GraphqlFailure::Unauthorized => LinearError::Other(
                    "Linear rejected the new authorization. Try signing in again.".to_string(),
                ),
                GraphqlFailure::Other(error) => error,
            },
        )?;
    let identity: IdentityData = serde_json::from_value(data).map_err(|error| {
        LinearError::Other(format!("Linear returned an invalid identity: {error}"))
    })?;
    let viewer_name = if identity.viewer.display_name.trim().is_empty() {
        identity.viewer.name.trim().to_string()
    } else {
        identity.viewer.display_name.trim().to_string()
    };
    Ok(ViewerIdentity {
        workspace_id: identity.viewer.organization.id,
        workspace_name: identity.viewer.organization.name,
        viewer_id: identity.viewer.id,
        viewer_name,
    })
}

/// The client for one background Linear operation. It refreshes the access token
/// transparently and persists rotated tokens before using them.
pub struct LinearClient {
    agent: ureq::Agent,
    credentials: LinearCredentials,
    epoch_guard: Option<(Arc<AtomicU64>, u64, Arc<Mutex<()>>, Arc<Mutex<()>>)>,
}

impl LinearClient {
    pub fn new(credentials: LinearCredentials) -> Self {
        Self {
            agent: http_agent(),
            credentials,
            epoch_guard: None,
        }
    }

    /// Ties credential persistence to the app's current connection epoch.
    pub fn with_epoch_guard(
        mut self,
        epoch: Arc<AtomicU64>,
        expected: u64,
        store_lock: Arc<Mutex<()>>,
        refresh_lock: Arc<Mutex<()>>,
    ) -> Self {
        self.epoch_guard = Some((epoch, expected, store_lock, refresh_lock));
        self
    }

    pub fn credentials(&self) -> &LinearCredentials {
        &self.credentials
    }

    fn refresh(&mut self) -> Result<(), LinearError> {
        let Some((epoch, expected, store_lock, refresh_lock)) = self.epoch_guard.clone() else {
            let tokens = oauth::refresh_tokens(&self.agent, &self.credentials.refresh_token)?;
            let updated = self.credentials.with_tokens(
                tokens.access_token,
                tokens.refresh_token,
                tokens.expires_in,
            );
            credentials::save(&updated)?;
            self.credentials = updated;
            return Ok(());
        };
        // Serialize the whole refresh sequence across tasks so two clients cannot
        // consume one rotating refresh token concurrently.
        let _refresh_guard = refresh_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        {
            let _guard = store_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.check_epoch(&epoch, expected)?;
            if self.adopt_stored_if_newer()?
                && credentials::unix_now().saturating_add(300) < self.credentials.expires_at
            {
                return Ok(());
            }
        }
        let tokens = match oauth::refresh_tokens(&self.agent, &self.credentials.refresh_token) {
            Ok(tokens) => tokens,
            Err(error) => {
                let _guard = store_lock
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                self.check_epoch(&epoch, expected)?;
                if self.adopt_stored_if_newer()? {
                    return Ok(());
                }
                return Err(error);
            }
        };
        let updated = self.credentials.with_tokens(
            tokens.access_token,
            tokens.refresh_token,
            tokens.expires_in,
        );
        {
            let _guard = store_lock
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.check_epoch(&epoch, expected)?;
            if self.adopt_stored_if_newer()? {
                return Ok(());
            }
            credentials::save(&updated)?;
        }
        self.credentials = updated;
        Ok(())
    }

    fn check_epoch(
        &self,
        epoch: &Arc<AtomicU64>,
        expected: u64,
    ) -> Result<(), LinearError> {
        if epoch.load(Ordering::SeqCst) != expected {
            return Err(LinearError::Cancelled);
        }
        Ok(())
    }

    /// Adopts credentials another task persisted after this client was created, so a
    /// stale client never overwrites or expires a newer connection.
    fn adopt_stored_if_newer(&mut self) -> Result<bool, LinearError> {
        let stored = match credentials::load() {
            Ok(Some(stored)) => stored,
            Ok(None) => return Ok(false),
            Err(error) => {
                log::warn!(
                    "Could not read stored Linear credentials while refreshing: {}",
                    error.message()
                );
                return Ok(false);
            }
        };
        if stored.workspace_id != self.credentials.workspace_id
            || stored.viewer_id != self.credentials.viewer_id
            || stored.refresh_token == self.credentials.refresh_token
            || !stored.supersedes(&self.credentials)
        {
            return Ok(false);
        }
        self.credentials = stored;
        Ok(true)
    }

    fn graphql(&mut self, query: &str, variables: Value) -> Result<Value, LinearError> {
        if credentials::unix_now().saturating_add(300) >= self.credentials.expires_at {
            self.refresh()?;
        }
        match request_graphql(
            &self.agent,
            &self.credentials.access_token,
            query,
            variables.clone(),
        ) {
            Ok(data) => Ok(data),
            Err(GraphqlFailure::Unauthorized) => {
                self.refresh()?;
                match request_graphql(
                    &self.agent,
                    &self.credentials.access_token,
                    query,
                    variables,
                ) {
                    Ok(data) => Ok(data),
                    Err(GraphqlFailure::Unauthorized) => Err(LinearError::SessionExpired(
                        "Linear session expired. Sign in again.".to_string(),
                    )),
                    Err(GraphqlFailure::Other(error)) => Err(error),
                }
            }
            Err(GraphqlFailure::Other(error)) => Err(error),
        }
    }

    /// Fetches every active Linear project with its teams, and every team's workflow
    /// states and active members.
    pub fn fetch_metadata(&mut self) -> Result<LinearMetadata, LinearError> {
        #[derive(Deserialize)]
        struct ProjectsData {
            projects: Connection<ProjectNode>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ProjectNode {
            id: String,
            name: String,
            #[serde(default)]
            archived_at: Option<String>,
            teams: Connection<LinearTeamRef>,
        }
        #[derive(Deserialize)]
        struct TeamsData {
            teams: Connection<TeamNode>,
        }
        #[derive(Deserialize)]
        struct TeamNode {
            id: String,
            name: String,
            states: Connection<WorkflowState>,
            members: Connection<LinearUser>,
        }

        // Linear caps a single query at 10,000 complexity points and multiplies
        // nested connections by their page size. Keep the outer and inner pages
        // small enough that these queries stay well below the cap, and continue
        // any nested connection that has more pages individually.
        let mut projects = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PAGINATION_PAGES {
            let data = self.graphql(
                "query Projects($after: String) { projects(first: 25, after: $after, includeArchived: false) { nodes { id name archivedAt teams(first: 25) { nodes { id name } pageInfo { hasNextPage endCursor } } } pageInfo { hasNextPage endCursor } } }",
                json!({ "after": after }),
            )?;
            let page: ProjectsData = serde_json::from_value(data).map_err(invalid_metadata)?;
            for project in page.projects.nodes {
                let mut project_teams = project.teams.nodes;
                let mut teams_page = project.teams.page_info;
                let mut guard = 0;
                while teams_page.has_next_page && guard < MAX_PAGINATION_PAGES {
                    let Some(cursor) = teams_page.end_cursor.clone() else {
                        break;
                    };
                    let extra = self.fetch_project_teams_page(&project.id, Some(cursor.clone()))?;
                    project_teams.extend(extra.nodes);
                    if extra.page_info.has_next_page
                        && extra.page_info.end_cursor.as_deref() == Some(cursor.as_str())
                    {
                        break;
                    }
                    teams_page = extra.page_info;
                    guard += 1;
                }
                projects.push(LinearProject {
                    id: project.id,
                    name: project.name,
                    archived_at: project.archived_at,
                    teams: project_teams,
                });
            }
            match next_cursor(&page.projects.page_info, &mut after) {
                Some(true) => continue,
                Some(false) | None => break,
            }
        }

        let mut teams = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PAGINATION_PAGES {
            let data = self.graphql(
                "query Teams($after: String) { teams(first: 10, after: $after, includeArchived: false) { nodes { id name states(first: 100) { nodes { id name type position } pageInfo { hasNextPage endCursor } } members(first: 100) { nodes { id name displayName active } pageInfo { hasNextPage endCursor } } } pageInfo { hasNextPage endCursor } } }",
                json!({ "after": after }),
            )?;
            let page: TeamsData = serde_json::from_value(data).map_err(invalid_metadata)?;
            for team in page.teams.nodes {
                let mut states = team.states.nodes;
                let mut states_page = team.states.page_info;
                let mut guard = 0;
                while states_page.has_next_page && guard < MAX_PAGINATION_PAGES {
                    let Some(cursor) = states_page.end_cursor.clone() else {
                        break;
                    };
                    let extra = self.fetch_team_states_page(&team.id, Some(cursor.clone()))?;
                    states.extend(extra.nodes);
                    if extra.page_info.has_next_page
                        && extra.page_info.end_cursor.as_deref() == Some(cursor.as_str())
                    {
                        break;
                    }
                    states_page = extra.page_info;
                    guard += 1;
                }
                let mut members = team.members.nodes;
                let mut members_page = team.members.page_info;
                let mut guard = 0;
                while members_page.has_next_page && guard < MAX_PAGINATION_PAGES {
                    let Some(cursor) = members_page.end_cursor.clone() else {
                        break;
                    };
                    let extra = self.fetch_team_members_page(&team.id, Some(cursor.clone()))?;
                    members.extend(extra.nodes);
                    if extra.page_info.has_next_page
                        && extra.page_info.end_cursor.as_deref() == Some(cursor.as_str())
                    {
                        break;
                    }
                    members_page = extra.page_info;
                    guard += 1;
                }
                teams.push(LinearTeam {
                    id: team.id,
                    name: team.name,
                    states,
                    members,
                });
            }
            match next_cursor(&page.teams.page_info, &mut after) {
                Some(true) => continue,
                Some(false) | None => break,
            }
        }

        Ok(LinearMetadata { projects, teams })
    }

    fn fetch_project_teams_page(
        &mut self,
        project_id: &str,
        after: Option<String>,
    ) -> Result<Connection<LinearTeamRef>, LinearError> {
        #[derive(Deserialize)]
        struct ProjectTeamsData {
            project: Option<ProjectTeamsNode>,
        }
        #[derive(Deserialize)]
        struct ProjectTeamsNode {
            teams: Connection<LinearTeamRef>,
        }
        let data = self.graphql(
            "query ProjectTeams($id: String!, $after: String) { project(id: $id) { teams(first: 100, after: $after) { nodes { id name } pageInfo { hasNextPage endCursor } } } }",
            json!({ "id": project_id, "after": after }),
        )?;
        let page: ProjectTeamsData = serde_json::from_value(data).map_err(invalid_metadata)?;
        page.project.map(|project| project.teams).ok_or_else(|| {
            LinearError::Other(format!(
                "Linear project {project_id} was not found while loading its teams."
            ))
        })
    }

    fn fetch_team_states_page(
        &mut self,
        team_id: &str,
        after: Option<String>,
    ) -> Result<Connection<WorkflowState>, LinearError> {
        #[derive(Deserialize)]
        struct TeamStatesData {
            team: Option<TeamStatesNode>,
        }
        #[derive(Deserialize)]
        struct TeamStatesNode {
            states: Connection<WorkflowState>,
        }
        let data = self.graphql(
            "query TeamStates($id: String!, $after: String) { team(id: $id) { states(first: 100, after: $after) { nodes { id name type position } pageInfo { hasNextPage endCursor } } } }",
            json!({ "id": team_id, "after": after }),
        )?;
        let page: TeamStatesData = serde_json::from_value(data).map_err(invalid_metadata)?;
        page.team.map(|team| team.states).ok_or_else(|| {
            LinearError::Other(format!(
                "Linear team {team_id} was not found while loading its workflow states."
            ))
        })
    }

    fn fetch_team_members_page(
        &mut self,
        team_id: &str,
        after: Option<String>,
    ) -> Result<Connection<LinearUser>, LinearError> {
        #[derive(Deserialize)]
        struct TeamMembersData {
            team: Option<TeamMembersNode>,
        }
        #[derive(Deserialize)]
        struct TeamMembersNode {
            members: Connection<LinearUser>,
        }
        let data = self.graphql(
            "query TeamMembers($id: String!, $after: String) { team(id: $id) { members(first: 100, after: $after) { nodes { id name displayName active } pageInfo { hasNextPage endCursor } } } }",
            json!({ "id": team_id, "after": after }),
        )?;
        let page: TeamMembersData = serde_json::from_value(data).map_err(invalid_metadata)?;
        page.team.map(|team| team.members).ok_or_else(|| {
            LinearError::Other(format!(
                "Linear team {team_id} was not found while loading its members."
            ))
        })
    }

    /// Fetches the first page of issues for every board column in one GraphQL request.
    pub fn fetch_board(
        &mut self,
        project_ids: &[String],
        columns: &[super::BoardColumnSpec],
        mine_id: Option<&str>,
    ) -> Result<Vec<ColumnIssues>, LinearError> {
        if columns.is_empty() || project_ids.is_empty() {
            return Ok(Vec::new());
        }
        // Each issue column costs a few hundred complexity points; keep each
        // request below Linear's 10,000-point per-query cap even for workspaces
        // with many custom workflow states.
        const BOARD_COLUMN_BATCH: usize = 12;
        let mut pages = Vec::with_capacity(columns.len());
        for chunk in columns.chunks(BOARD_COLUMN_BATCH) {
            let mut variables = Map::new();
            variables.insert("projects".to_string(), json!(project_ids));
            let mut variable_decls = vec!["$projects: [ID!]".to_string()];
            if let Some(mine) = mine_id {
                variable_decls.push("$mine: ID".to_string());
                variables.insert("mine".to_string(), json!(mine));
            }
            let mut fields = Vec::new();
            for (index, column) in chunk.iter().enumerate() {
                variable_decls.push(format!("$st{index}: String"));
                variable_decls.push(format!("$sn{index}: String"));
                variables.insert(format!("st{index}"), json!(column.key.kind));
                variables.insert(format!("sn{index}"), json!(column.key.name));
                let assignee = if mine_id.is_some() {
                    format!(", assignee: {{ id: {{ eq: $mine }} }}")
                } else {
                    String::new()
                };
                fields.push(format!(
                    "c{index}: issues(first: {PAGE_SIZE}, includeArchived: false, sort: {{ updatedAt: {{ order: Descending }} }}, filter: {{ project: {{ id: {{ in: $projects }} }}, state: {{ type: {{ eq: $st{index} }}, name: {{ eq: $sn{index} }} }}{assignee} }}) {{ nodes {{ ...IssueFields }} pageInfo {{ hasNextPage endCursor }} }}"
                ));
            }
            let query = format!(
                "query Board({}) {{\n{}\n}}\nfragment IssueFields on Issue {{ {ISSUE_FIELDS} }}",
                variable_decls.join(", "),
                fields.join("\n")
            );
            let data = self.graphql(&query, Value::Object(variables))?;
            for (index, column) in chunk.iter().enumerate() {
                let value = data.get(&format!("c{index}")).cloned().ok_or_else(|| {
                    LinearError::Other("Linear returned incomplete board data.".to_string())
                })?;
                let page: IssueConnection = serde_json::from_value(value).map_err(invalid_board)?;
                pages.push(ColumnIssues {
                    key: column.key.clone(),
                    issues: page.nodes,
                    has_more: page.page_info.has_next_page,
                    end_cursor: page.page_info.end_cursor,
                });
            }
        }
        Ok(pages)
    }

    /// Fetches one page of issues for a single board column.
    pub fn fetch_issue_page(&mut self, query: IssueQuery) -> Result<IssuePage, LinearError> {
        let mut variables = Map::new();
        variables.insert("projects".to_string(), json!(query.project_ids));
        variables.insert("st".to_string(), json!(query.state_key.kind));
        variables.insert("sn".to_string(), json!(query.state_key.name));
        variables.insert("after".to_string(), json!(query.after));
        let mut variable_decls = vec![
            "$projects: [ID!]".to_string(),
            "$st: String".to_string(),
            "$sn: String".to_string(),
            "$after: String".to_string(),
        ];
        let assignee = if let Some(mine) = query.mine_id {
            variable_decls.push("$mine: ID".to_string());
            variables.insert("mine".to_string(), json!(mine));
            ", assignee: { id: { eq: $mine } }".to_string()
        } else {
            String::new()
        };
        let query_string = format!(
            "query Issues({}) {{ issues(first: {PAGE_SIZE}, after: $after, includeArchived: false, sort: {{ updatedAt: {{ order: Descending }} }}, filter: {{ project: {{ id: {{ in: $projects }} }}, state: {{ type: {{ eq: $st }}, name: {{ eq: $sn }} }}{assignee} }}) {{ nodes {{ ...IssueFields }} pageInfo {{ hasNextPage endCursor }} }} }}\nfragment IssueFields on Issue {{ {ISSUE_FIELDS} }}",
            variable_decls.join(", ")
        );
        let data = self.graphql(&query_string, Value::Object(variables))?;
        let value = data
            .get("issues")
            .cloned()
            .ok_or_else(|| LinearError::Other("Linear returned no issue page.".to_string()))?;
        let page: IssueConnection = serde_json::from_value(value).map_err(invalid_board)?;
        Ok(IssuePage {
            issues: page.nodes,
            has_more: page.page_info.has_next_page,
            end_cursor: page.page_info.end_cursor,
        })
    }

    /// Fetches every comment of an issue, in API order.
    pub fn fetch_comments(
        &mut self,
        issue_id: &str,
    ) -> Result<Vec<super::LinearComment>, LinearError> {
        #[derive(Deserialize)]
        struct CommentsData {
            issue: Option<CommentsIssue>,
        }
        #[derive(Deserialize)]
        struct CommentsIssue {
            comments: Connection<super::LinearComment>,
        }
        let mut comments = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PAGINATION_PAGES {
            let data = self.graphql(
                "query Comments($id: String!, $after: String) { issue(id: $id) { comments(first: 250, after: $after) { nodes { id body createdAt user { id name displayName active } } pageInfo { hasNextPage endCursor } } } }",
                json!({ "id": issue_id, "after": after }),
            )?;
            let page: CommentsData = serde_json::from_value(data).map_err(invalid_comments)?;
            let Some(issue) = page.issue else {
                return Err(LinearError::Other(format!(
                    "Linear issue {issue_id} was not found."
                )));
            };
            comments.extend(issue.comments.nodes);
            match next_cursor(&issue.comments.page_info, &mut after) {
                Some(true) => continue,
                Some(false) | None => break,
            }
        }
        Ok(comments)
    }

    pub fn create_issue(&mut self, input: IssueCreateInput) -> Result<LinearIssue, LinearError> {
        let mut input_object = Map::new();
        input_object.insert("title".to_string(), json!(input.title));
        input_object.insert("description".to_string(), json!(input.description));
        input_object.insert("projectId".to_string(), json!(input.project_id));
        input_object.insert("teamId".to_string(), json!(input.team_id));
        input_object.insert("stateId".to_string(), json!(input.state_id));
        input_object.insert("assigneeId".to_string(), json!(input.assignee_id));
        input_object.insert("priority".to_string(), json!(input.priority));
        self.mutate_issue(
            "mutation CreateIssue($input: IssueCreateInput!) { issueCreate(input: $input) { success issue { ...IssueFields } } }",
            "issueCreate",
            Value::Object(input_object),
            "create",
        )
    }

    pub fn update_issue(
        &mut self,
        issue_id: &str,
        input: IssueUpdateInput,
    ) -> Result<LinearIssue, LinearError> {
        let mut input_object = Map::new();
        input_object.insert("title".to_string(), json!(input.title));
        input_object.insert("description".to_string(), json!(input.description));
        input_object.insert("stateId".to_string(), json!(input.state_id));
        input_object.insert("assigneeId".to_string(), json!(input.assignee_id));
        input_object.insert("priority".to_string(), json!(input.priority));
        let query = format!(
            "mutation UpdateIssue($id: String!, $input: IssueUpdateInput!) {{ issueUpdate(id: $id, input: $input) {{ success issue {{ ...IssueFields }} }} }}\nfragment IssueFields on Issue {{ {ISSUE_FIELDS} }}"
        );
        self.mutate_issue_with_variables(
            &query,
            "issueUpdate",
            json!({ "id": issue_id, "input": input_object }),
            "update",
        )
    }

    fn mutate_issue(
        &mut self,
        query: &str,
        field: &str,
        input: Value,
        verb: &str,
    ) -> Result<LinearIssue, LinearError> {
        let query = format!("{query}\nfragment IssueFields on Issue {{ {ISSUE_FIELDS} }}");
        self.mutate_issue_with_variables(&query, field, json!({ "input": input }), verb)
    }

    fn mutate_issue_with_variables(
        &mut self,
        query: &str,
        field: &str,
        variables: Value,
        verb: &str,
    ) -> Result<LinearIssue, LinearError> {
        #[derive(Deserialize)]
        struct MutationPayload {
            #[serde(default)]
            success: bool,
            #[serde(default)]
            issue: Option<LinearIssue>,
        }
        let data = self.graphql(query, variables)?;
        let payload_value = data.get(field).cloned().ok_or_else(|| {
            LinearError::Other(format!("Linear returned no result to {verb} the issue."))
        })?;
        let payload: MutationPayload = serde_json::from_value(payload_value).map_err(|error| {
            LinearError::Other(format!("Linear returned an invalid issue result: {error}"))
        })?;
        if !payload.success {
            return Err(LinearError::Other(format!(
                "Linear could not {verb} the issue."
            )));
        }
        payload.issue.ok_or_else(|| {
            LinearError::Other(format!(
                "Linear returned no issue after trying to {verb} it."
            ))
        })
    }
}

#[derive(Clone, Debug)]
pub struct ColumnIssues {
    pub key: StateKey,
    pub issues: Vec<LinearIssue>,
    pub has_more: bool,
    pub end_cursor: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct IssuePage {
    pub issues: Vec<LinearIssue>,
    pub has_more: bool,
    pub end_cursor: Option<String>,
}

#[derive(Clone, Debug)]
pub struct IssueQuery {
    pub project_ids: Vec<String>,
    pub state_key: StateKey,
    pub mine_id: Option<String>,
    pub after: Option<String>,
}

#[derive(Clone, Debug)]
pub struct IssueCreateInput {
    pub title: String,
    pub description: Option<String>,
    pub project_id: String,
    pub team_id: String,
    pub state_id: String,
    pub assignee_id: Option<String>,
    pub priority: i32,
}

#[derive(Clone, Debug)]
pub struct IssueUpdateInput {
    pub title: String,
    pub description: Option<String>,
    pub state_id: String,
    pub assignee_id: Option<String>,
    pub priority: i32,
}

#[derive(Deserialize)]
struct PageInfo {
    #[serde(rename = "hasNextPage", default)]
    has_next_page: bool,
    #[serde(rename = "endCursor", default)]
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Connection<T> {
    nodes: Vec<T>,
    #[serde(rename = "pageInfo")]
    page_info: PageInfo,
}

type IssueConnection = Connection<LinearIssue>;

fn next_cursor(page: &PageInfo, after: &mut Option<String>) -> Option<bool> {
    if !page.has_next_page {
        return Some(false);
    }
    let cursor = page.end_cursor.clone()?;
    if after.as_deref() == Some(cursor.as_str()) {
        return Some(false);
    }
    *after = Some(cursor);
    Some(true)
}

fn invalid_metadata(error: serde_json::Error) -> LinearError {
    LinearError::Other(format!("Linear returned invalid workspace data: {error}"))
}

fn invalid_board(error: serde_json::Error) -> LinearError {
    LinearError::Other(format!("Linear returned invalid issue data: {error}"))
}

fn invalid_comments(error: serde_json::Error) -> LinearError {
    LinearError::Other(format!("Linear returned invalid comment data: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_cursor_advances_and_stops_on_repeat() {
        let mut after = None;
        let mut page = PageInfo {
            has_next_page: true,
            end_cursor: Some("c1".into()),
        };
        assert_eq!(next_cursor(&page, &mut after), Some(true));
        assert_eq!(after.as_deref(), Some("c1"));
        assert_eq!(next_cursor(&page, &mut after), Some(false));
        page.has_next_page = false;
        assert_eq!(next_cursor(&page, &mut after), Some(false));
    }

    #[test]
    fn issue_json_parses_priority_float_and_null_project() {
        let issue: LinearIssue = serde_json::from_value(json!({
            "id": "i1",
            "identifier": "ENG-1",
            "title": "Fix",
            "description": "Details",
            "priority": 2.0,
            "state": {"id": "s1", "name": "Todo", "type": "unstarted", "position": 1.0},
            "assignee": null,
            "team": {"id": "t1", "name": "Eng"},
            "project": null
        }))
        .unwrap();
        assert_eq!(issue.priority_value(), 2);
        assert!(issue.assignee.is_none());
        assert!(issue.project.is_none());
    }
}
