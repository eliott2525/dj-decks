//! What Rust's own library can't ask of the computer. The only unsafe code of the tool.
//!
//! Outside Linux, each function still works, but says or does less.
#![allow(unsafe_code)]

use deck_live::Nanos;

/// What a thread has used so far.
#[derive(Debug, Default, Clone, Copy)]
pub struct Usage {
    pub cpu_ns: u64,
    /// How often it touched memory that Linux still had to give it.
    pub page_faults: u64,
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{Nanos, Usage};
    use std::mem::{size_of, zeroed};

    fn nanos(time: libc::timespec) -> Nanos {
        (time.tv_sec as u64).saturating_mul(1_000_000_000).saturating_add(time.tv_nsec as u64)
    }

    fn read(clock: libc::clockid_t) -> Nanos {
        // SAFETY: `time` is ours, and the call only writes into it.
        let mut time: libc::timespec = unsafe { zeroed() };
        unsafe { libc::clock_gettime(clock, &mut time) };
        nanos(time)
    }

    /// Now, on the clock that never jumps. It takes no lock and reserves no memory.
    pub fn now() -> Nanos {
        read(libc::CLOCK_MONOTONIC)
    }

    /// Sleeps until this moment of [`now`]. Returns at once when it is over already.
    pub fn sleep_until(moment: Nanos) {
        // SAFETY: a `timespec` is only numbers, so zeros are a valid one.
        let mut time: libc::timespec = unsafe { zeroed() };
        time.tv_sec = (moment / 1_000_000_000) as libc::time_t;
        time.tv_nsec = (moment % 1_000_000_000) as _;
        loop {
            // SAFETY: `time` lives as long as the call. With an absolute time, nothing is written to the last pointer.
            let result = unsafe {
                libc::clock_nanosleep(libc::CLOCK_MONOTONIC, libc::TIMER_ABSTIME, &time, std::ptr::null_mut())
            };
            if result != libc::EINTR {
                return;
            }
        }
    }

    /// Linux wakes an ordinary thread up to 50 µs late, to save power. This thread doesn't want that.
    pub fn wake_exactly() {
        // SAFETY: only sets a number of this thread.
        unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, 1 as libc::c_ulong, 0, 0, 0) };
    }

    /// What this thread has used. The time comes from its own clock, because `getrusage` is behind by up to a few
    /// milliseconds, which is longer than most blocks take.
    pub fn thread_usage() -> Usage {
        // SAFETY: `usage` is ours, and the call only writes into it.
        let mut usage: libc::rusage = unsafe { zeroed() };
        unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut usage) };
        Usage {
            cpu_ns: read(libc::CLOCK_THREAD_CPUTIME_ID),
            page_faults: usage.ru_minflt as u64 + usage.ru_majflt as u64,
        }
    }

    /// The processor time of the whole program, in nanoseconds.
    pub fn process_cpu_ns() -> u64 {
        read(libc::CLOCK_PROCESS_CPUTIME_ID)
    }

    /// Asks for a real-time priority for this thread, or for the ordinary one with 0. Returns the one it has now, and 0
    /// when it is an ordinary thread. Threads that it starts don't inherit it.
    pub fn ask_priority(priority: u32) -> u32 {
        // SAFETY: `param` lives as long as the calls, and 0 means this thread.
        unsafe {
            let mut param: libc::sched_param = zeroed();
            param.sched_priority = priority as libc::c_int;
            let policy = if priority == 0 { libc::SCHED_OTHER } else { libc::SCHED_FIFO | libc::SCHED_RESET_ON_FORK };
            libc::sched_setscheduler(0, policy, &param);
            let policy = libc::sched_getscheduler(0) & !libc::SCHED_RESET_ON_FORK;
            if (policy == libc::SCHED_FIFO || policy == libc::SCHED_RR) && libc::sched_getparam(0, &mut param) == 0 {
                param.sched_priority as u32
            } else {
                0
            }
        }
    }

    /// This thread gives way to the ordinary ones from now on. When there is a core for each, it is as fast as before.
    pub fn give_way() {
        // When somebody started the whole program with a real-time priority, this thread has it too.
        ask_priority(0);
        // SAFETY: only changes a number of the thread that asks: on Linux, the others of the program keep theirs.
        unsafe { libc::nice(10) };
    }

    /// Asks Linux to keep the memory of the program in place. Later memory only counts when there is no limit, because
    /// with one the program would stop as soon as it reaches it.
    pub fn lock_memory() -> bool {
        // SAFETY: `limit` is ours, and locking memory changes nothing that Rust knows about.
        unsafe {
            let mut limit: libc::rlimit = zeroed();
            let no_limit =
                libc::getrlimit(libc::RLIMIT_MEMLOCK, &mut limit) == 0 && limit.rlim_cur == libc::RLIM_INFINITY;
            libc::mlockall(libc::MCL_CURRENT | if no_limit { libc::MCL_FUTURE } else { 0 }) == 0
        }
    }

    /// The core that this thread runs on.
    pub fn core() -> usize {
        // SAFETY: only returns a number.
        usize::try_from(unsafe { libc::sched_getcpu() }).unwrap_or(0)
    }

    /// Bytes before the kind of an event, in what a keyboard sends: its time.
    pub const EVENT_TIME: usize = size_of::<libc::timeval>();

    /// Whether this open file is a device that sends key events.
    pub fn sends_keys(file: &std::fs::File) -> bool {
        use std::os::fd::AsRawFd;
        /// Reads the version of the driver. Only such devices know the question.
        const EVIOCGVERSION: u32 = 0x8004_4501;
        let mut version: libc::c_int = 0;
        // SAFETY: this question writes one `int`.
        unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGVERSION as _, &mut version) == 0 }
    }
}

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(target_os = "linux"))]
mod other {
    use super::{Nanos, Usage};
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    pub fn now() -> Nanos {
        static START: OnceLock<Instant> = OnceLock::new();
        // Not from 0, so that a moment before the first call exists too.
        1_000_000_000 + START.get_or_init(Instant::now).elapsed().as_nanos() as Nanos
    }

