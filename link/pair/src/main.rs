//! ```text
//! deck-pair player --number 1 --stick FOLDER --lends     has the stick, and lends it
//! deck-pair player --number 2 --copies FOLDER            has none
//! deck-pair try FOLDER                                   makes a stick, starts both, and pulls the cable
//! ```
use deck_pair::player::{Who, run};
use deck_pair::stand;
use std::error::Error;
use std::ffi::OsString;

const HOW: &str = "deck-pair player --number N [--stick FOLDER [--lends]] [--copies FOLDER], or deck-pair try FOLDER";

fn who(mut args: impl Iterator<Item = OsString>) -> Result<Who, Box<dyn Error>> {
    let mut who = Who { number: 1, ..Who::default() };
    while let Some(arg) = args.next() {
        let mut next = || args.next().ok_or(HOW);
        match arg.to_str() {
            Some("--number") => who.number = next()?.to_string_lossy().parse()?,
            Some("--stick") => who.stick = Some(next()?.into()),
            Some("--copies") => who.copies = Some(next()?.into()),
            Some("--lends") => who.lends = true,
            _ => return Err(HOW.into()),
        }
    }
    if who.stick.is_some() == who.copies.is_some() || who.lends && who.stick.is_none() {
        return Err("a player has a stick, or it has a folder for the lists of the other player".into());
    }
    Ok(who)
}

fn main() -> Result<(), Box<dyn Error>> {
    deck_load::give_songs_back();
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|word| word.to_str()) {
        Some("player") => run(who(args)?),
        Some("try") => stand::story(&std::env::current_exe()?, args.next().ok_or(HOW)?.as_ref()),
        _ => Err(HOW.into()),
    }
}
