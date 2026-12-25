//! The controls. In the box they are knobs and sliders that somebody reads all the time. Here they are lines of text.
//!
//! - `turn NAME VALUE` moves one control, such as `turn Slider(A) 0.5`. The names are those of [`Control`];
//! - `ready` says that every control has been sent once. Before that, the card gets silence;
//! - `pull A` ends the connection of a player;
//! - `look` is answered with one line of JSON.

use crate::card::Told;
use crate::clock::Clock;
use crate::input::Line;
use mixer_core::Control;
use mixer_live::{Nanos, Shared, View, Watch};
use std::fmt::Write as _;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The longest line that anybody needs.
const LONGEST: usize = 200;

/// When the controls were last known to be where the hands are. 0 as long as they never were.
#[derive(Debug, Default)]
pub struct Known(AtomicU64);

impl Known {
    /// Everything that a hand had done by this moment has been read.
    pub fn at(&self) -> Nanos {
        self.0.load(Ordering::Acquire)
    }

    pub fn set(&self, moment: Nanos) {
        self.0.store(moment, Ordering::Release);
    }
}

pub struct Hands {
    pub shared: Arc<Shared>,
    pub known: Arc<Known>,
    pub told: Arc<Told>,
    pub lines: [Arc<Line>; 2],
    pub not_saved: Arc<AtomicU64>,
    pub clock: Clock,
}

fn control(name: &str) -> Option<Control> {
    Control::ALL.into_iter().find(|control| format!("{control:?}").eq_ignore_ascii_case(name))
}

impl Hands {
    /// Whoever connects has the hands on the controls. When that connection ends, everything stays where it is.
    pub fn listen(&self, at: &UnixListener) {
        let mut watch = Watch::default();
        for stream in at.incoming() {
            let Ok(mut stream) = stream else { continue };
            if stream.set_read_timeout(Some(Duration::from_millis(2))).is_ok() {
                self.serve(&mut stream, &mut watch);
            }
        }
    }

    fn serve(&self, stream: &mut UnixStream, watch: &mut Watch) {
        let (mut text, mut some, mut ready) = (Vec::new(), [0; 4096], false);
        loop {
            // The time from before the look. What a hand did after it may not have been read.
            let began = self.clock.now();
            match stream.read(&mut some) {
                Ok(0) => return,
                Ok(count) => text.extend(some.iter().take(count)),
                Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if ready {
                        self.known.set(began);
                    }
                    continue;
                }
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return,
            }
            while let Some(end) = text.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = text.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line);
                let answer = match self.act(line.trim(), &mut ready, watch) {
                    Ok(None) => continue,
                    Ok(Some(answer)) => answer,
                    Err(why) => format!("{{\"error\": {why:?}}}"),
                };
                if stream.write_all(format!("{answer}\n").as_bytes()).is_err() {
                    return;
                }
            }
            if text.len() > LONGEST {
                return;
            }
        }
    }

    fn act(&self, line: &str, ready: &mut bool, watch: &mut Watch) -> Result<Option<String>, String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["turn", name, value] => {
                let control = control(name).ok_or_else(|| format!("there is no control {name}"))?;
                let value = value.parse::<f32>().ok().filter(|value| value.is_finite());
                self.shared.turn(control, value.ok_or("a control needs a number")?);
                Ok(None)
            }
            ["ready"] => {
                *ready = true;
                Ok(None)
            }
            ["pull", name] => {
                let [a, b] = &self.lines;
                match *name {
                    "A" => a.pull(),
                    "B" => b.pull(),
                    _ => return Err("there are only A and B".into()),
                }
                Ok(None)
            }
            ["look"] => {
                let now = self.clock.now();
                Ok(Some(self.json(&self.shared.look(watch, now), now)))
            }
            _ => Err("it can be turn, ready, pull or look".into()),
        }
    }

    fn json(&self, view: &View, now: Nanos) -> String {
        let of = |count: &AtomicU64| count.load(Ordering::Relaxed);
        let mut text = format!(
            "{{\"now\": {now}, \"card\": \"{}\", \"losses\": {}, \"blocks\": {}, \"late\": {}, \"left_out\": {}, \
             \"closed\": {}, \"not_saved\": {}, \"players\": [",
            view.card,
            view.losses,
            self.shared.blocks(),
            of(&self.told.late),
            of(&self.told.left_out),
            of(&self.told.closed),
            of(&self.not_saved)
        );
        for (i, (seen, line)) in view.players.iter().zip(&self.lines).enumerate() {
            let _ = write!(
                text,
                "{}{{\"state\": \"{}\", \"reserve\": {:.1}, \"line\": {}, \"ppm\": {:.1}, \"stops\": {}, \
                 \"connections\": {}, \"jumps\": {}}}",
                if i > 0 { ", " } else { "" },
                seen.state,
                seen.reserve,
                seen.line,
                seen.ppm,
                seen.stops,
                of(&line.connections),
                of(&line.jumps)
            );
        }
        let levels = view.levels.map_or("null".into(), |levels| format!("{levels:.4?}"));
        // The sentences are ours, and Rust writes such text as JSON does.
        let _ = write!(text, "], \"levels\": {levels}, \"says\": {:?}}}", view.says());
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer_core::Channel;

    #[test]
    fn every_control_has_a_name() {
        for one in Control::ALL {
            assert_eq!(control(&format!("{one:?}")), Some(one));
        }
        assert_eq!(control("slider(b)"), Some(Control::Slider(Channel::B)));
        assert_eq!((control("Slider"), control("")), (None, None));
    }
}