    pub fn sleep_until(moment: Nanos) {
        std::thread::sleep(Duration::from_nanos(moment.saturating_sub(now())));
    }

    pub fn wake_exactly() {}

    pub fn thread_usage() -> Usage {
        Usage::default()
    }

    pub fn process_cpu_ns() -> u64 {
        0
    }

    pub fn ask_priority(_priority: u32) -> u32 {
        0
    }

    pub fn give_way() {}

    pub fn lock_memory() -> bool {
        false
    }

    pub fn core() -> usize {
        0
    }

    pub const EVENT_TIME: usize = 16;

    pub fn sends_keys(_file: &std::fs::File) -> bool {
        false
    }
}

#[cfg(not(target_os = "linux"))]
pub use other::*;

#[cfg(unix)]
mod terminal {
    use std::fs::File;
    use std::mem::zeroed;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
    use std::path::Path;
    use std::sync::atomic::{AtomicI32, Ordering};

    /// The last signal that wanted to end the program.
    static SIGNAL: AtomicI32 = AtomicI32::new(0);

    extern "C" fn remember(signal: libc::c_int) {
        SIGNAL.store(signal, Ordering::Relaxed);
    }

    /// From here on, a signal that would end the program only makes [`told_to_stop`] true.
    pub fn catch_signals() {
        for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM] {
            // SAFETY: `remember` only writes a number that needs no lock, which a signal may do at any moment.
            unsafe {
                // Whoever started us can want that a signal does nothing, such as `nohup`.
                if libc::signal(signal, remember as *const () as libc::sighandler_t) == libc::SIG_IGN {
                    libc::signal(signal, libc::SIG_IGN);
                }
            }
        }
    }

    pub fn told_to_stop() -> bool {
        SIGNAL.load(Ordering::Relaxed) != 0
    }

    /// The same for two names of one ordinary file. `None` for anything else.
    pub fn file_id(path: &Path) -> Option<(u64, u64)> {
        let about = path.metadata().ok().filter(|about| about.is_file())?;
        Some((about.dev(), about.ino()))
    }

    /// Whether an ordinary file has more than one name on its disk.
    pub fn has_several_names(path: &Path) -> bool {
        path.metadata().is_ok_and(|about| about.is_file() && about.nlink() > 1)
    }

    /// The same for two names of one folder.
    pub fn folder_id(path: &Path) -> Option<(u64, u64)> {
        let about = path.metadata().ok().filter(|about| about.is_dir())?;
        Some((about.dev(), about.ino()))
    }

    pub fn is_pipe(path: &Path) -> bool {
        path.metadata().is_ok_and(|about| about.file_type().is_fifo())
    }

    /// Opens a file to write at its end, and makes it when there is none. A pipe that nobody reads is an error, instead of
    /// a wait without end.
    pub fn open_to_write(path: &Path) -> std::io::Result<File> {
        let mut options = File::options();
        options.create(true).append(true);
        // Only this first way of opening doesn't wait. The second one has a reader by then.
        let _reader = options.clone().custom_flags(libc::O_NONBLOCK).open(path)?;
        options.open(path)
    }

    /// A connection to another program on this computer.
    pub type Socket = std::os::unix::net::UnixStream;

    /// Connects to the program that listens at `path`. Writing to it never waits: what has no room is refused. `room` is
    /// how many bytes may be on their way. Linux takes twice as many, and needs about half of that for its own notes.
    pub fn connect(path: &Path, room: usize) -> std::io::Result<Socket> {
        // This only waits when 128 others wait for the same program already. It is never called on the thread of the sound.
        let socket = Socket::connect(path)?;
        socket.set_nonblocking(true)?;
        let room = libc::c_int::try_from(room).unwrap_or(libc::c_int::MAX);
        // SAFETY: `room` lives as long as the call, and the length is its own.
        let result = unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                (&raw const room).cast(),
                size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if result == 0 { Ok(socket) } else { Err(std::io::Error::last_os_error()) }
    }

    /// The terminal gives each key at once and doesn't show it, until this is dropped.
    pub struct KeyByKey(libc::termios);

    impl KeyByKey {
        /// `None` when the input isn't a terminal.
        pub fn start() -> Option<KeyByKey> {
            // SAFETY: `old` and `new` are ours, and both calls only read or write one of them.
            unsafe {
                let mut old: libc::termios = zeroed();
                if libc::tcgetattr(libc::STDIN_FILENO, &mut old) != 0 {
                    return None;
                }
                let mut new = old;
                new.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN);
                new.c_iflag &= !(libc::IXON | libc::ICRNL);
                new.c_cc[libc::VMIN] = 1;
                new.c_cc[libc::VTIME] = 0;
                (libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &new) == 0).then_some(KeyByKey(old))
            }
        }
    }

    impl Drop for KeyByKey {
        fn drop(&mut self) {
            // SAFETY: gives back what `start` read.
            unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &self.0) };
        }
    }

    /// Waits at most this long for something to read: in the terminal, and on the keyboard.
    pub fn wait_for_keys(terminal: bool, keyboard: Option<&File>, millis: u32) -> (bool, bool) {
        // A place below 0 is skipped.
        let ask = |fd: i32| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let mut fds =
            [ask(if terminal { libc::STDIN_FILENO } else { -1 }), ask(keyboard.map_or(-1, |file| file.as_raw_fd()))];
        // SAFETY: `fds` has as many places as we say.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, millis as libc::c_int) };
        // Also true after an error: then reading says which.
        (ready > 0 && fds[0].revents != 0, ready > 0 && fds[1].revents != 0)
    }
}

