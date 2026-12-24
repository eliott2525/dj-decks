//! Reads what was typed.

use decks_sync::Problem;
use std::collections::VecDeque;

/// What was typed after the name of the program.
pub struct Args {
    words: Vec<String>,
    /// Name and value. A switch has an empty value.
    options: Vec<(&'static str, String)>,
}

/// Every option that takes a value.
const VALUES: [&str; 15] = [
    "library",
    "model",
    "threads",
    "bpm",
    "beat",
    "first",
    "move",
    "key",
    "found",
    "right",
    "from",
    "goes-with",
    "sort",
    "limit",
    "playlist",
];
/// Every option without one.
const SWITCHES: [&str; 15] = [
    "all",
    "again",
    "check",
    "half",
    "double",
    "next-beat",
    "no-beat",
    "deep",
    "repair-files",
    "remove-songs",
    "in-parts",
    "keep-in",
    "test-folder",
    "test-image",
    "help",
];

impl Args {
    pub fn read(typed: impl IntoIterator<Item = String>) -> Result<Args, Problem> {
        let mut typed: VecDeque<String> = typed.into_iter().collect();
        let mut args = Args { words: Vec::new(), options: Vec::new() };
        while let Some(word) = typed.pop_front() {
            let Some(option) = word.strip_prefix("--") else {
                args.words.push(word);
                continue;
            };
            // Everything after `--` is a word, also when it looks like an option.
            if option.is_empty() {
                args.words.extend(typed);
                break;
            }
            let (name, given) = match option.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (option, None),
            };
            if let Some(name) = SWITCHES.iter().find(|known| **known == name).filter(|_| given.is_none()) {
                args.options.push((name, String::new()));
            } else if let Some(name) = VALUES.iter().find(|known| **known == name) {
                let next = |typed: &mut VecDeque<String>| typed.pop_front().filter(|next| !next.starts_with("--"));
                let value = given.or_else(|| next(&mut typed));
                args.options.push((name, value.ok_or_else(|| Problem(format!("--{name} needs a value after it.")))?));
            } else {
                return Err(Problem(format!("There is no option --{name}. Type `decks-library help`.")));
            }
        }
        Ok(args)
    }

    /// The command, and what comes after it.
    pub fn command(&self) -> (&str, &[String]) {
        self.words.split_first().map_or(("help", &[]), |(first, rest)| (first, rest))
    }

    /// The one word that the command needs.
    pub fn one(&self, what: &str) -> Result<&str, Problem> {
        match self.command().1 {
            [one] => Ok(one),
            [] => Err(Problem(format!("Type {what} after `{}`.", self.command().0))),
            [_, extra, ..] => Err(Problem(format!("`{}` needs only {what}. What is \"{extra}\"?", self.command().0))),
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(known, _)| *known == name)
    }

    /// The last one counts, when it was given twice.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(known, _)| *known == name).map(|(_, value)| value.as_str())
    }

    pub fn every(&self, name: &str) -> Vec<String> {
        self.options.iter().filter(|(known, _)| *known == name).map(|(_, value)| value.clone()).collect()
    }

    pub fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, Problem> {
        let read = |text: &str| text.parse().map_err(|_| Problem(format!("--{name} needs a number, and not {text}.")));
        self.get(name).map(read).transpose()
    }

    /// An option that this command doesn't know would be left out without a word. So it is an error.
    pub fn only(&self, known: &[&str]) -> Result<(), Problem> {
        let known = |name: &str| known.contains(&name) || name == "library";
        match self.options.iter().find(|(name, _)| !known(name)) {
            Some((name, _)) => Err(Problem(format!("`{}` has no option --{name}.", self.command().0))),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Args, Problem> {
        Args::read(text.split(' ').map(String::from))
    }

    #[test]
    fn words_and_options_can_be_mixed() {
        let args = read("list --bpm 120-128 daft --check punk --bpm=125 -- --odd").unwrap();
        assert_eq!(args.command(), ("list", &["daft".to_string(), "punk".into(), "--odd".into()][..]));
        assert_eq!((args.get("bpm"), args.has("check"), args.has("all")), (Some("125"), true, false));
        assert!(args.only(&["bpm", "check"]).is_ok());
        assert!(args.only(&["bpm"]).is_err());
        assert!(read("write --speed 3").is_err());
        assert!(read("list --bpm").is_err());
        assert!(read("list --bpm --check").is_err());
        assert_eq!(read("correct 3fa9 --move -20").unwrap().number("move").unwrap(), Some(-20.0));
        assert!(read("list --check=yes").is_err());
        assert!(read("list --limit x").unwrap().number::<usize>("limit").is_err());
    }
}
