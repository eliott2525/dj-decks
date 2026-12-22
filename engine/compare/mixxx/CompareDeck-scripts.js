// Automated Mixxx controller script for blind-test loop recording.
// Target loop positions are injected by drive_mixxx.py before Mixxx starts.
var CompareDeck = {};

// Defaults (replaced by drive_mixxx.py from track.json).
CompareDeck.TOTAL_FRAMES = __TOTAL_FRAMES__;
CompareDeck.LOOP_START_FRAME = __LOOP_START_FRAME__;
CompareDeck.LOOP_END_FRAME = __LOOP_END_FRAME__;
CompareDeck.LAPS = __LAPS__;

CompareDeck.state = "idle";
CompareDeck.timer = 0;
CompareDeck.lapCount = 0;
CompareDeck.lastPos = -1;
CompareDeck.loopArmed = false;

CompareDeck.configureCleanDeck = function () {
    // Normal speed, quantize on, key lock off, unity gain, no effects.
    engine.setValue("[Master]", "gain", 1.0);
    engine.setValue("[Master]", "balance", 0.0);
    engine.setValue("[Master]", "crossfader", 0.0);
    engine.setValue("[Master]", "mono_mixdown", 0);

    engine.setValue("[Channel1]", "volume", 1.0);
    engine.setValue("[Channel1]", "pregain", 1.0);
    engine.setValue("[Channel1]", "rate", 0.0);
    engine.setValue("[Channel1]", "keylock", 0);
    engine.setValue("[Channel1]", "quantize", 1);
    engine.setValue("[Channel1]", "mute", 0);
    engine.setValue("[Channel1]", "orientation", 1);

    // Disable all effect units on Channel1 and Master.
    for (var u = 1; u <= 4; u++) {
        engine.setValue("[EffectRack1_EffectUnit" + u + "]", "group_[Channel1]_enable", 0);
        engine.setValue("[EffectRack1_EffectUnit" + u + "]", "group_[Master]_enable", 0);
    }

    // Flat EQs.
    engine.setValue("[EqualizerRack1_[Channel1]_Effect1]", "parameter1", 1.0);
    engine.setValue("[EqualizerRack1_[Channel1]_Effect1]", "parameter2", 1.0);
    engine.setValue("[EqualizerRack1_[Channel1]_Effect1]", "parameter3", 1.0);
};