#[cfg(unix)]
pub use terminal::*;

#[cfg(not(unix))]
mod no_terminal {
    use std::fs::File;
    use std::path::Path;

    pub fn catch_signals() {}

    pub fn told_to_stop() -> bool {
        false
    }

    pub fn file_id(_path: &Path) -> Option<(u64, u64)> {
        None
    }

    pub fn has_several_names(_path: &Path) -> bool {
        false
    }

    pub fn folder_id(_path: &Path) -> Option<(u64, u64)> {
        None
    }

    pub fn is_pipe(_path: &Path) -> bool {
        false
    }

    pub fn open_to_write(path: &Path) -> std::io::Result<File> {
        File::options().create(true).append(true).open(path)
    }

    /// There is none here.
    pub type Socket = File;

    pub fn connect(_path: &Path, _room: usize) -> std::io::Result<Socket> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub struct KeyByKey;

    impl KeyByKey {
        pub fn start() -> Option<KeyByKey> {
            None
        }
    }

    pub fn wait_for_keys(_terminal: bool, _keyboard: Option<&File>, millis: u32) -> (bool, bool) {
        std::thread::sleep(std::time::Duration::from_millis(millis.into()));
        (false, false)
    }
}

#[cfg(not(unix))]
pub use no_terminal::*;

/// Asks the system to forget what it has in memory of a file, so that the next reading comes from the disk. It only forgets
/// what is safe on the disk already, and [`read_from_disk`] says whether it did.
#[cfg(target_os = "linux")]
pub fn forget_file(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let file = std::fs::File::open(path)?;
    match unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) } {
        0 => Ok(()),
        code => Err(std::io::Error::from_raw_os_error(code)),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn forget_file(_: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "only Linux can do that"))
}

/// How many bytes this program has got from disks, and not from memory. `None` when the system doesn't say.
pub fn read_from_disk() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/io").ok()?;
    text.lines().find_map(|line| line.strip_prefix("read_bytes: "))?.trim().parse().ok()
}
