//! Asks the owner for a folder of music, in the way of the computer.
use std::path::PathBuf;

/// On a Mac it always works. The answer comes on another thread, and the window goes on meanwhile.
#[cfg(target_os = "macos")]
pub fn can_ask() -> bool {
    true
}

#[cfg(target_os = "macos")]
pub fn ask(answer: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    use std::{
        future::Future,
        pin::pin,
        sync::Arc,
        task::{Context, Poll, Wake, Waker},
        thread::{self, Thread},
    };

    struct Wakes(Thread);

    impl Wake for Wakes {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    // The question is made here, on the thread of the window, because only that one may open it.
    let question = rfd::AsyncFileDialog::new().set_title("Choose a folder of music").pick_folder();
    thread::spawn(move || {
        let waker = Waker::from(Arc::new(Wakes(thread::current())));
        let mut question = pin!(question);
        loop {
            match question.as_mut().poll(&mut Context::from_waker(&waker)) {
                Poll::Ready(folder) => break answer(folder.map(|folder| folder.path().to_owned())),
                Poll::Pending => thread::park(),
            }
        }
    });
}

/// On Linux a small program does it, when it is there. Without it, a folder can still be dropped on the window.
#[cfg(not(target_os = "macos"))]
pub fn can_ask() -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|path| path.join("zenity").is_file()))
}

#[cfg(not(target_os = "macos"))]
pub fn ask(answer: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    std::thread::spawn(move || {
        let mut question = std::process::Command::new("zenity");
        question.args(["--file-selection", "--directory", "--title=Choose a folder of music"]);
        let said = question.output().ok().filter(|said| said.status.success());
        let path = said.and_then(|said| String::from_utf8(said.stdout).ok());
        answer(path.map(|path| PathBuf::from(path.trim_end_matches('\n'))).filter(|path| path.is_dir()));
    });
}
