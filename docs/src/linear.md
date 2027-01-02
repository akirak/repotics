# Linear

Repotics can connect to a Linear workspace and show the issues of associated Linear projects on the **Linear** tab.

## Sign in and associate projects

1. Open a Project and choose the Dashboard.
2. The Dashboard's **Linear card** summarises the integration and when issues were last fetched. When no integration is set up, choose its *Set up Linear integration* call to action.
3. In the **Linear configuration dialog**, choose *Sign in to Linear* and approve the Repotics OAuth application in your browser. Use the scrollable project list to tick the Linear projects to associate with the Project, and *Refresh* to reload the workspace projects. The **Linear** tab appears once a Linear connection exists and the Project has at least one project association.

The Linear access and refresh tokens are stored encrypted under `$XDG_DATA_HOME/repotics/linear/credentials.enc`, with the encryption key in the OS keychain. Signing out keeps project associations so signing back into the same workspace restores them. Connecting a different Linear workspace asks before removing the previous workspace's associations.

Repotics ignores browser requests to the sign-in callback address that do not belong to the pending sign-in, so a stray page cannot cancel it. Cancelling the workspace-switch confirmation revokes that sign-in's authorization. Project associations live under `$XDG_DATA_HOME/repotics/linear-projects.json`: Repotics writes the file atomically with owner-only permissions and leaves an unreadable file in place.

## Linear tab

- The **Linear card** shows the signed-in workspace and viewer, the number and names of associated Linear projects, and when issues were last fetched.
- The **Linear configuration dialog** also handles signing out and removing unavailable or stale Linear project associations.
- The board groups issues into workflow-state columns across the teams of the associated Linear projects. Filter by Linear project or *Assigned to me*.
- Click an issue card to open its **Issue dialog** and edit the title, description, workflow state, assignee and priority. Comments appear read-only.
- *New issue* opens the same dialog to create an issue in an associated Linear project and team. If the Linear workspace data is still loading, the dialog waits and switches to the create form when the response arrives; a failed load shows the error with Retry and Cancel. The same command, *New issue (Linear)*, is available from the **Command palette** and the **Edit menu**'s **Linear** submenu.
- Initial Linear sign-in uses OAuth with the `read,issues:create` scopes.
