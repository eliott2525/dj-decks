#!/bin/sh
# The tests to run while working. Takes the same options as `cargo test`:
#   engine/quick-test.sh -p deck-core
#
# It leaves out two slow groups. They don't test the engine: they plant faults to prove that our own checks catch them.
#   report::reference::   the report          run them when you change bench/src/report/
#   the three others      the key lock exam   run them when you change bench/src/measure/stretch*
# Run a group with `cargo test -p deck-bench report::reference::` or `cargo test -p deck-bench --test stretch_second_exam`.
#
# It doesn't replace `cargo test`: the coordinator runs that before each merge, and GitHub on each pull request.
cd "$(dirname "$0")" || exit 1
exec cargo test "$@" -- \
  --skip report::reference:: \
  --skip a_perfect_sound_passes_every_line \
  --skip a_change_that_nobody_hears_passes_too \
  --skip each_planted_fault_fails_on_its_line
