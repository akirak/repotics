# 55. Sign in to Linear with OAuth authorization code and PKCE

Date: 2026-12-29

## Status

Amended

Amended by [58. Harden Linear sign-in and credential persistence](0058-harden-linear-sign-in-and-credential-persistence.md).

## Context

Repotics adds an initial Linear integration: the user signs in to a **Linear workspace**, associates **Linear project**s with a **Project**, and manages their issues on the **Linear tab**. Linear supports personal API keys and OAuth 2.0. An MIT-licensed desktop binary cannot keep an OAuth client secret confidential, and pasted personal API keys are long-lived credentials created and revoked outside Repotics. Linear's authorization-code flow supports PKCE for public clients, requires at least one registered absolute HTTP(S) redirect URI, issues 24-hour access tokens and rotating 30-day refresh tokens.

## Decision

- **Application identity.** Register a public OAuth application for Repotics in Linear and ship its `client_id` in the application. Never ship or require a client secret. Use the authorization-code grant with PKCE `S256` and a random `state`; request `actor=user` and `scope=read,issues:create`, and never `write`, `admin`, `prompt=consent` or client-credentials tokens.
- **Redirect and browser handshake.** Open `https://linear.app/oauth/authorize` through `open` and listen on `127.0.0.1:<fixed port>` at `/oauth/callback`, registered as the application's redirect URI. Validate `state`, exchange `code` and `code_verifier` at `https://api.linear.app/oauth/token` without a client secret, render a minimal completion page, and stop after one callback or five minutes. If the fixed port cannot bind, fail sign-in with a toast instead of trying other ports or a custom URI scheme.
- **One connection.** Repotics holds one **Linear connection** to one **Linear workspace** at a time. Signing in to a different workspace requires confirmation and clears the previous workspace's **Linear project association**s.
- **Token lifetime.** Refresh the access token before expiry and retry once after a `401`; persist each rotated token pair atomically. When a refresh token expires or is revoked, discard credentials, treat the connection as signed out with a toast, and keep associations so signing back into the same workspace restores them. Sign out revokes the token at `POST /oauth/revoke` on a best-effort basis and deletes local credentials.

## Consequences

- Users sign in through a browser instead of pasting a long-lived API key; the binary holds no client secret.
- The connection is scoped to one workspace; connecting another workspace removes the previous workspace's associations after confirmation.
- The public `client_id` is configuration, not a secret; anyone can inspect it.
- Repotics must refresh rotating tokens on the desktop and handle expired or revoked authorizations without losing associations.
- Sign-in is unavailable while the fixed loopback port is occupied.

## Alternatives considered

- **Personal API keys:** no OAuth application is needed, but the user must create and revoke long-lived keys by hand and the flow is not a sign-in; rejected.
- **Confidential OAuth client with an embedded client secret:** the secret is extractable from the open-source binary and can be abused by anyone; rejected.
- **Several concurrent connections:** would require per-workspace credential management and a board spanning workspaces; one connection keeps associations unambiguous for the initial integration.
- **Custom URI scheme or arbitrary loopback ports:** a custom scheme needs operating-system handler registration and packaging, while Linear requires a registered absolute redirect URI, making a fixed loopback port the simplest portable choice.
- **Request the `write` scope:** broader than the agreed issue operations; `read,issues:create` covers reading the workspace and creating or updating issues.
- **Keep previous-workspace associations hidden after switching:** leaves inaccessible entries with no way to manage them until another sign-in; confirm-and-clear is predictable.

## Reference links

- [56. Encrypt Linear credentials with a key in the OS keychain](0056-encrypt-linear-credentials-with-a-key-in-the-os-keychain.md)
- [57. Store Linear project associations in per-user XDG data](0057-store-linear-project-associations-in-per-user-xdg-data.md)
- [Linear OAuth 2.0 authentication](https://linear.app/developers/oauth-2-0-authentication)
- [GLOSSARY.md](../../GLOSSARY.md)
