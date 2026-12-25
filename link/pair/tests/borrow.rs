//! The player without a stick, when the other one gives strange answers.
use deck_catalogue::{News, Source};
use deck_pair::borrow::{Borrow, Journal};
use deck_pair::lend::Lend;
use deck_pair::stand::{Made, Result, fresh, write_stick};
use deck_screen::music::Music;
use deck_shelf::{Step, Told};
use deck_wire::{Guest, Here, Host, No, Shelf, What, Which};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

const LONG: Made = Made { id: 1, title: "Long", first: 0, seconds: 24, beats: true };

/// Its stick gives a song slowly.
struct Strange {
    lend: Lend,
    /// The next look at whether a song is the right file fails.
    fails: AtomicBool,
    /// The name of the stick, or `None` when it is out.
    name: Mutex<Option<&'static str>>,
}

impl Shelf for Strange {
    fn here(&self) -> std::result::Result<Option<Here>, No> {
        let Some(name) = *self.name.lock().unwrap() else { return Ok(None) };
        Ok(self.lend.here()?.map(|here| Here { name: name.into(), ..here }))
    }

    fn files(&self, which: Which) -> std::result::Result<Vec<(String, u64)>, No> {
        self.lend.files(which)
    }

    fn length(&self, which: Which, what: &What) -> std::result::Result<u64, No> {
        self.lend.length(which, what)
    }

    fn read(&self, which: Which, what: &What, place: u64, count: usize) -> std::result::Result<Vec<u8>, No> {
        if matches!(what, What::Music(_)) {
            sleep(Duration::from_millis(150));
        }
        self.lend.read(which, what, place, count)
    }

    fn check(&self, which: Which, song: [u8; 16]) -> std::result::Result<Option<bool>, No> {
        if self.fails.swap(false, SeqCst) {
            return Err(No::Unreadable("it is broken for a moment".into()));
        }
        self.lend.check(which, song)
    }
}

/// Both players, and the folder of this test.
fn players(name: &str) -> Result<(Borrow, Host<Strange>, Arc<Strange>, PathBuf)> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("borrow").join(name);
    fresh(&folder)?;
    let stick = folder.join("STICK");
    write_stick(&stick, &[LONG])?;
    let strange = Arc::new(Strange { lend: Lend::new(stick), fails: true.into(), name: Some("STICK").into() });
    let (host, guest) = (Host::new(strange.clone()), Arc::new(Guest::new()));
    let (a, b) = UnixStream::pair()?;
    host.plug(a)?;
    guest.plug(b)?;
    let borrow = Borrow::new(guest, 1, folder.join("copies"), Journal::default())?;
    Ok((borrow, host, strange, folder))
}

/// All that B tells its screen until this comes, with the moment of each.
fn until(borrow: &mut Borrow, last: impl Fn(&Told) -> bool) -> Vec<(Instant, Told)> {
    let (begun, mut all) = (Instant::now(), Vec::new());
    while !all.iter().any(|(_, told)| last(told)) {
        assert!(begun.elapsed() < Duration::from_secs(30), "it never came");
        sleep(Duration::from_millis(5));
        all.extend(borrow.told().into_iter().map(|told| (Instant::now(), told)));
    }
    all
}

fn is_ready(told: &Told) -> bool {
    matches!(told, Told::News(News::Source(Source::Ready { .. })))
}

/// B asks again, and has the beats long before all of the song is there. Without them, there would be no loop when the cable
/// goes.
#[test]
fn one_error_doesnt_keep_the_beats_away() -> Result<()> {
    let (mut borrow, host, _, folder) = players("one-error")?;
    until(&mut borrow, is_ready);
    borrow.load(0);
    let all = until(&mut borrow, |told| matches!(told, Told::Load { step: Step::End { .. }, .. }));
    let when = |is: fn(&Step) -> bool| {
        all.iter().find(|(_, told)| matches!(told, Told::Load { step, .. } if is(step))).map(|(at, _)| *at)
    };
    let beats = when(|step| matches!(step, Step::Beats { .. })).expect("the beats come before the end");
    let end = when(|step| matches!(step, Step::End { whole: true })).expect("all of it came");
    assert!(end - beats > Duration::from_secs(1), "only {:?} before the end", end - beats);
    drop((borrow, host));
    Ok(fresh(&folder)?)
}

/// The same stick comes back with another name, or another one with the same library. A screen forgets the songs when it
/// hears a new name. So they come after it, or an empty deck says that there is no music.
#[test]
fn a_new_name_comes_before_its_songs() -> Result<()> {
    let (mut borrow, host, strange, folder) = players("new-name")?;
    until(&mut borrow, is_ready);
    *strange.name.lock().unwrap() = None;
    until(&mut borrow, |told| matches!(told, Told::News(News::Source(Source::Gone { .. }))));
    *strange.name.lock().unwrap() = Some("OTHER");
    let all = until(&mut borrow, is_ready);
    let told: Vec<_> = all
        .iter()
        .filter_map(|(_, told)| match told {
            Told::News(News::Source(source)) => source.named().map(|(name, _)| name.to_owned()),
            Told::News(News::Songs(songs)) => Some(format!("{} song", songs.songs().len())),
            _ => None,
        })
        .collect();
    assert_eq!(told, ["OTHER", "1 song", "OTHER"]);
    drop((borrow, host));
    Ok(fresh(&folder)?)
}
