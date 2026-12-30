# 58. Harden Linear sign-in and credential persistence

Date: 2026-12-30

## Status

Accepted

Amends [55. Sign in to Linear with OAuth authorization code and PKCE](0055-sign-in-to-linear-with-oauth-authorization-code-and-pkce.md): verified callbacks, serialized token refresh and revocation of unused tokens.

Amends [56. Encrypt Linear credentials with a key in the OS keychain](0056-encrypt-linear-credentials-with-a-key-in-the-os-keychain.md): private file modes applied when the file is created.

Amends [57. Store Linear project associations in per-user XDG data](0057-store-linear-project-associations-in-per-user-xdg-data.md): atomic private writes and preservation of a corrupt associations file.

## Context

The initial **Linear connection** flow ended sign-in on the first request to its loopback listener, whatever its contents, so a web page or local process could abort sign-in with a forged callback. Independent background operations shared one **Linear workspace** connection: concurrent refreshes could overwrite a newer token pair, and a stale refresh failure could delete valid credentials as an expired session. The credential and **Linear project association** stores created files before they applied private modes, and Repotics replaced an unreadable associations file with an empty store.

## Decision

- **Verify before ending sign-in.** Complete sign-in only for a callback whose `state` matches the pending sign-in. Reject a request with a wrong or missing `state`, an error response without the pending `state`, or malformed query syntax with `400` and keep listening until the matching callback or the five-minute deadline. End sign-in with the reported error only when an authorization denial carries the pending `state`.
- **Serialize token rotation.** Hold a refresh lock across reading stored credentials, refreshing at the token endpoint, and saving the rotated pair. Adopt a newer pair persisted by another task before refreshing, after a refresh failure, and before saving, and never replace the active pair with an older authorization. Treat a refresh error as an expired session only when the failing refresh token is the active connection's token.
- **Revoke unused tokens.** Revoke the token issued by a sign-in that the user cancels, that a newer sign-in supersedes, or that fails to persist, on the same best-effort basis as sign-out.
- **Create private files with private modes.** Create the credential directory with mode `0700` and the credential temp file and associations file with mode `0600` at creation on Unix, keeping the post-create permission check for existing paths.
- **Write associations atomically and keep corrupt files.** Write `linear-projects.json` through a temporary file and atomic rename. Leave a malformed or unreadable associations file untouched, report the read or parse error, and start from an empty in-memory store for the session.

## Consequences

- A stray request from a browser page or local process cannot abort an in-progress Linear sign-in or place its text in the application.
- Concurrent Linear operations cannot rotate the refresh token twice, overwrite a newer pair, or sign the user out by presenting a stale token.
- A cancelled or discarded sign-in authorization stops granting access at Linear.
- Credential and association files stay owner-only from their first instant on disk, and a torn association write cannot destroy existing associations.
- Refresh failures caused by an unreadable keychain or file report an error instead of signing the user out.
- An unreadable associations file leaves the session without associations until the file is repaired.

## Alternatives considered

- **End sign-in on the first callback request:** a forged request lets any page cancel sign-in; rejected.
- **Rely on the refresh token replay window:** Linear's 30-minute replay grace still lets concurrent tasks overwrite newer credentials and lets a stale failure delete a valid session; rejected.
- **Apply private modes after creation:** leaves a window where another local user can list the directory or open the empty temp file; rejected.
- **Replace an unparseable associations store with an empty one:** discards associations on a partial write or corruption; rejected.

## Reference links

- [55. Sign in to Linear with OAuth authorization code and PKCE](0055-sign-in-to-linear-with-oauth-authorization-code-and-pkce.md)
- [56. Encrypt Linear credentials with a key in the OS keychain](0056-encrypt-linear-credentials-with-a-key-in-the-os-keychain.md)
- [57. Store Linear project associations in per-user XDG data](0057-store-linear-project-associations-in-per-user-xdg-data.md)
- [GLOSSARY.md](../../GLOSSARY.md)
