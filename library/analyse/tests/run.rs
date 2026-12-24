//! The rules A1 to A8 of `../../SPEC.md`, as far as [`decks_analyse::run`] keeps them. What must be written down is a
//! matter of `home`.

mod common;

use common::{Fake, all_news, answer, engine_file, folder, is, job, put, song, songs, wait, wav};
use decks_analyse::{Analyser, Answer, News, beats, key, run, wave};
use decks_types::{AudioId, Damage, Grid};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// What was told about one song, in order.
fn about(news: &[News], id: AudioId) -> Vec<News> {
    let whose = |news: &News| match news {
        News::Begun(id) | News::Unpacked(id, _) | News::Answer(id, ..) | News::NotNow(id, _) | News::Ended(id, _) => {
            *id
        }
    };
    news.iter().filter(|news| whose(news) == id).cloned().collect()
}

/// A1, and the order of the news.
#[test]
fn the_number_of_threads_changes_no_answer() {
    let folder = folder("threads");
    let jobs = songs(&folder, 24, 3);
    for threads in [0, 1, 2, 5, 40] {
        let slow = |name: &'static str| {
            Fake::new(name, move |song, _| {
                std::thread::sleep(Duration::from_millis(1 + (song as u64 * 7) % 9));
                if song == 5 { panic!("five") } else { Ok(Some(answer(name, song))) }
            })
        };
        let all = [slow("beats"), slow("key"), slow("wave")];
        let news = all_news(&jobs, &[&all[0], &all[1], &all[2]], threads);
        for (job, number) in jobs.iter().zip(1..) {
            let answers = ["beats", "key", "wave"].into_iter().enumerate().map(|(which, name)| {
                let broke = Err("The analysis broke off: five.".to_string());
                News::Answer(job.id, which, if number == 5 { broke } else { Ok(answer(name, number)) })
            });
            let mut wanted = vec![News::Begun(job.id), News::Unpacked(job.id, Damage::default())];
            wanted.extend(answers);
            wanted.push(News::Ended(job.id, true));
            assert_eq!(about(&news, job.id), wanted, "song {number} on {threads} threads");
        }
        assert_eq!(news.len(), 24 * 6);
        all.iter().for_each(|one| assert_eq!(one.asked(), (1..=24).collect::<Vec<_>>()));
    }
}

/// A2: only what is missing is made.
#[test]
fn only_the_missing_answers_are_made() {
    let folder = folder("missing");
    let mut jobs = songs(&folder, 3, 2);
    jobs[0].missing = vec![1];
    jobs[1].missing = vec![0];
    let (beats, key) = (Fake::good("beats"), Fake::good("key"));
    all_news(&jobs, &[&beats, &key], 2);
    assert_eq!((beats.asked(), key.asked()), (vec![2, 3], vec![1, 3]));
    assert_eq!(all_news(&[], &[&beats], 3), []);
}

/// A3: whatever an analyser does, the others go on.
#[test]
fn a_broken_analyser_fails_only_its_own_answer() {
    let folder = folder("broken analyser");
    let jobs = songs(&folder, 8, 2);
    let beats = Fake::new("beats", |song, _| {
        let grid = |bpm, first| {
            Ok(Some(Answer::Grid { grid: Some(Grid { bpm, first, bar: false }), beats_doubt: false, bar_doubt: false }))
        };
        match song {
            1 => Err("no beat in one".into()),
            2 => panic!("two broke {}", song * 10),
            3 => std::panic::panic_any(42),
            4 => Ok(Some(answer("beats", [1, 2, 3][std::hint::black_box(song as usize)]))),
            5 => grid(f64::INFINITY, 0.0),
            6 => grid(120.0, -0.1),
            7 => Ok(None),
            _ => Ok(Some(answer("beats", song))),
        }
    });
    let key = Fake::good("key");
    let news = all_news(&jobs, &[&beats, &key], 3);
    let texts =
        ["no beat in one", "two broke 20", "no reason given", "out of bounds", "impossible", "impossible", "no answer"];
    for ((job, number), text) in jobs.iter().zip(1..).zip(texts) {
        let news = about(&news, job.id);
        assert!(matches!(&news[2], News::Answer(_, 0, Err(why)) if why.contains(text)), "{number}: {news:?}");
        assert_eq!(news[3..], [News::Answer(job.id, 1, Ok(answer("key", number))), News::Ended(job.id, true)]);
    }
    assert_eq!(about(&news, jobs[7].id)[2], News::Answer(jobs[7].id, 0, Ok(answer("beats", 8))));
}

