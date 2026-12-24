// The calls to CoreAudio. What to do with them is decided in src/mix/sound.rs.
// Nothing here opens an input, changes the rate of a device or chooses another source for it.
#include "coreaudio.h"

// The same as `Look` in sound.rs.
typedef struct {
    Float64 rate;
    // The block sizes that the device takes, in frames. 0 when it doesn't say.
    UInt32 least, most;
    // All output streams together.
    UInt32 channels;
    // What the device plays on now, such as its headphone jack or its speakers. 0 when it has only one way out.
    UInt32 source, sources;
    // What the device and its first stream add after the time that a callback is given, in frames.
    UInt32 latency;
    UInt32 transport;
    UInt32 alive;
} Look;
_Static_assert(sizeof(Look) == 40, "Look");

// Fills the block, in sound.rs. `host` is when its first frame leaves the Mac, or 0 when nobody knows.
extern void decks_sound_fill(const void *context, Float32 *out, UInt32 frames, UInt32 channels, UInt64 host,
                             UInt64 goes_on, UInt64 stands_still);

// The device has this source now, in sound.rs. `known` is 0 when it doesn't say which.
extern void decks_sound_moved(const void *context, UInt32 source, Boolean known);

static Boolean get(AudioObjectID object, UInt32 what, UInt32 scope, void *to, UInt32 size) {
    const AudioObjectPropertyAddress at = {what, scope, kAudioObjectPropertyElementMain};
    UInt32 got = size;
    return AudioObjectGetPropertyData(object, &at, 0, NULL, &got, to) == 0 && got == size;
}

// For lists. How many bytes came, never more than `size`.
static UInt32 get_some(AudioObjectID object, UInt32 what, UInt32 scope, void *to, UInt32 size) {
    const AudioObjectPropertyAddress at = {what, scope, kAudioObjectPropertyElementMain};
    UInt32 got = size;
    return AudioObjectGetPropertyData(object, &at, 0, NULL, &got, to) == 0 && got <= size ? got : 0;
}

UInt32 decks_sound_devices(UInt32 *ids, UInt32 most) {
    const UInt32 size = most * sizeof *ids;
    return get_some(kAudioObjectSystemObject, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, ids, size)
        / sizeof *ids;
}

UInt32 decks_sound_default(void) {
    UInt32 id = kAudioObjectUnknown;
    get(kAudioObjectSystemObject, kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, &id,
        sizeof id);
    return id;
}

// False when there is no such device any more.
Boolean decks_sound_look(UInt32 id, Look *look) {
    const UInt32 out = kAudioObjectPropertyScopeOutput, global = kAudioObjectPropertyScopeGlobal;
    memset(look, 0, sizeof *look);
    if (!get(id, kAudioDevicePropertyDeviceIsAlive, global, &look->alive, sizeof look->alive)
        || !get(id, kAudioDevicePropertyNominalSampleRate, global, &look->rate, sizeof look->rate)) return 0;

    // One buffer per stream. A device can have several, and then each has a part of the channels.
    union {
        AudioBufferList list;
        char room[4096];
    } streams;
    const UInt32 size = get_some(id, kAudioDevicePropertyStreamConfiguration, out, &streams, sizeof streams);
    for (UInt32 i = 0; size >= sizeof(UInt32) && i < streams.list.mNumberBuffers; i++) {
        const AudioBuffer *stream = &streams.list.mBuffers[i];
        if ((const char *)(stream + 1) > streams.room + size) break;
        look->channels += stream->mNumberChannels;
    }

    AudioValueRange range;
    if (get(id, kAudioDevicePropertyBufferFrameSizeRange, global, &range, sizeof range)) {
        look->least = (UInt32)range.mMinimum;
        look->most = (UInt32)range.mMaximum;
    }
    UInt32 latency = 0;
    if (get(id, kAudioDevicePropertyLatency, out, &latency, sizeof latency)) look->latency = latency;
    AudioStreamID all[256];
    if (get_some(id, kAudioDevicePropertyStreams, out, all, sizeof all) >= sizeof all[0]
        && get(all[0], kAudioStreamPropertyLatency, global, &latency, sizeof latency)) look->latency += latency;

    get(id, kAudioDevicePropertyDataSource, out, &look->source, sizeof look->source);
    UInt32 sources[256];
    look->sources = get_some(id, kAudioDevicePropertyDataSources, out, sources, sizeof sources) / sizeof sources[0];
    get(id, kAudioDevicePropertyTransportType, global, &look->transport, sizeof look->transport);
    return 1;
}

static void copy(CFStringRef text, char *to, UInt32 size) {
    if (!text) return;
    if (!CFStringGetCString(text, to, size, kCFStringEncodingUTF8)) to[0] = 0;
    CFRelease(text);
}

// The UID, the name and the name of the source, each empty when there is none and each with room for `size` bytes.
void decks_sound_names(UInt32 id, UInt32 source, char *uid, char *name, char *source_name, UInt32 size) {
    const UInt32 global = kAudioObjectPropertyScopeGlobal;
    uid[0] = name[0] = source_name[0] = 0;
    CFStringRef text = NULL;
    if (get(id, kAudioDevicePropertyDeviceUID, global, &text, sizeof text)) copy(text, uid, size);
    text = NULL;
    if (get(id, kAudioObjectPropertyName, global, &text, sizeof text)) copy(text, name, size);
    text = NULL;
    AudioValueTranslation ask = {&source, sizeof source, &text, sizeof text};
    if (source && get(id, kAudioDevicePropertyDataSourceNameForIDCFString, kAudioObjectPropertyScopeOutput, &ask,
                      sizeof ask)) copy(text, source_name, size);
}

