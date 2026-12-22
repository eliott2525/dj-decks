//! The driver of `measure::stretch`: right places, no error that adds up, no lead grain in the sound, right laps.

use deck_bench::measure::stretch::{Again, Driver, Laps, Loop, Material, Ride, Windows, play, without_key_lock};
use deck_bench::tracks::{note, place, places};
use deck_core::{Frame, LOOP_MS, SILENCE, Stretch, blend, frames_in};

/// Gives the piece of the material that begins at its place, and remembers what it was told.
struct Copy {
    hop: usize,
    behind: usize,
    moved: Vec<usize>,
    begun: usize,
}

impl Copy {
    fn new(hop: usize, behind: usize) -> Self {
        Self { hop, behind, moved: Vec::new(), begun: 0 }
    }
}

impl Stretch for Copy {
    fn hop(&self) -> usize {
        self.hop
    }
    fn reach(&self) -> usize {
        self.hop + self.behind
    }
    fn behind(&self) -> usize {
        self.behind
    }
    fn lead(&self) -> usize {
        3
    }
    fn begin(&mut self) {
        self.moved.clear();
        self.begun += 1;
    }
    fn grain(&mut self, material: &[Frame], moved: usize, out: &mut [Frame]) {
        assert_eq!(material.len(), 2 * self.reach());
        assert_eq!(out.len(), self.hop);
        self.moved.push(moved);
        out.copy_from_slice(&material[self.reach() - self.behind..][..self.hop]);
    }
}

#[test]
fn at_normal_speed_the_sound_starts_at_the_start_place_and_goes_on_without_a_gap() {
    let track = places(0, 20_000);
    for (hop, behind) in [(256, 0), (256, 512), (100, 77), (512, 1000)] {
        let sound = play(&mut Copy::new(hop, behind), &track, &Ride::steady(3000.0, 0.0), 5000);
        assert_eq!(sound, track[3000..8000], "hop {hop}, behind {behind}");
    }
}

#[test]
fn each_grain_gets_the_nearest_place_and_no_error_adds_up() {
    let track = places(0, 400_000);
    let half = |n: usize| if (n / 48_000).is_multiple_of(2) { -16.0 } else { 16.0 };
    for ride in [
        Ride::steady(5000.3, 7.3),
        Ride::steady(5000.0, -0.1),
        Ride::moving(5000.0, 48_000, 300_000, |now| half((now * 48_000.0) as usize)),
        Ride::moving(5000.0, 48_000, 300_000, |now| 16.0 * (now * 3.0).sin()),
    ] {
        let mut machine = Copy::new(256, 0);
        let sound = play(&mut machine, &track, &ride, 300_000);
        for (n, frame) in sound.iter().enumerate().step_by(256) {
            assert_eq!(place(*frame), Some(ride.place(n as i64).round() as u64), "output frame {n}");
        }
        // What the machine was told adds up to the way it really went, with the lead grains.
        let told: usize = machine.moved[1..].iter().sum();
        let grains = machine.moved.len() as i64;
        let went = ride.place((grains - 1 - 3) * 256).round() - ride.place(-3 * 256).round();
        assert_eq!(told as f64, went);
    }
}

#[test]
fn a_ride_knows_when_each_place_sounds() {
    let rides =
        [Ride::steady(100.5, 8.0), Ride::moving(100.5, 48_000, 90_000, |now| if now < 0.7 { -16.0 } else { 16.0 })];
    for ride in rides {
        for n in [0, 1, 17_000, 33_599, 33_600, 89_000] {
            let when = ride.when(ride.place(n), 90_000).expect("it sounds in this time");
            assert!((when - n as f64).abs() < 1e-6, "{when} for {n}");
        }
        assert_eq!(ride.when(100.0, 90_000), None);
        assert_eq!(ride.when(200_000.0, 90_000), None);
    }
}

#[test]
fn an_hour_later_the_places_are_still_exact() {
    // 13 digits of the place are left after an hour, so its error is far below a thousandth of a frame.
    let ride = Ride::steady(0.25, 7.3);
    let hour = 3600 * 48_000;
    let place = ride.place(hour);
    assert!((place - (0.25 + 172_800_000.0 * 1.073)).abs() < 1e-3);
    let beat = places(0, 23_226);
    let mut middle = vec![SILENCE; 10];
    Again(&beat).read(23_226 * 8000 + 5, &mut middle);
    assert_eq!(middle, beat[5..15]);
}

#[test]
fn laps_follow_rules_30_and_31() {
    let rate = 48_000;
    let track = note(rate, 60_000, 1234.5, 0.8);
    // A length with a fraction, a very short one, and one whose blend is half the loop.
    for (start, length) in [(10_000, 23_225.806_f64), (7, 960.4), (500, 313.5)] {
        let laps = Laps::new(&track, rate, Loop { start, length });
        let mut sound = vec![SILENCE; 60_000];
        laps.read(0, &mut sound);
        let size = (frames_in(LOOP_MS, rate) as usize).min((length / 2.0) as usize);
        let volumes = blend(size);
        for (n, frame) in sound.iter().enumerate() {
            // The rules, written another way: the lap that has begun last, found by counting.
            let back = |lap: usize| (lap as f64 * length + 0.5).floor() as usize;
            let lap = (0..).take_while(|&lap| lap == 0 || start as usize + back(lap) <= n).last().unwrap();
            let old = track[n - back(lap)];
            let join = start as usize + back(lap + 1);
            let wanted = if n + size >= join {
                let new = (n + size - join, (n as i64 - back(lap + 1) as i64));
                let [down, up] = volumes[new.0];
                let new = usize::try_from(new.1).map_or(SILENCE, |place| track[place]);
                [old[0] * down + new[0] * up, old[1] * down + new[1] * up]
            } else {
                old
            };
            assert_eq!(*frame, wanted, "loop of {length} from {start}, frame {n}");
        }
    }
}

#[test]
fn a_loop_folds_back_to_its_start() {
    let shape = Loop { start: 1000, length: 480.25 };
    assert_eq!(shape.fold(10.0), 10.0);
    assert_eq!(shape.fold(1479.0), 1479.0);
    for join in shape.joins().take(300) {
        assert_eq!(shape.fold(join), 1000.0);
        assert!(shape.fold(join - 1.0) >= 1479.0);
    }
}

#[test]
fn plain_windows_give_the_track_back_at_normal_speed() {
    let track = note(44_100, 40_000, 440.0, 0.8);
    let sound = play(&mut Windows::new(44_100), &track, &Ride::steady(5000.0, 0.0), 20_000);
    for (made, wanted) in sound.iter().zip(&track[5000..]) {
        assert!((made[0] - wanted[0]).abs() < 1e-6 && (made[1] - wanted[1]).abs() < 1e-6);
    }
}

#[test]
fn without_key_lock_the_pitch_follows_the_tempo() {
    let track = note(48_000, 80_000, 440.0, 0.8);
    let sound = without_key_lock(&track, &Ride::steady(5000.0, 8.0), 48_000);
    let hz = deck_bench::measure::pitch(&sound, 48_000).expect("a clear note");
    assert!((hz - 440.0 * 1.08).abs() < 1e-3, "{hz}");
}

#[test]
fn begin_comes_before_each_sound() {
    let mut machine = Copy::new(64, 10);
    let track = places(0, 4000);
    let ride = Ride::steady(500.0, 0.0);
    drop(Driver::new(&mut machine, &track, &ride));
    assert_eq!((machine.begun, machine.moved.len()), (1, 3));
    play(&mut machine, &track, &ride, 64);
    assert_eq!((machine.begun, machine.moved.len()), (2, 4));
}
