#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_os = "macos")]
fn main() {
    if let Err(err) = mac::run() {
        eprintln!("dj-decks: {err}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("dj-decks test window only runs on macOS.");
}
