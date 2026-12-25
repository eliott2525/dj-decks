//! What `deck-screen` is made of. The window, the panel and the robot all use the same [`show::Show`] and the same
//! [`deck::DeckHandle`]. The rules are in `../SPEC.md`.

pub mod bench;
pub mod board;
pub mod clock;
pub mod deck;
pub mod drawing;
pub mod events;
pub mod keys;
pub mod made_up;
pub mod music;
pub mod options;
#[cfg(target_os = "linux")]
pub mod panel;
pub mod picture;
pub mod robot;
pub mod settings;
pub mod show;
pub mod sound;
pub mod told;
pub mod turned;
pub mod window;
