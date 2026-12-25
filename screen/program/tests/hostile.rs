//! A DJ who wants the player to fail: random hands, long evenings, bad files, and a stick that goes at the wrong moment.
//! Each test drives `deck-screen --robot` from the outside. A test that is `ignore`d with "shows a fault" is a fault that
//! somebody still has to repair.
//!
//! `HOSTILE_SCRIPTS=500 cargo test --test hostile random` runs more random scripts, and `HOSTILE_SEED=17` only that one.

#[allow(dead_code)]
#[path = "rules/robot.rs"]
mod robot;

#[path = "hostile/clock.rs"]
mod clock;
#[path = "hostile/edge.rs"]
mod edge;
#[path = "hostile/evening.rs"]
mod evening;
#[path = "hostile/files.rs"]
mod files;
#[path = "hostile/hands.rs"]
mod hands;
#[path = "hostile/manual.rs"]
mod manual;
#[path = "hostile/memory.rs"]
mod memory;
#[path = "hostile/prepared.rs"]
mod prepared;
#[path = "hostile/sounds.rs"]
mod sounds;
#[path = "hostile/stick.rs"]
mod stick;
#[path = "hostile/wired.rs"]
mod wired;