/// A3: a file that has the start of music, but nothing that can be unpacked, fails for all analysers.
#[test]
fn a_song_that_cant_be_unpacked_fails() {
    let folder = folder("unpack");
    let mut alac = std::fs::read(engine_file("alac_s16.m4a")).unwrap();
    let name = alac.windows(4).rposition(|name| name == b"alac").unwrap();
    // More bits for each number than there can be.
    alac[name + 13] = 200;
    let jobs = [job(&put(&folder, "bad.m4a", &alac), 2), job(&put(&folder, "1.wav", &song(1)), 2)];
    let news = all_news(&jobs, &[&Fake::good("beats"), &Fake::good("key")], 2);
    let bad = about(&news, jobs[0].id);
    assert!(matches!(&bad[1], News::Answer(_, 0, Err(why)) if why.contains("can't be unpacked")), "{bad:?}");
    assert!(matches!(&bad[2], News::Answer(_, 1, Err(_))), "{bad:?}");
    assert_eq!((bad.len(), &bad[3]), (4, &News::Ended(jobs[0].id, true)));
    assert_eq!(about(&news, jobs[1].id).len(), 5);
}

/// A4: the caller hears that a song begins before anything happens, and can write it down in peace.
#[test]
fn a_song_waits_until_the_caller_wrote_it_down() {
    let folder = folder("begun");
    let jobs = songs(&folder, 6, 1);
    let written = Mutex::new(BTreeSet::new());
    let beats = Fake::new("beats", |song, _| {
        assert!(written.lock().unwrap().contains(&jobs[song as usize - 1].id), "song {song} wasn't written down");
        Ok(Some(answer("beats", song)))
    });
    let caller = std::thread::current().id();
    let mut answers = 0;
    let mut tell = |news| {
        assert_eq!(std::thread::current().id(), caller);
        match news {
            News::Begun(id) => {
                // The file isn't there while the caller writes. Whoever opens it too early sees no music.
                let file = &jobs.iter().find(|job| job.id == id).unwrap().files[0];
                let away = file.with_extension("away");
                std::fs::rename(file, &away).unwrap();
                std::thread::sleep(Duration::from_millis(30));
                std::fs::rename(&away, file).unwrap();
                written.lock().unwrap().insert(id);
            }
            News::Answer(_, _, Ok(_)) => answers += 1,
            News::Answer(..) | News::NotNow(..) => panic!("{news:?}"),
            _ => {}
        }
        Ok::<_, ()>(())
    };
    run(&jobs, &[&beats], 3, &AtomicBool::new(false), &mut tell).unwrap();
    assert_eq!(answers, 6);
}

