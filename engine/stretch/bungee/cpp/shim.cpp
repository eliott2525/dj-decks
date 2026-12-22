// Thin C bridge around Bungee::Stretcher<Bungee::Basic>.
// Every entry point is noexcept and catches all C++ exceptions so nothing can
// unwind across the FFI border into Rust.

#include "bungee/Bungee.h"

#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <new>

#if defined(__x86_64__) || defined(_M_X64) || defined(__SSE__)
#include <xmmintrin.h>
#endif

namespace {

// Flush subnormal floats to zero while running Bungee, then restore the caller's
// floating-point control register on exit so we never leak state to other code.
struct ScopedFlushDenormals {
#if defined(__x86_64__) || defined(_M_X64)
    unsigned int saved;
    ScopedFlushDenormals() noexcept : saved(_mm_getcsr()) {
        // Bit 15 = FTZ, bit 6 = DAZ (supported on all x86-64 CPUs).
        _mm_setcsr(saved | 0x8040u);
    }
    ~ScopedFlushDenormals() noexcept {
        _mm_setcsr(saved);
    }
#elif defined(__SSE__)
    unsigned int saved;
    ScopedFlushDenormals() noexcept : saved(_mm_getcsr()) {
        _mm_setcsr(saved | 0x8000u);
    }
    ~ScopedFlushDenormals() noexcept {
        _mm_setcsr(saved);
    }
#elif (defined(__aarch64__) || defined(_M_ARM64)) && (defined(__GNUC__) || defined(__clang__))
    std::uint64_t saved;
    ScopedFlushDenormals() noexcept : saved(0) {
        asm volatile("mrs %0, fpcr" : "=r"(saved));
        // Bit 24 = FZ (flush-to-zero) in AArch64 FPCR.
        std::uint64_t next = saved | (1ULL << 24);
        asm volatile("msr fpcr, %0" : : "r"(next));
    }
    ~ScopedFlushDenormals() noexcept {
        asm volatile("msr fpcr, %0" : : "r"(saved));
    }
#else
    ScopedFlushDenormals() noexcept = default;
    ~ScopedFlushDenormals() noexcept = default;
#endif
    ScopedFlushDenormals(const ScopedFlushDenormals &) = delete;
    ScopedFlushDenormals &operator=(const ScopedFlushDenormals &) = delete;
};

struct BungeeHandle {
    Bungee::Stretcher<Bungee::Basic> stretcher;
    int hop;
    int reach;

    BungeeHandle(int sample_rate, int channel_count, int log2_hop_adjust)
        : stretcher(Bungee::SampleRates{sample_rate, sample_rate}, channel_count, log2_hop_adjust),
          hop(0),
          reach(0) {
        // Measure Bungee's exact hop and half-window reach once at setup, then flush.
        Bungee::Request probe{};
        probe.position = 0.0;
        probe.speed = 1.0;
        probe.pitch = 1.0;
        probe.reset = true;
        probe.resampleMode = resampleMode_autoOut;

        const Bungee::InputChunk in_chunk = stretcher.specifyGrain(probe, 0.0);
        stretcher.analyseGrain(nullptr, 0, 0, 0);
        Bungee::OutputChunk out_chunk{};
        stretcher.synthesiseGrain(out_chunk);

        if (in_chunk.end > 0 && in_chunk.begin == -in_chunk.end && out_chunk.frameCount > 0) {
            reach = in_chunk.end;
            hop = out_chunk.frameCount;
        }
        flush();
    }

    void flush() noexcept {
        Bungee::Request flush_req{};
        flush_req.position = std::numeric_limits<double>::quiet_NaN();
        flush_req.speed = std::numeric_limits<double>::quiet_NaN();
        flush_req.pitch = 1.0;
        flush_req.reset = true;
        flush_req.resampleMode = resampleMode_autoOut;

        Bungee::OutputChunk dummy{};
        // Bungee holds 4 grains in its ring and 4 hops in lappedSynthesisBuffer.
        // Four invalid grains zero every slot without allocating.
        for (int i = 0; i < 4; ++i) {
            (void)stretcher.specifyGrain(flush_req, 0.0);
            stretcher.analyseGrain(nullptr, 0, 0, 0);
            stretcher.synthesiseGrain(dummy);
        }
    }
};

} // namespace

