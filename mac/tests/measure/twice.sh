#!/bin/bash
# Holds the program still while it measures: once for a moment, and then again and again.
app=$1
sysctl -n hw.model; uptime
echo "== As it is"; "$app" --sound-check; echo "exit $?"
echo "== Once held still for 0.3 s"
"$app" --sound-check & pid=$!
sleep 1; kill -STOP $pid; sleep .3; kill -CONT $pid; wait $pid; echo "exit $?"
echo "== Held still again and again"
"$app" --sound-check & pid=$!
while kill -STOP $pid 2> /dev/null; do sleep .05; kill -CONT $pid; sleep .15; done
wait $pid; echo "exit $?"
