//! The robot of the rules, started with other surroundings: something between it and its files, or little memory.
use crate::robot::Seen;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

pub struct Wired {
    pub child: Child,
    orders: ChildStdin,
    answers: Receiver<String>,
    log: Vec<String>,
}

impl Wired {
    /// `program` starts `deck-screen --robot` with whatever it needs around it.
    pub fn start(mut program: Command) -> Wired {
        let log = vec![format!("{program:?}")];
        let mut child = program.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("the program starts");
        let orders = child.stdin.take().expect("it listens");
        let answers = BufReader::new(child.stdout.take().expect("it answers"));
        let (to, from) = channel();
        std::thread::spawn(move || answers.lines().map_while(Result::ok).try_for_each(|line| to.send(line)));
        Wired { child, orders, answers: from, log }
    }

    pub fn story(&self) -> String {
        self.log.join("\n")
    }

    pub fn say(&mut self, order: &str) -> Seen {
        self.log.push(order.to_owned());
        writeln!(self.orders, "{order}").and_then(|()| self.orders.flush()).expect("the program listens");
        let answer = self.answers.recv_timeout(Duration::from_secs(70));
        let answer = answer.unwrap_or_else(|why| panic!("no answer ({why}) to: {}", self.story()));
        let seen = Seen(serde_json::from_str(&answer).expect("JSON"));
        assert!(seen.yes("/ok"), "{answer}\n{}", self.story());
        seen
    }

    pub fn all(&mut self, orders: &[&str]) {
        for order in orders {
            self.say(order);
        }
    }

    pub fn wait(&mut self, ms: u64) {
        self.say(&format!("wait {ms}"));
    }

    pub fn deck(&mut self) -> Seen {
        self.say("deck")
    }

    pub fn state(&mut self) -> Seen {
        let mut seen = self.say("state");
        // On a busy computer, the first picture can take longer than the robot waits for it.
        for _ in 0..40 {
            if !seen.yes("/frozen") {
                break;
            }
            self.wait(50);
            seen = self.say("state");
        }
        assert!(!seen.yes("/frozen"), "the drawing stands still for 2 seconds\n{}", self.story());
        assert_eq!(seen.count("/panics"), 0, "a part crashed\n{}", self.story());
        seen
    }

    pub fn lists(&mut self) {
        if self.state().screen() != "browse" {
            self.say("tap browse");
        }
        self.wait(400);
        assert_eq!(self.state().screen(), "browse");
    }
}

impl Drop for Wired {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking() {
            eprintln!("What the robot was told:\n{}", self.story());
        }
    }
}