/// A4: nothing runs beside a song that wants to be alone, wherever it is in the list.
#[test]
fn a_song_can_be_alone() {
    let folder = folder("alone");
    let mut jobs = songs(&folder, 12, 1);
    for number in [1, 5, 6, 12] {
        jobs[number - 1].alone = true;
    }
    let (inside, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let beats = Fake::new("beats", |song, _| {
        most.fetch_max(inside.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        let beside = inside.fetch_sub(1, Ordering::SeqCst) - 1;
        assert!(beside == 0 || ![1, 5, 6, 12].contains(&song), "{beside} songs beside song {song}");
        Ok(Some(answer("beats", song)))
    });
    let news = all_news(&jobs, &[&beats], 4);
    assert_eq!(news.iter().filter(|news| matches!(news, News::Answer(_, _, Ok(_)))).count(), 12, "{news:?}");
    assert!(most.load(Ordering::SeqCst) > 1, "the others don't wait");
    // From its beginning to its end, nobody else says anything.
    for job in jobs.iter().filter(|job| job.alone) {
        let from = news.iter().position(|news| *news == News::Begun(job.id)).unwrap();
        assert_eq!(news[from..from + 4], about(&news, job.id)[..]);
    }
}

/// A4: also in what the caller hears. If the next song began before this one has ended, a program that dies in between
/// would have written down two songs in progress, and nobody would know which one of them it was.
#[test]
fn a_song_that_is_alone_has_ended_before_the_next_one_begins() {
    let folder = folder("alone in the news");
    let mut jobs = songs(&folder, 12, 1);
    jobs.iter_mut().step_by(2).for_each(|job| job.alone = true);
    let beats = Fake::good("beats");
    for round in 0..200 {
        let mut inside = Vec::new();
        for news in all_news(&jobs, &[&beats], 4) {
            match news {
                News::Begun(id) => inside.push(id),
                News::Ended(id, _) => inside.retain(|other| *other != id),
                _ => {}
            }
            let alone = jobs.iter().any(|job| job.alone && inside.contains(&job.id));
            assert!(!alone || inside.len() == 1, "round {round}: {inside:?}");
        }
    }
}

/// As many songs at once as there are threads.
#[test]
fn as_many_songs_at_once_as_threads() {
    let folder = folder("at once");
    let jobs = songs(&folder, 9, 1);
    let (state, more) = (Mutex::new((0, 0)), Condvar::new());
    let together = Fake::new("beats", |song, _| {
        let mut now = state.lock().unwrap();
        now.0 += 1;
        now.1 = now.1.max(now.0);
        more.notify_all();
        // Waits until three are here, so that the test sees them together.
        let (mut now, _) = more.wait_timeout_while(now, Duration::from_secs(5), |now| now.1 < 3).unwrap();
        now.0 -= 1;
        Ok(Some(answer("beats", song)))
    });
    all_news(&jobs, &[&together], 3);
    assert_eq!(state.lock().unwrap().1, 3);
}

/// A6: no new song begins, what was finished is told, and an analyser in the middle of its work hears of it.
#[test]
fn stop_begins_no_new_song() {
    let folder = folder("stop");
    let jobs = songs(&folder, 30, 2);
    for threads in [1, 3] {
        let stop = AtomicBool::new(false);
        let heard = AtomicUsize::new(0);
        // It takes a minute, like the AI model, and looks at `stop` on the way.
        let slow = Fake::new("beats", |song, over| {
            if song < 4 {
                return Ok(Some(answer("beats", song)));
            }
            stop.store(true, Ordering::Relaxed);
            wait("stop", || is(over));
            heard.fetch_add(1, Ordering::Relaxed);
            Ok(None)
        });
        let key = Fake::good("key");
        let mut news = Vec::new();
        let start = Instant::now();
        let mut tell = |new| {
            news.push(new);
            Ok::<_, ()>(())
        };
        run(&jobs, &[&slow, &key], threads, &stop, &mut tell).unwrap();
        assert!(start.elapsed() < Duration::from_secs(3));
        // No song after the stop: each thread has at most one that waits for it. One thread takes them in order. With
        // three, song 4 can come to its analyser before the songs 2 and 3, and then these are stopped too.
        let begun = slow.asked().len();
        assert!((if threads == 1 { 4 } else { 1 }..=3 + threads).contains(&begun), "{begun} songs");
        assert!((1..=threads).contains(&heard.load(Ordering::Relaxed)));
        for (job, number) in jobs.iter().zip(1..) {
            let news = about(&news, job.id);
            match number {
                1..4 if threads == 1 => assert_eq!((news.len(), news.last()), (5, Some(&News::Ended(job.id, true)))),
                // Another thread can have stopped it at any place, but it always has an end.
                _ if news.is_empty() => assert!(number > 3),
                _ => assert!(matches!(news.last(), Some(News::Ended(_, _))) && news[0] == News::Begun(job.id)),
            }
        }
        // A run that finds `stop` already true does nothing.
        let mut nothing = |news| panic!("{news:?}");
        run::<()>(&jobs, &[&slow, &key], threads, &stop, &mut nothing).unwrap();
        assert_eq!((slow.asked(), key.asked().len() <= begun), (vec![], true));
    }
}

/// When the caller can't save any more, nobody works for hours for nothing.
#[test]
fn an_error_of_the_caller_stops_the_workers() {
    let folder = folder("error");
    let jobs = songs(&folder, 20, 1);
    let beats = Fake::new("beats", |song, over| {
        if song > 3 {
            wait("the error", || is(over));
            return Ok(None);
        }
        Ok(Some(answer("beats", song)))
    });
    // At each kind of news.
    let kinds: [fn(&News) -> bool; 4] = [
        |news| matches!(news, News::Begun(_)),
        |news| matches!(news, News::Unpacked(..)),
        |news| matches!(news, News::Answer(..)),
        |news| matches!(news, News::Ended(..)),
    ];
    for kind in kinds {
        let start = Instant::now();
        let mut left = 3;
        let mut over = false;
        let mut tell = |news| {
            assert!(!over, "told after the error: {news:?}");
            left -= i32::from(kind(&news));
            over = left == 0;
            if over { Err("the disk is full") } else { Ok(()) }
        };
        assert_eq!(run(&jobs, &[&beats], 3, &AtomicBool::new(false), &mut tell), Err("the disk is full"));
        assert!(start.elapsed() < Duration::from_secs(3));
        assert!(beats.asked().len() <= 6);
    }
}

/// A caller that panics doesn't leave the workers alone either.
#[test]
fn a_panic_of_the_caller_comes_through() {
    let folder = folder("panic");
    let jobs = songs(&folder, 5, 1);
    let beats = Fake::new("beats", |_, over| {
        wait("the panic", || is(over));
        Ok(None)
    });
    let panics = || {
        run::<()>(&jobs, &[&beats], 2, &AtomicBool::new(false), &mut |news| match news {
            News::Unpacked(..) => panic!("the caller broke"),
            _ => Ok(()),
        })
    };
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(panics)).is_err());
}

