//! Headphones in the speakers. Deck A has a silent song. Deck B is loud, cued, and its fader is never opened. So on
//! outputs 1 and 2 every number that isn't 0 is the headphones mix. The songs of the list are loud too.
use super::*;

const NAMES: [&str; 6] = ["ears", "boxes", "four", "eight", "twin 1", "twin 2"];

fn plugs(dice: &mut Dice) -> Vec<Socket> {
    let rate = |dice: &mut Dice| [44_100, 48_000, 96_000][dice.next(3)];
    let mut all = Vec::new();
    for id in NAMES {
        if dice.next(3) == 0 {
            continue;
        }
        let channels = match id {
            "four" => [4, 4, 4, 2, 6][dice.next(5)],
            "eight" => [8, 4][dice.next(2)],
            _ => [2, 2, 2, 1, 3][dice.next(5)],
        };
        let name = if id.starts_with("twin") { "USB Audio" } else { id };
        all.push(Socket { name, block: [64, 256, 512, 4800][dice.next(4)], ..socket(id, channels, rate(dice)) });
    }
    if dice.next(2) == 0 {
        all.reverse();
    }
    all
}

/// Two hands, cables and a lid, while the card asks for sound as fast as it can. Gives what was wrong, and how many blocks
/// were heard and how many of them had the headphones mix where it was allowed.
fn hammer(seed: u64, steps: usize, broken: bool) -> (Vec<String>, [u64; 3]) {
    let wrong = Arc::new(Mutex::new(Vec::new()));
    let counts = Arc::new([AtomicU64::new(0), AtomicU64::new(0)]);
    let mut listened = 0;
    let listener: Listener = {
        let (wrong, counts) = (wrong.clone(), counts.clone());
        Arc::new(move |card, out| {
            let channels = card.socket.channels;
            let loud = out.chunks(channels).position(|frame| frame.iter().take(2).any(|n| *n != 0.0));
            counts[0].fetch_add(1, Ordering::Relaxed);
            if let Some(frame) = loud {
                counts[1].fetch_add(1, Ordering::Relaxed);
                if channels > 3 || !card.alone.load(Ordering::Acquire) {
                    let block = card.frames.load(Ordering::Relaxed);
                    let mut wrong = wrong.lock().unwrap();
                    wrong.push(format!("{:?}: frame {frame} after {block}", card.socket));
                }
            }
        })
    };
    let mut dice = Dice(seed);
    let all = [socket("ears", 2, 48_000), socket("four", 4, 48_000), socket("twin 1", 2, 44_100)];
    let rack = Rack::new(&all, 0, listener);
    let mut desk = Desk::new(Box::new(rack.clone()));
    let ask = |desk: &mut Desk, op: &str, args: Value| desk.request(op, &args, rack.now());
    ask(&mut desk, "mixOpen", json!({})).unwrap();
    ask(&mut desk, "mixTurn", json!({"control": "cue", "deck": 1, "value": 1.0})).unwrap();
    let mut log = Vec::new();
    for step in 0..steps {
        let value = dice.next(1000) as f64 / 1000.0;
        let deck = dice.next(2);
        let what = dice.next(if broken { 124 } else { 112 });
        let before = rack.running();
        let done = match what {
            0..=19 => ask(&mut desk, "mixPress", json!({"deck": deck, "press": "play"})),
            20..=25 => {
                let press = ["cueDown", "cueUp", "loopExit"][dice.next(3)];
                ask(&mut desk, "mixPress", json!({"deck": deck, "press": press}))
            }
            26..=31 => {
                let new = if deck == 0 { level("a", 2.0, 0) } else { sound("b", 2.0, noise(step as u32)) };
                desk.wish(deck, Some(&new.0)).and_then(|wish| desk.load(deck, wish, Ok(new))).map(Value::Bool)
            }
            32..=43 => {
                let control = ["gain", "low", "mid", "high", "blend", "phones", "main", "cue"][dice.next(8)];
                ask(&mut desk, "mixTurn", json!({"control": control, "deck": deck, "value": value}))
            }
            100..=105 => {
                let name = ["filter", "echo", "reverb", "echoAmount", "echoBeats", "reverbAmount", "reverbLength"]
                    [dice.next(7)];
                let value = if matches!(name, "echo" | "reverb") { value.round() } else { value };
                ask(&mut desk, "mixTurn", json!({"control": name, "deck": deck, "value": value}))
            }
            106..=110 => {
                let song = sound("s", 1.0, noise(step as u32));
                // Only this output and this choice let one in. Often enough, or nobody ever listens.
                if dice.next(3) > 0 {
                    let _ = ask(&mut desk, "mixOutput", json!({"id": "four"}));
                    let _ = ask(&mut desk, "mixListen", json!({"to": "separate"}));
                }
                let done = desk.listen().and_then(|wish| desk.hear(wish, value / 2.0, Ok(song)));
                listened += u64::from(done == Ok(true));
                done.map(Value::Bool)
            }
            111 => ask(&mut desk, "mixHush", json!({})),
            // Fader B stays closed.
            44..=45 => ask(&mut desk, "mixTurn", json!({"control": "fader", "deck": 0, "value": value})),
            46..=69 => {
                let to = ["room", "phones", "split", "separate"][dice.next(4)];
                let shares = to == "phones" || to == "split";
                let opened = desk.opened;
                // The word of the owner is about the card that runs now. It counts from before the desk hears of it.
                let was = before.as_ref().map(|card| card.alone.fetch_or(shares, Ordering::AcqRel));
                let done = ask(&mut desk, "mixListen", json!({"to": to, "alone": opened}));
                match &before {
                    Some(card) if done.is_err() && was == Some(false) => card.alone.store(false, Ordering::Release),
                    // 10 ms later the headphones mix has to be gone.
                    Some(card) if done.is_ok() && !shares && dice.next(2) == 0 => {
                        rack.pass(0.011);
                        rack.pass(card.socket.block as f64 / f64::from(card.socket.rate));
                        card.alone.store(false, Ordering::Release);
                    }
                    _ => {}
                }
                done
            }
            70..=79 => {
                let id = ["", "ears", "boxes", "four", "eight", "twin 1", "twin 2"][dice.next(7)];
                ask(&mut desk, "mixOutput", json!({"id": id}))
            }
            80..=86 => {
                *rack.sockets.lock().unwrap() = plugs(&mut dice);
                Ok(Value::Null)
            }
            87..=90 => {
                if let Some(card) = &before {
                    card.sleeps.store(true, Ordering::Release);
                }
                Ok(Value::Null)
            }
            91..=92 => ask(&mut desk, ["mixRest", "mixClose"][dice.next(2)], json!({})),
            93..=97 => ask(&mut desk, "mixOpen", json!({})),
            112.. => {
                desk.shared.set_listen(Listen::Phones);
                Ok(Value::Null)
            }
            _ => {
                desk.release();
                Ok(Value::Null)
            }
        };
        log.push(format!("{what}: {}", done.is_ok()));
        // Half of the time nobody waits for anything.
        if dice.next(2) == 0 {
            rack.pass(value * 0.02);
        }
        if dice.next(3) > 0 {
            desk.tick();
        }
        if !wrong.lock().unwrap().is_empty() {
            break;
        }
    }
    drop(desk);
    let last = log.iter().rev().take(6).rev().cloned().collect::<Vec<_>>().join(" | ");
    let wrong = wrong.lock().unwrap().iter().take(3).map(|w| format!("seed {seed}: {w} after {last}")).collect();
    (wrong, [counts[0].load(Ordering::Relaxed), counts[1].load(Ordering::Relaxed), listened])
}

