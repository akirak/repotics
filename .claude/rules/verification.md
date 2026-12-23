# Verification

How to check a change by hand, and how to write the steps for someone else to check it: in a pull request's _How to verify it_, in docs and in chat.

- **Use the crate's own commands.** Run `cargo test`, `cargo run -- architecture/workspace.json` and their flags on the changed code. Run every command once before writing it down.
- **Point the app at a versioned workspace.** The repository's own workspace is `architecture/workspace.json`. Keep tracked workspaces unchanged during verification unless the change under test writes to them.
- **Check the affected surface.** Changes to drawing or layout belong in the native window; changes to the model or parsing are covered by the unit tests in `src/model.rs` and callers.