/// A7: a file that is gone, or holds other music now, gives no answer. Another file of the same song does.
#[test]
fn an_answer_never_belongs_to_another_song() {
    let folder = folder("replaced");
    let mut jobs = songs(&folder, 4, 1);
    std::fs::write(&jobs[0].files[0], song(9)).unwrap();
    std::fs::remove_file(&jobs[1].files[0]).unwrap();
    std::fs::write(&jobs[2].files[0], "no music any more").unwrap();
    // The first one is gone, the second one is another song, the third one is right.
    let copy = put(&folder, "copy.wav", &song(4));
    jobs[3].files = vec![folder.join("nothing.wav"), jobs[0].files[0].clone(), copy];
    let wave = Fake::good("wave");
    let news = all_news(&jobs, &[&wave], 2);
    for job in &jobs[..3] {
        let news = about(&news, job.id);
        assert!(
            matches!(&news[..], [News::Begun(_), News::NotNow(_, why), News::Ended(_, true)] if why.ends_with('.')),
            "{news:?}"
        );
    }
    assert_eq!(about(&news, jobs[3].id)[2], News::Answer(jobs[3].id, 0, Ok(answer("wave", 4))));
}

/// A8: damage is told, and a file that is really cut still gets its answers.
#[test]
fn damage_is_told() {
    let folder = folder("damage");
    let read = |name: &str| std::fs::read(engine_file(name)).unwrap();
    let mp3 = read("mp3_xing.mp3");
    // Less sound than the start of the file says.
    let cut = put(&folder, "cut.mp3", &mp3[..mp3.len() / 2]);
    let cut_wav = put(&folder, "cut.wav", &wav(44_100, &[5; 40_000], &[], &[])[..50_000]);
    let mut flac = read("flac_s16.flac");
    let place = flac.len() * 2 / 3;
    flac[place..place + 60].fill(0x55);
    let damaged = put(&folder, "damaged.flac", &flac);
    let jobs = [&cut, &cut_wav, &damaged, &engine_file("mp3_xing.mp3")].map(|file| job(file, 1));
    let news = all_news(&jobs, &[&Fake::good("wave")], 1);
    let damage = jobs.each_ref().map(|job| match about(&news, job.id)[..] {
        [_, News::Unpacked(_, damage), News::Answer(_, 0, Ok(_)), News::Ended(_, true)] => damage,
        ref other => panic!("{other:?}"),
    });
    assert_eq!(damage[0], Damage { silent: 0.0, cut: true });
    assert_eq!(damage[1], Damage { silent: 0.0, cut: true });
    assert!(damage[2].silent > 0.01 && damage[2].silent < 0.15, "{:?}", damage[2]);
    assert_eq!(damage[3], Damage::default());
}

/// The real analysers on files where there is nothing to find.
#[test]
fn a_silent_file_and_a_very_short_one() {
    let folder = folder("silent");
    let slow = put(&folder, "slow.wav", &wav(4_000, &[7; 20_000], &[], &[]));
    let silent = put(&folder, "silent.wav", &wav(44_100, &[0; 88_200], &[], &[]));
    let short = put(&folder, "short.wav", &wav(44_100, &[7, 7], &[], &[]));
    let jobs = [silent, short, slow].map(|file| job(&file, 3));
    let all = [beats(None, 1).unwrap(), key(), wave()];
    let all: Vec<&dyn Analyser> = all.iter().map(|one| &**one).collect();
    let news = all_news(&jobs, &all, 2);
    for job in &jobs[..2] {
        let news = about(&news, job.id);
        let nothing = Answer::Grid { grid: None, beats_doubt: true, bar_doubt: true };
        assert_eq!(news[2], News::Answer(job.id, 0, Ok(nothing)));
        assert_eq!(news[3], News::Answer(job.id, 1, Ok(Answer::Key { key: None, doubt: false })));
        assert!(
            matches!(&news[4], News::Answer(_, 2, Ok(Answer::Wave(bytes))) if decks_wave::Wave::from_bytes(bytes).is_ok())
        );
    }
    // The slowest rate that there is (rule A11): all three can work with it.
    let news = about(&news, jobs[2].id);
    assert!(news[2..5].iter().all(|news| matches!(news, News::Answer(_, _, Ok(_)))), "{news:?}");
    // A slower one never gets this far, and the owner hears why.
    let slower = put(&folder, "slower.wav", &wav(1_000, &[7; 5_000], &[], &[]));
    assert!(decks_analyse::identify(&slower).unwrap_err().contains("1000 samples"));
}