/// The hands repeat, and how they meet the callback doesn't: two threads never do the same twice.
#[test]
fn a1_a_cued_deck_never_reaches_a_shared_output_while_the_card_runs() {
    let all = seeds(8);
    let told: Vec<_> = thread::scope(|scope| {
        let part = |part: u64| (0..all).filter(move |seed| seed % 4 == part);
        let work =
            (0..4).map(|n| scope.spawn(move || part(n).map(|seed| hammer(seed, 1500, false)).collect::<Vec<_>>()));
        work.collect::<Vec<_>>().into_iter().flat_map(|one| one.join().unwrap()).collect()
    });
    let wrong: Vec<_> = told.iter().flat_map(|(wrong, _)| wrong.clone()).collect();
    let [blocks, heard, listened] = [0, 1, 2].map(|n| told.iter().map(|(_, counts)| counts[n]).sum::<u64>());
    println!(
        "{all} evenings, {blocks} blocks, {heard} of them with the headphones mix where the owner had allowed it. \
         {listened} songs of the list were in the headphones"
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(heard > 100 && listened > 50, "nothing was there to be heard: {heard} of {blocks}, {listened}");
}

/// The same, with a hand that breaks the rule. When this doesn't see it, the one above proves nothing.
#[test]
fn a2_the_measurement_sees_a_leak() {
    let seen = (0..6).filter(|seed| !hammer(*seed, 1500, true).0.is_empty()).count();
    assert!(seen >= 5, "seen in {seen} of 6");
}

/// Two equal sound cards, or two equal headphones. The question "do only your headphones play this output?" is about a
/// name, and both have the same.
#[test]
#[ignore = "open: two outputs with one name look the same in the list, so a yes can be about the speakers"]
fn a3_two_outputs_with_one_name_can_be_told_apart() {
    let twin = |id| Socket { name: "USB Audio", ..socket(id, 2, 48_000) };
    let rack = Rack::new(&[twin("twin 1"), twin("twin 2")], 0, Arc::new(|_, _| {}));
    let mut desk = Desk::new(Box::new(rack.clone()));
    let list = desk.request("mixOutputs", &json!({}), 0).unwrap();
    let names: Vec<_> = list.as_array().unwrap().iter().map(|output| (&output["name"], &output["channels"])).collect();
    assert_ne!(names[0], names[1], "{list}");
}
