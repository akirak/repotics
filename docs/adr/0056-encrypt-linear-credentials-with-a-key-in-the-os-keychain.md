# 56. Encrypt Linear credentials with a key in the OS keychain

Date: 2026-12-29

## Status

Amended

Amended by [58. Harden Linear sign-in and credential persistence](0058-harden-linear-sign-in-and-credential-persistence.md).

## Context

A **Linear connection** holds an access token and a refresh token that grant access to one **Linear workspace**. Repotics launches child processes such as the **External editor** and `structurizr-cli` under the same user and inherits the environment, so a plaintext credential file or token in the environment is readable by those processes. The requirement is that child processes cannot directly read the secret. On Linux, an unlocked Secret Service is queryable by other same-user processes, and macOS Keychain access control depends on application signing.

## Decision

- **Encrypted file.** Store the connection's access token, refresh token, expiry and workspace identity in `$XDG_DATA_HOME/repotics/linear/credentials.enc`, with the directory at mode `0700` and the file at mode `0600`. Encrypt with XChaCha20-Poly1305 using a fresh random nonce and an authenticated payload, replacing the file atomically on every write.
- **Key custody.** Generate a random 256-bit data key and keep it in the operating system's keychain: macOS Keychain, or Linux Secret Service through the keyring API. If no keychain is available, sign-in fails with an error toast rather than falling back to plaintext. If a stored file cannot be read or authenticated, treat the connection as signed out and report an error without discarding the file silently.
- **Secret handling.** Decrypt credentials only in the application for API requests. Never pass tokens to child processes, environment variables, command arguments, logs or error messages. Send tokens only in the `Authorization` header to Linear endpoints.
- **Threat boundary.** This protects against a child process directly reading the credential file or inheriting the token. It does not protect against a malicious same-user process that queries an unlocked Secret Service on Linux or against an application whose signing does not protect its keychain item. A passphrase-derived vault is the stronger alternative if that boundary is insufficient.

## Consequences

- Neither the external editor nor `structurizr-cli` can read the token from disk or its environment.
- Signing in requires an unlocked, available OS keychain; minimal Linux sessions without Secret Service cannot connect Linear.
- Losing the keychain item makes stored credentials unreadable and requires signing in again.
- The threat model is explicitly limited to direct reads by child processes, as required.

## Alternatives considered

- **Store the token only in the OS keychain:** has the same same-user boundary and no encrypted file, but does not satisfy the requirement that credentials are stored encrypted; rejected.
- **Passphrase-derived vault:** Argon2id from a passphrase entered per launch would protect against a same-user child that queries a keychain, at the cost of a prompt on every launch; kept as the stronger alternative if the threat model changes.
- **Encrypt with a key stored beside the file:** obfuscates the token without protecting it from a process that can read user files; rejected.
- **Plaintext JSON under XDG data or `config.toml`:** directly readable by child processes and backups; rejected.
- **Platform sealing such as TPM or Secure Enclave:** not portable across the Linux and macOS targets for an initial integration.

## Reference links

- [55. Sign in to Linear with OAuth authorization code and PKCE](0055-sign-in-to-linear-with-oauth-authorization-code-and-pkce.md)
- [57. Store Linear project associations in per-user XDG data](0057-store-linear-project-associations-in-per-user-xdg-data.md)
- [GLOSSARY.md](../../GLOSSARY.md)
