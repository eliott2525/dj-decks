// A program that plays silence and does nothing but the same short sum for each block. It runs beside the app on the
// throwaway Macs of GitHub, for mix_on_a_mac.sh: a block that it loses too was taken by the Mac, and not by the app.
// It counts as deck-live does, and writes one line for each gap: the time, the reason, and how long its own work took.
//   control > FILE        until it gets a signal
#include <CoreAudio/CoreAudio.h>
#include <mach/mach_time.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/time.h>
#include <unistd.h>

enum { ROOM = 4096, FRAMES = 256, SUM_NS = 180000 };
static struct { uint64_t begun, took; unsigned count; const char *why; } gaps[ROOM];
static atomic_uint found, blocks;
static _Atomic double slowest;
static mach_timebase_info_data_t base;
static double rate = 48000;
static uint64_t steps = 100000;
static volatile sig_atomic_t stop;

static uint64_t now(void) { return mach_absolute_time() * base.numer / base.denom; }
static void sum(uint64_t n) {
    volatile double end;
    double x = 1;
    for (uint64_t i = 0; i < n; i++) x = x * .999 + i * 1e-9;
    end = x;
    (void)end;
}
static void gap(uint64_t begun, uint64_t took, unsigned count, const char *why) {
    unsigned n = atomic_load(&found);
    if (n == ROOM) return;
    gaps[n].begun = begun, gaps[n].took = took, gaps[n].count = count, gaps[n].why = why;
    atomic_store(&found, n + 1);
}

static OSStatus fill(AudioObjectID device, const AudioTimeStamp *asked, const AudioBufferList *in, const AudioTimeStamp *in_time,
                     AudioBufferList *out, const AudioTimeStamp *leaves_at, void *own) {
    static double next = -1;
    static int late_before;
    (void)device, (void)asked, (void)in, (void)in_time, (void)own;
    uint64_t begun = now(), leaves = leaves_at->mHostTime * base.numer / base.denom;
    sum(steps);
    uint64_t end = now(), took = end - begun;
    // The card numbers its frames, so a jump in them is what it played without us. The hole after a late block is the
    // same gap.
    unsigned frames = out->mBuffers[0].mDataByteSize / sizeof(float) / out->mBuffers[0].mNumberChannels;
    long left = next < 0 ? 0 : (long)((leaves_at->mSampleTime - next) / frames + .5);
    next = leaves_at->mSampleTime + frames;
    if (left > 0 && late_before) left--;
    double length = frames * 1e9 / rate;
    int late = took >= length || end > leaves;
    if (late) gap(begun, took, 1, took >= length ? "tookTooLong" : "readyTooLate");
    if (left > 0) gap(begun, took, (unsigned)left, "leftOut");
    late_before = late;
    if (took / length > atomic_load(&slowest)) atomic_store(&slowest, took / length);
    atomic_fetch_add(&blocks, 1);
    return 0;
}

static void enough(int signal) { (void)signal, stop = 1; }

int main(void) {
    mach_timebase_info(&base);
    setvbuf(stdout, NULL, _IOLBF, 0);
    signal(SIGTERM, enough), signal(SIGINT, enough);
    uint64_t best = UINT64_MAX;
    for (int i = 0; i < 20; i++) {
        uint64_t start = now();
        sum(steps);
        uint64_t took = now() - start;
        if (took < best) best = took;
    }
    steps = steps * SUM_NS / (best ? best : 1);

    AudioObjectID device = 0;
    AudioObjectPropertyAddress address = {kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, 0};
    UInt32 size = sizeof device, frames = FRAMES;
    OSStatus error = AudioObjectGetPropertyData(kAudioObjectSystemObject, &address, 0, NULL, &size, &device);
    address.mSelector = kAudioDevicePropertyNominalSampleRate, size = sizeof rate;
    if (!error) error = AudioObjectGetPropertyData(device, &address, 0, NULL, &size, &rate);
    address.mSelector = kAudioDevicePropertyBufferFrameSize;
    if (!error) error = AudioObjectSetPropertyData(device, &address, 0, NULL, sizeof frames, &frames);
    AudioDeviceIOProcID proc = NULL;
    if (!error) error = AudioDeviceCreateIOProcID(device, fill, NULL, &proc);
    if (!error) error = AudioDeviceStart(device, proc);
    if (error) {
        printf("no sound: %d\n", (int)error);
        return 1;
    }
    // From the clock of the sound to the one on the wall.
    struct timeval wall;
    gettimeofday(&wall, NULL);
    double off = wall.tv_sec + wall.tv_usec / 1e6 - now() / 1e9;
    for (unsigned told = 0;;) {
        int last = stop;
        for (; told < atomic_load(&found); told++) {
            printf("gap %.3f %s %u %.2f\n", gaps[told].begun / 1e9 + off, gaps[told].why, gaps[told].count, gaps[told].took / 1e6);
        }
        if (last) break;
        usleep(100000);
    }
    AudioDeviceStop(device, proc);
    printf("end %u blocks of %d at %.0f Hz, the slowest took %.2f of its time\n", atomic_load(&blocks), FRAMES, rate, atomic_load(&slowest));
    return 0;
}
