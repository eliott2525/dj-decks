//! The rules of `screen/SPEC.md`, checked from the outside: this file starts `deck-screen --robot`, presses, touches and
//! looks. It was written from the rules alone, by someone who hasn't read the code of the program. When one of these tests
//! and the code disagree, the SPEC decides, and nothing else.

#[path = "rules/robot.rs"]
mod robot;

#[path = "rules/files.rs"]
mod files;
#[path = "rules/lists.rs"]
mod lists;
#[path = "rules/loading.rs"]
mod loading;
#[path = "rules/presses.rs"]
mod presses;
#[path = "rules/question.rs"]
mod question;
#[path = "rules/search.rs"]
mod search;
#[path = "rules/waveform.rs"]
mod waveform;
#[path = "rules/way_back.rs"]
mod way_back;
