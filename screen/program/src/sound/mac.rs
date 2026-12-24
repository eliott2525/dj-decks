//! What cpal doesn't say about the sound of a Mac. Taken over from `engine/app`.
#![allow(unsafe_code)]

use crate::clock::{self, Nanos, frames_to_nanos};
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertyScope,
    AudioObjectPropertySelector, kAudioDevicePropertyLatency, kAudioDevicePropertyStreams, kAudioHardwareNoError,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwareUnsupportedOperationError,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput,
    kAudioObjectSystemObject, kAudioStreamPropertyLatency,
};
use std::ptr::{NonNull, null};

/// How long the sound needs from the time that CoreAudio gives until it leaves the speaker.
pub fn behind(rate: u32) -> Nanos {
    let system = kAudioObjectSystemObject as AudioObjectID;
    let global = kAudioObjectPropertyScopeGlobal;
    let Some(card) = first(system, kAudioHardwarePropertyDefaultOutputDevice, global).filter(|card| *card != 0) else {
        return 0;
    };
    let device = first(card, kAudioDevicePropertyLatency, kAudioObjectPropertyScopeOutput).unwrap_or(0);
    let stream = first(card, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput)
        .and_then(|stream| first(stream, kAudioStreamPropertyLatency, global))
        .unwrap_or(0);
    frames_to_nanos(u64::from(device) + u64::from(stream), rate)
}

/// The first number of a property. A list that is longer than one number gives its first one too.
fn first(of: AudioObjectID, what: AudioObjectPropertySelector, scope: AudioObjectPropertyScope) -> Option<u32> {
    let address =
        AudioObjectPropertyAddress { mSelector: what, mScope: scope, mElement: kAudioObjectPropertyElementMain };
    let mut value = [0_u32; 32];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: all pointers are to memory of ours that lives as long as the call, and `size` says how much there is.
    let status = unsafe {
        let room = NonNull::from(&mut value).cast();
        AudioObjectGetPropertyData(of, NonNull::from(&address), 0, null(), NonNull::from(&mut size), room)
    };
    (status == kAudioHardwareNoError && size >= 4).then_some(value[0])
}

/// Notices that the computer slept: one of its two clocks goes on meanwhile.
#[derive(Default)]
pub struct Sleep {
    /// The longest distance between the two so far.
    apart: Option<Nanos>,
}

impl Sleep {
    /// True once after each sleep.
    pub fn slept(&mut self) -> bool {
        let goes_on = clock::now_with_sleep();
        let apart = goes_on.saturating_sub(clock::now());
        let before = *self.apart.get_or_insert(apart);
        self.apart = Some(before.max(apart));
        // Shorter than any sleep, and longer than the time between reading the two.
        apart > before + 100 * clock::MS
    }
}

/// cpal can also listen to other programs, and for that it names a function that came with macOS 14.2. An older Mac wouldn't
/// start this program at all, although we never listen. So the name leads here, and never to the system.
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
extern "C" fn AudioHardwareDestroyProcessTap(_: AudioObjectID) -> i32 {
    kAudioHardwareUnsupportedOperationError
}
