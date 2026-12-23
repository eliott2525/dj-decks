//! How much of each note is in each track: the numbers from which `profiles.py` makes the profiles.
//!
//!     sums FOLDER LIST THREADS > sums.tsv
//!
//! LIST is the same as for `exam`. Each line has the name, the number of the tonic, 1 for minor, how many clear tones an average
//! piece has, and 84 numbers.

use library_key::notes;
use library_types::Key;
use std::path::Path;
use std::sync::Mutex;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, list, threads] = &args[..] else { panic!("sums FOLDER LIST THREADS") };
    let list = std::fs::read_to_string(list).expect("the list");
    let lines = Mutex::new(list.lines());
    std::thread::scope(|scope| {
        for _ in 0..threads.parse().expect("a number of threads") {
            scope.spawn(|| {
                loop {
                    let Some(line) = lines.lock().expect("no thread failed").next() else { break };
                    let (name, key) = line.split_once('\t').expect("a name, a tab and a key");
                    let key = Key::parse(key).expect("a key");
                    let file = Path::new(folder).join(format!("{name}.mp3"));
                    let (track, _) = deck_decode::open(&file).unwrap_or_else(|e| panic!("{name}: {e:?}")).wait();
                    let heard = notes::of(&track).unwrap_or_else(|| panic!("{name} is too short"));
                    let numbers = heard.notes.as_flattened().iter().map(|x| format!("\t{x:.4}")).collect::<String>();
                    println!("{name}\t{}\t{}\t{:.3}{numbers}", key.tonic, u8::from(key.minor), heard.clear);
                }
            });
        }
    });
}