extern "C" {

BungeeHandle *bungee_shim_create(int sample_rate, int channels, int log2_hop_adjust) noexcept {
    if (sample_rate < 2048 || channels != 2 || log2_hop_adjust < -1 || log2_hop_adjust > 1) {
        return nullptr;
    }
    try {
        auto *h = new (std::nothrow) BungeeHandle(sample_rate, channels, log2_hop_adjust);
        if (!h) {
            return nullptr;
        }
        if (h->hop <= 0 || h->reach <= 0) {
            delete h;
            return nullptr;
        }
        return h;
    } catch (...) {
        return nullptr;
    }
}

void bungee_shim_destroy(BungeeHandle *h) noexcept {
    try {
        delete h;
    } catch (...) {
    }
}

int bungee_shim_hop(const BungeeHandle *h) noexcept {
    return h ? h->hop : 0;
}

int bungee_shim_reach(const BungeeHandle *h) noexcept {
    return h ? h->reach : 0;
}

void bungee_shim_reset(BungeeHandle *h) noexcept {
    if (!h) {
        return;
    }
    try {
        ScopedFlushDenormals ftz;
        h->flush();
    } catch (...) {
    }
}

int bungee_shim_grain(
    BungeeHandle *h,
    const float *input_planar,
    std::intptr_t input_stride,
    double position,
    double speed,
    int reset,
    float *out_interleaved,
    int out_frames
) noexcept {
    if (!h || !input_planar || !out_interleaved || out_frames < h->hop || input_stride < 2 * h->reach) {
        if (out_interleaved && out_frames > 0) {
            std::memset(out_interleaved, 0, static_cast<std::size_t>(out_frames) * 2 * sizeof(float));
        }
        return 0;
    }
    try {
        ScopedFlushDenormals ftz;

        Bungee::Request req{};
        req.position = position;
        req.speed = speed;
        req.pitch = 1.0;
        req.reset = reset != 0;
        req.resampleMode = resampleMode_autoOut;

        const double buf_start = position - static_cast<double>(h->reach);
        const Bungee::InputChunk in_chunk = h->stretcher.specifyGrain(req, buf_start);
        if (in_chunk.begin != 0 || in_chunk.end != 2 * h->reach) {
            // Keep Bungee's 3-step call sequence intact so it never aborts.
            h->stretcher.analyseGrain(nullptr, 0, 0, 0);
            Bungee::OutputChunk dummy{};
            h->stretcher.synthesiseGrain(dummy);
            std::memset(out_interleaved, 0, static_cast<std::size_t>(h->hop) * 2 * sizeof(float));
            return 0;
        }

        h->stretcher.analyseGrain(input_planar, input_stride, 0, 0);

        Bungee::OutputChunk out_chunk{};
        h->stretcher.synthesiseGrain(out_chunk);

        if (!out_chunk.data || out_chunk.frameCount != h->hop) {
            std::memset(out_interleaved, 0, static_cast<std::size_t>(h->hop) * 2 * sizeof(float));
            return 0;
        }

        const float *left = out_chunk.data;
        const float *right = out_chunk.data + out_chunk.channelStride;
        for (int i = 0; i < h->hop; ++i) {
            float l = left[i];
            float r = right[i];
            if (!std::isfinite(l) || std::fabs(l) < 1e-20f) {
                l = 0.0f;
            }
            if (!std::isfinite(r) || std::fabs(r) < 1e-20f) {
                r = 0.0f;
            }
            out_interleaved[2 * i] = l;
            out_interleaved[2 * i + 1] = r;
        }
        return 1;
    } catch (...) {
        std::memset(out_interleaved, 0, static_cast<std::size_t>(h->hop) * 2 * sizeof(float));
        return 0;
    }
}

} // extern "C"
