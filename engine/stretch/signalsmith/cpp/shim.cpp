#include "shim.h"

#include <climits>
#include <cstdint>
#include <new>

#if defined(__SSE__) || defined(_M_X64) || (defined(_M_IX86_FP) && _M_IX86_FP >= 1)
#include <xmmintrin.h>
#define DECK_HAS_SSE 1
#else
#define DECK_HAS_SSE 0
#endif

#include "signalsmith-stretch.h"

namespace {

// Flushes subnormal floats to zero while inside C++ DSP code and restores the caller's FP control on return.
struct DenormalGuard {
#if DECK_HAS_SSE
    unsigned int saved;
    DenormalGuard() noexcept {
        saved = _mm_getcsr();
        // FTZ (bit 15) and DAZ (bit 6) prevent slow microcode traps on tiny numbers.
        _mm_setcsr(saved | 0x8040u);
    }
    ~DenormalGuard() noexcept {
        _mm_setcsr(saved);
    }
#elif defined(__aarch64__)
    std::uint64_t saved;
    DenormalGuard() noexcept {
        asm volatile("mrs %0, fpcr" : "=r"(saved));
        // FZ (bit 24) flushes subnormal floats to zero on AArch64.
        std::uint64_t next = saved | (std::uint64_t(1) << 24);
        asm volatile("msr fpcr, %0" : : "r"(next));
    }
    ~DenormalGuard() noexcept {
        asm volatile("msr fpcr, %0" : : "r"(saved));
    }
#else
    DenormalGuard() noexcept {}
    ~DenormalGuard() noexcept {}
#endif
    DenormalGuard(const DenormalGuard &) = delete;
    DenormalGuard &operator=(const DenormalGuard &) = delete;
};

// Deterministic xorshift64 RNG pointing into SignalsmithHandle so reset() makes state reproducible.
constexpr std::uint64_t INITIAL_RNG_STATE = 0x9e3779b97f4a7c15ULL;

struct ResettableRng {
    using result_type = std::uint32_t;
    std::uint64_t *state;

    explicit ResettableRng(long addr) noexcept : state(reinterpret_cast<std::uint64_t *>(addr)) {}

    static constexpr result_type min() noexcept { return 0; }
    static constexpr result_type max() noexcept { return 0xffffffffu; }

    result_type operator()() noexcept {
        std::uint64_t x = *state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *state = x;
        return static_cast<result_type>(x >> 32);
    }
};

struct InterleavedIn {
    const float *data;
    struct Channel {
        const float *data;
        int channel;
        float operator[](int index) const noexcept {
            return data[static_cast<std::size_t>(index) * 2u + static_cast<std::size_t>(channel)];
        }
    };
    Channel operator[](int channel) const noexcept {
        return Channel{data, channel};
    }
};

struct InterleavedOut {
    float *data;
    struct Channel {
        float *data;
        int channel;
        float &operator[](int index) const noexcept {
            return data[static_cast<std::size_t>(index) * 2u + static_cast<std::size_t>(channel)];
        }
    };
    Channel operator[](int channel) const noexcept {
        return Channel{data, channel};
    }
};

} // namespace

struct SignalsmithHandle {
    std::uint64_t rng_state;
#if INTPTR_MAX <= LONG_MAX
    using Stretcher = signalsmith::stretch::SignalsmithStretch<float, ResettableRng>;
#else
    using Stretcher = signalsmith::stretch::SignalsmithStretch<float>;
#endif
    Stretcher stretch;

    SignalsmithHandle()
        : rng_state(INITIAL_RNG_STATE),
#if INTPTR_MAX <= LONG_MAX
          stretch(reinterpret_cast<long>(&rng_state))
#else
          stretch(0)
#endif
    {
    }

    SignalsmithHandle(const SignalsmithHandle &) = delete;
    SignalsmithHandle &operator=(const SignalsmithHandle &) = delete;
    SignalsmithHandle(SignalsmithHandle &&) = delete;
    SignalsmithHandle &operator=(SignalsmithHandle &&) = delete;
};

extern "C" {

SignalsmithHandle *signalsmith_create(int block_samples, int interval_samples, int split_computation) {
    if (block_samples < 4 || interval_samples < 1 || interval_samples > block_samples) {
        return nullptr;
    }
    try {
        SignalsmithHandle *handle = new (std::nothrow) SignalsmithHandle();
        if (!handle) {
            return nullptr;
        }
        handle->stretch.configure(2, block_samples, interval_samples, split_computation != 0);
        return handle;
    } catch (...) {
        return nullptr;
    }
}

void signalsmith_destroy(SignalsmithHandle *handle) {
    if (!handle) {
        return;
    }
    try {
        delete handle;
    } catch (...) {
    }
}

int signalsmith_block_samples(const SignalsmithHandle *handle) {
    return handle ? handle->stretch.blockSamples() : 0;
}

int signalsmith_interval_samples(const SignalsmithHandle *handle) {
    return handle ? handle->stretch.intervalSamples() : 0;
}

int signalsmith_input_latency(const SignalsmithHandle *handle) {
    return handle ? handle->stretch.inputLatency() : 0;
}

int signalsmith_output_latency(const SignalsmithHandle *handle) {
    return handle ? handle->stretch.outputLatency() : 0;
}

int signalsmith_seek_length(const SignalsmithHandle *handle) {
    return handle ? handle->stretch.seekLength() : 0;
}

void signalsmith_reset(SignalsmithHandle *handle) {
    if (!handle) {
        return;
    }
    try {
        handle->rng_state = INITIAL_RNG_STATE;
        handle->stretch.reset();
    } catch (...) {
    }
}

void signalsmith_seek_and_process(
    SignalsmithHandle *handle,
    const float *seek_frames,
    int seek_count,
    double playback_rate,
    float *out_frames,
    int out_count
) {
    if (!handle || !seek_frames || !out_frames || seek_count < 0 || out_count < 0) {
        return;
    }
    try {
        DenormalGuard guard;
        InterleavedIn in_view{seek_frames};
        InterleavedIn empty_in{nullptr};
        InterleavedOut out_view{out_frames};
        handle->stretch.seek(in_view, seek_count, playback_rate);
        handle->stretch.process(empty_in, 0, out_view, out_count);
    } catch (...) {
    }
}

void signalsmith_feed_and_process(
    SignalsmithHandle *handle,
    const float *in_frames,
    int in_count,
    float *out_frames,
    int out_count
) {
    if (!handle || !out_frames || in_count < 0 || out_count < 0 || (in_count > 0 && !in_frames)) {
        return;
    }
    try {
        DenormalGuard guard;
        InterleavedIn in_view{in_frames};
        InterleavedIn empty_in{nullptr};
        InterleavedOut empty_out{nullptr};
        InterleavedOut out_view{out_frames};
        handle->stretch.process(in_view, in_count, empty_out, 0);
        handle->stretch.process(empty_in, 0, out_view, out_count);
    } catch (...) {
    }
}

} // extern "C"
