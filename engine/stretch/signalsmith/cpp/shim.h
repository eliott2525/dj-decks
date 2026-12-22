#ifndef DECK_SIGNALSMITH_SHIM_H
#define DECK_SIGNALSMITH_SHIM_H

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SignalsmithHandle SignalsmithHandle;

// Allocates and configures a stereo Signalsmith Stretch instance. Returns NULL on failure.
SignalsmithHandle *signalsmith_create(int block_samples, int interval_samples, int split_computation);

// Frees a handle created by signalsmith_create. Safe to pass NULL.
void signalsmith_destroy(SignalsmithHandle *handle);

int signalsmith_block_samples(const SignalsmithHandle *handle);
int signalsmith_interval_samples(const SignalsmithHandle *handle);
int signalsmith_input_latency(const SignalsmithHandle *handle);
int signalsmith_output_latency(const SignalsmithHandle *handle);
int signalsmith_seek_length(const SignalsmithHandle *handle);

// Resets internal STFT, phase vocoder and RNG state without allocating.
void signalsmith_reset(SignalsmithHandle *handle);

// Seeds input history with seek_count stereo interleaved frames, then produces out_count stereo interleaved frames.
void signalsmith_seek_and_process(
    SignalsmithHandle *handle,
    const float *seek_frames,
    int seek_count,
    double playback_rate,
    float *out_frames,
    int out_count
);

// Feeds in_count new stereo interleaved frames, then produces out_count stereo interleaved frames.
void signalsmith_feed_and_process(
    SignalsmithHandle *handle,
    const float *in_frames,
    int in_count,
    float *out_frames,
    int out_count
);

#ifdef __cplusplus
}
#endif

#endif