// macOS calls this on its own thread, and the block must be ready in time. No memory, no lock, no Objective-C, no log.
static OSStatus render(void *context, UInt32 *flags, const AudioTimeStamp *time, UInt32 bus, UInt32 frames,
                       AudioBufferList *data) {
    (void)flags, (void)bus;
    // This order: a pause between the two never looks like a sleep.
    const UInt64 goes_on = mach_continuous_time(), stands_still = mach_absolute_time();
    if (!data) return 0;
    for (UInt32 i = 0; i < data->mNumberBuffers; i++)
        if (data->mBuffers[i].mData) memset(data->mBuffers[i].mData, 0, data->mBuffers[i].mDataByteSize);
    const AudioBuffer *out = data->mBuffers;
    // One buffer with all channels, as asked. Anything else stays silent.
    if (data->mNumberBuffers != 1 || !out->mData
        || (UInt64)frames * out->mNumberChannels * sizeof(Float32) > out->mDataByteSize) return 0;
    const UInt64 host = time && time->mFlags & kAudioTimeStampHostTimeValid ? time->mHostTime : 0;
    decks_sound_fill(context, out->mData, frames, out->mNumberChannels, host, goes_on, stands_still);
    return 0;
}

// The device plays on something else now, such as its speakers after the headphones were pulled out. macOS says so soon
// after it happened. Nobody promises how soon, or that every device tells macOS.
static OSStatus moved(AudioObjectID id, UInt32 count, const AudioObjectPropertyAddress *what, void *context) {
    (void)count, (void)what;
    UInt32 source = 0;
    const Boolean known = get(id, kAudioDevicePropertyDataSource, kAudioObjectPropertyScopeOutput, &source, sizeof source);
    decks_sound_moved(context, source, known);
    return 0;
}

static const AudioObjectPropertyAddress data_source = {kAudioDevicePropertyDataSource, kAudioObjectPropertyScopeOutput,
                                                       kAudioObjectPropertyElementMain};

// After an error, the device is only looked at now and then.
OSStatus decks_sound_watch(UInt32 id, const void *context) {
    // Otherwise macOS says it on the main thread, and has to wait while the window is busy there. Without a run loop,
    // CoreAudio makes a thread of its own for this.
    static Boolean apart;
    if (!apart) {
        const AudioObjectPropertyAddress where = {kAudioHardwarePropertyRunLoop, kAudioObjectPropertyScopeGlobal,
                                                  kAudioObjectPropertyElementMain};
        const void *none = NULL;
        apart = AudioObjectSetPropertyData(kAudioObjectSystemObject, &where, 0, NULL, sizeof none, &none) == 0;
    }
    return AudioObjectAddPropertyListener(id, &data_source, moved, (void *)context);
}

void decks_sound_unwatch(UInt32 id, const void *context) {
    AudioObjectRemovePropertyListener(id, &data_source, moved, (void *)context);
}

void decks_sound_stop(AudioUnit unit) {
    if (!unit) return;
    AudioOutputUnitStop(unit);
    AudioUnitUninitialize(unit);
    AudioComponentInstanceDispose(unit);
}

// Gets a device ready without starting it. `block` is the wish, and then what the device made of it. After an error there
// is no unit, and `step` says where it went wrong.
OSStatus decks_sound_open(UInt32 id, Float64 rate, UInt32 channels, UInt32 *block, const void *context, AudioUnit *made,
                          const char **step) {
    // This one, and not the simpler callback of the device itself: that one also gets the inputs of the device, and then
    // macOS asks the owner about the microphone. Here the input is off unless somebody turns it on.
    const AudioComponentDescription kind = {kAudioUnitType_Output, kAudioUnitSubType_HALOutput,
                                            kAudioUnitManufacturer_Apple, 0, 0};
    AudioUnit unit = NULL;
    *made = NULL;
    *step = "find the output unit";
    const AudioComponent component = AudioComponentFindNext(NULL, &kind);
    if (!component) return -1;
    OSStatus error = AudioComponentInstanceNew(component, &unit);
    if (error) return error;

#define TRY(name, call) \
    *step = name;       \
    if ((error = call)) goto failed
#define SET(what, scope, from) AudioUnitSetProperty(unit, what, scope, 0, &from, sizeof from)
    TRY("choose the device", SET(kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, id));

    // Only a wish. The size counts for this program alone, and the callback takes any other.
    const AudioObjectPropertyAddress size = {kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeGlobal,
                                             kAudioObjectPropertyElementMain};
    AudioObjectSetPropertyData(id, &size, 0, NULL, sizeof *block, block);
    get(id, size.mSelector, size.mScope, block, sizeof *block);

    const UInt32 frame = channels * sizeof(Float32);
    const AudioStreamBasicDescription format = {
        rate, kAudioFormatLinearPCM, kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked, frame, 1, frame, channels, 32, 0};
    TRY("set the format", SET(kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, format));
    // Above the largest block, or the unit fails when macOS makes blocks longer, as it does to save power.
    const UInt32 most = *block > 4096 ? *block * 2 : 8192;
    TRY("make room", SET(kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, most));
    const AURenderCallbackStruct callback = {render, (void *)context};
    TRY("connect the sound", SET(kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, callback));
    TRY("prepare", AudioUnitInitialize(unit));
#undef SET
#undef TRY
    *made = unit;
    return 0;

failed:
    AudioComponentInstanceDispose(unit);
    return error;
}

OSStatus decks_sound_start(AudioUnit unit) {
    return AudioOutputUnitStart(unit);
}
