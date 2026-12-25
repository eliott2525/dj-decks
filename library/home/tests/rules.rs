//! One test or more for each rule that the trial didn't have. Each test names its rule in `../../SPEC.md`.

#[path = "rules/backups.rs"]
mod backups;
mod common;
#[path = "rules/deaths.rs"]
mod deaths;
#[path = "rules/files.rs"]
mod files;
#[path = "rules/lists.rs"]
mod lists;
#[path = "rules/missing.rs"]
mod missing;
#[path = "rules/passes.rs"]
mod passes;
#[path = "rules/playlists.rs"]
mod playlists;
#[path = "rules/said.rs"]
mod said;
