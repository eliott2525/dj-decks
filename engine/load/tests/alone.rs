//! What a program does first in `main`. This one has no test harness, because that has threads of its own.

fn main() {
    assert!(deck_load::give_songs_back(), "this thread is the only one");
    if cfg!(all(target_os = "linux", target_env = "gnu")) {
        let (stop, wait) = std::sync::mpsc::channel::<()>();
        let other = std::thread::spawn(move || wait.recv());
        assert!(!deck_load::give_songs_back(), "another thread can ask for memory at the same moment");
        drop(stop);
        let _ = other.join();
    }
    println!("ok");
}
