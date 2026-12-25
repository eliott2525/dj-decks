//! The clock of the whole program: nanoseconds that never go back. The sound card, the events of the system and the engine
//! all count on it.
#![allow(unsafe_code)]

pub use deck_live::Nanos;

pub const SECOND: Nanos = 1_000_000_000;
pub const MS: Nanos = 1_000_000;

/// How long this many frames last.
pub fn frames_to_nanos(frames: u64, rate: u32) -> Nanos {
    (u128::from(frames) * u128::from(SECOND) / u128::from(rate.max(1))) as Nanos
}

/// Days since 1 January 1970.
pub fn today() -> u32 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since.as_secs() / 86_400) as u32
}

#[cfg(target_os = "linux")]
mod system {
    use super::{Nanos, SECOND};
    use std::mem::zeroed;

    /// Now. It takes no lock and reserves no memory, so the thread of the sound may ask too.
    pub fn now() -> Nanos {
        // SAFETY: `time` is ours, and the call only writes into it.
        let mut time: libc::timespec = unsafe { zeroed() };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
        time.tv_sec as u64 * SECOND + time.tv_nsec as u64
    }

    /// Sleeps until this moment of [`now`]. Returns at once when it is over already.
    pub fn sleep_until(moment: Nanos) {
        // SAFETY: a `timespec` is only numbers, so zeros are a valid one.
        let mut time: libc::timespec = unsafe { zeroed() };
        time.tv_sec = (moment / SECOND) as libc::time_t;
        time.tv_nsec = (moment % SECOND) as _;
        // SAFETY: `time` lives as long as the call. With an absolute time, nothing is written to the last pointer.
        while unsafe { libc::clock_nanosleep(libc::CLOCK_MONOTONIC, libc::TIMER_ABSTIME, &time, std::ptr::null_mut()) }
            == libc::EINTR
        {}
    }

    /// For the thread of a pretend card. Linux wakes an ordinary thread up to 50 µs late, to save power. And when the
    /// computer allows it, this thread goes before all ordinary ones, as that of a real card.
    pub fn be_exact() {
        // SAFETY: both only change numbers of this thread, and `param` lives as long as the call.
        unsafe {
            libc::prctl(libc::PR_SET_TIMERSLACK, 1 as libc::c_ulong, 0, 0, 0);
            let mut param: libc::sched_param = zeroed();
            param.sched_priority = 50;
            libc::sched_setscheduler(0, libc::SCHED_FIFO | libc::SCHED_RESET_ON_FORK, &param);
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::Nanos;
    use mach2::mach_time;
    use std::{sync::OnceLock, time::Duration};

    /// How many nanoseconds one tick is, as a fraction.
    fn ticks() -> (u64, u64) {
        static BASE: OnceLock<(u64, u64)> = OnceLock::new();
        *BASE.get_or_init(|| {
            let mut info = mach_time::mach_timebase_info::default();
            // SAFETY: `info` is ours, and the call only writes into it.
            let status = unsafe { mach_time::mach_timebase_info(&mut info) };
            if status == 0 && info.denom > 0 { (info.numer.into(), info.denom.into()) } else { (1, 1) }
        })
    }

    fn nanos(count: u64) -> Nanos {
        let (up, down) = ticks();
        (u128::from(count) * u128::from(up) / u128::from(down)) as Nanos
    }

    /// Now, on the clock that also counts for the events of the system and for CoreAudio. It stands still during sleep.
    pub fn now() -> Nanos {
        // SAFETY: it only reads a counter.
        nanos(unsafe { mach_time::mach_absolute_time() })
    }

    /// The same clock, but it goes on during sleep.
    pub fn now_with_sleep() -> Nanos {
        // SAFETY: it only reads a counter.
        nanos(unsafe { mach_time::mach_continuous_time() })
    }

    pub fn sleep_until(moment: Nanos) {
        std::thread::sleep(Duration::from_nanos(moment.saturating_sub(now())));
    }

    pub fn be_exact() {}
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod system {
    use super::Nanos;
    use std::{
        sync::OnceLock,
        time::{Duration, Instant},
    };

    pub fn now() -> Nanos {
        static START: OnceLock<Instant> = OnceLock::new();
        super::SECOND + START.get_or_init(Instant::now).elapsed().as_nanos() as Nanos
    }

    pub fn sleep_until(moment: Nanos) {
        std::thread::sleep(Duration::from_nanos(moment.saturating_sub(now())));
    }

    pub fn be_exact() {}
}

pub use system::*;