CompareDeck.startSequence = function () {
    if (CompareDeck.state !== "idle") {
        return;
    }
    CompareDeck.state = "waiting_load";
    print("COMPARE_STATUS: waiting for track load");

    CompareDeck.timer = engine.beginTimer(50, function () {
        var loaded = engine.getValue("[Channel1]", "track_loaded");
        var trackSamples = engine.getValue("[Channel1]", "track_samples");
        var bpm = engine.getValue("[Channel1]", "bpm");
        var recStatus = engine.getValue("[Recording]", "status");

        if (CompareDeck.state === "waiting_load") {
            if (loaded > 0 && trackSamples > 0) {
                CompareDeck.configureCleanDeck();
                var ratio = trackSamples / CompareDeck.TOTAL_FRAMES;
                CompareDeck.sampleScale = ratio;
                CompareDeck.startPos = Math.round(CompareDeck.LOOP_START_FRAME * ratio);
                CompareDeck.endPos = Math.round(CompareDeck.LOOP_END_FRAME * ratio);
                print(
                    "COMPARE_LOADED: track_samples=" + trackSamples +
                    " ratio=" + ratio.toFixed(4) +
                    " bpm=" + bpm.toFixed(3) +
                    " target_start=" + CompareDeck.startPos +
                    " target_end=" + CompareDeck.endPos
                );

                // Reset to start and turn on Mixxx's built-in lossless WAV recorder.
                engine.setValue("[Channel1]", "playposition", 0.0);
                if (recStatus === 0) {
                    engine.setValue("[Recording]", "toggle_recording", 1);
                }
                CompareDeck.state = "waiting_record";
                CompareDeck.ticks = 0;
            }
            return;
        }

        if (CompareDeck.state === "waiting_record") {
            CompareDeck.ticks++;
            if (recStatus === 2 || CompareDeck.ticks >= 40) {
                print("COMPARE_RECORDING: status=" + recStatus + " ticks=" + CompareDeck.ticks);
                CompareDeck.configureCleanDeck();
                engine.setValue("[Channel1]", "playposition", 0.0);
                engine.setValue("[Channel1]", "loop_start_position", CompareDeck.startPos);
                engine.setValue("[Channel1]", "loop_end_position", CompareDeck.endPos);
                engine.setValue("[Channel1]", "reloop_toggle", 1);
                engine.setValue("[Channel1]", "play", 1);
                CompareDeck.state = "playing";
                CompareDeck.ticks = 0;
                CompareDeck.lastPos = 0;
                CompareDeck.lapCount = 0;
                print(
                    "COMPARE_PLAYING: loop_enabled=" + engine.getValue("[Channel1]", "loop_enabled") +
                    " loop_start=" + engine.getValue("[Channel1]", "loop_start_position") +
                    " loop_end=" + engine.getValue("[Channel1]", "loop_end_position") +
                    " pregain=" + engine.getValue("[Channel1]", "pregain") +
                    " gain=" + engine.getValue("[Master]", "gain")
                );
            }
            return;
        }

        if (CompareDeck.state === "playing") {
            CompareDeck.ticks++;
            var pos = engine.getValue("[Channel1]", "playposition") * trackSamples;
            var loopOn = engine.getValue("[Channel1]", "loop_enabled");

            // Re-arm loop if it wasn't active when play started before loop_start.
            if (!loopOn && pos >= CompareDeck.startPos && pos < CompareDeck.endPos && !CompareDeck.loopArmed) {
                CompareDeck.loopArmed = true;
                engine.setValue("[Channel1]", "loop_start_position", CompareDeck.startPos);
                engine.setValue("[Channel1]", "loop_end_position", CompareDeck.endPos);
                engine.setValue("[Channel1]", "reloop_toggle", 1);
                print("COMPARE_ARMED_LOOP: pos=" + Math.round(pos) + " loop_enabled=" + engine.getValue("[Channel1]", "loop_enabled"));
            }

            // Detect backward wrap to count laps.
            if (CompareDeck.lastPos > CompareDeck.startPos + 10000 && pos < CompareDeck.lastPos - 10000) {
                CompareDeck.lapCount++;
                print("COMPARE_LAP: " + CompareDeck.lapCount + " pos=" + Math.round(pos));
            }
            CompareDeck.lastPos = pos;

            if (CompareDeck.ticks % 20 === 0) {
                print(
                    "COMPARE_TICK: t=" + (CompareDeck.ticks * 0.05).toFixed(2) +
                    "s pos=" + Math.round(pos) +
                    " loop_enabled=" + loopOn +
                    " laps=" + CompareDeck.lapCount
                );
            }

            if (CompareDeck.lapCount >= CompareDeck.LAPS || CompareDeck.ticks >= 500) {
                engine.setValue("[Channel1]", "play", 0);
                if (engine.getValue("[Recording]", "status") === 2) {
                    engine.setValue("[Recording]", "toggle_recording", 1);
                }
                CompareDeck.state = "stopping";
                CompareDeck.ticks = 0;
                print("COMPARE_STOPPING: laps=" + CompareDeck.lapCount);
            }
            return;
        }

        if (CompareDeck.state === "stopping") {
            CompareDeck.ticks++;
            if (engine.getValue("[Recording]", "status") === 0 || CompareDeck.ticks >= 40) {
                engine.stopTimer(CompareDeck.timer);
                CompareDeck.timer = 0;
                CompareDeck.state = "done";
                print("COMPARE_DONE: recording_status=" + engine.getValue("[Recording]", "status"));
                midi.sendShortMsg(0x90, 0x3C, 0x7F);
            }
        }
    }, false);
};

CompareDeck.init = function (id, debugging) {
    print("COMPARE_INIT: id=" + id + " debugging=" + debugging);
    CompareDeck.startSequence();
};

CompareDeck.shutdown = function () {
    if (CompareDeck.timer) {
        engine.stopTimer(CompareDeck.timer);
        CompareDeck.timer = 0;
    }
    print("COMPARE_SHUTDOWN");
};

CompareDeck.onCommand = function (channel, control, value, status, group) {
    print("COMPARE_MIDI: ctrl=" + control + " val=" + value);
    if (control === 1 && value > 0) {
        CompareDeck.startSequence();
    }
};
