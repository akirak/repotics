# 57. Store Linear project associations in per-user XDG data

Date: 2026-12-29

## Status

Amended

Amended by [58. Harden Linear sign-in and credential persistence](0058-harden-linear-sign-in-and-credential-persistence.md).

## Context

A **Project** can associate with zero or more **Linear project**s, set up from the Dashboard. An association is tied to the signed-in **Linear workspace** and the user, not to the repository's content. Existing per-project UI state — **Closable tab**s, **Recently visited** documents and the documentation sidebar — lives under `$XDG_DATA_HOME/repotics/*.json` keyed by canonical **Project** path, whereas `config.toml` under XDG config home is read-only user settings. Writing associations into the repository would expose workspace-specific Linear project IDs to teammates and other workspaces and would place Repotics state in the user's project tree.

## Decision

- **Store location.** Persist associations in `$XDG_DATA_HOME/repotics/linear-projects.json`, keyed by canonical **Project** path. Do not write anything into the **Project** directory and do not store associations in the **Project index** or `config.toml`.
- **Record.** Each **Linear project association** stores the **Linear workspace** id, the Linear project id and a cached name.
- **Maintenance.** Refresh cached names whenever the signed-in workspace's projects are fetched. On load, prune entries whose canonical **Project** directory no longer exists, matching the other per-project stores. When an associated **Linear project** is deleted, archived or no longer accessible, keep the association visible in the Dashboard with its cached name marked unavailable and offer a Remove action; exclude archived projects from the add picker. Switching to a different **Linear workspace** clears the previous workspace's associations after confirmation, while signing out or an expired session keeps them so re-signing into the same workspace restores them.

## Consequences

- Associations are per user and per workspace and do not travel with a repository, another machine or a teammate.
- Moving or renaming a **Project** loses its associations, like its other per-project state.
- Renaming a **Linear project** keeps the association valid while its cached name updates; stale Linear projects stay visible until the user removes them.
- The **Project** directory stays free of Repotics-specific state.

## Alternatives considered

- **A file inside the project directory (such as `.repotics/linear.json`):** could be committed and shared, but the Linear project IDs are workspace-specific, would be invalid for teammates or other workspaces, and add writes to the project tree; rejected.
- **Store in `config.toml`:** that file is read-only user settings and a single global store does not fit per-project associations; rejected.
- **Store in the SQLite Project index:** the index is disposable derived data and is rebuilt or pruned independently; rejected.
- **Store associations with the encrypted credentials:** couples non-secret project state to keychain availability and would lose associations whenever credentials are discarded; rejected.
- **Silently prune stale Linear projects:** loses the user's explicit association when a project is temporarily inaccessible or archived; rejected.

## Reference links

- [40. Index project files and loaded workspace objects in SQLite](0040-index-project-files-and-workspace-objects-in-sqlite.md)
- [55. Sign in to Linear with OAuth authorization code and PKCE](0055-sign-in-to-linear-with-oauth-authorization-code-and-pkce.md)
- [56. Encrypt Linear credentials with a key in the OS keychain](0056-encrypt-linear-credentials-with-a-key-in-the-os-keychain.md)
- [GLOSSARY.md](../../GLOSSARY.md)
