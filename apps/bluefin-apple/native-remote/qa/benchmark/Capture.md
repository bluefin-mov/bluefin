# Capture cadence diagnostics

Build the native-window program with the commands in the Native Remote README.
It uses only its own process's generated panel. Run both explicit-interval and
native-interval modes with fresh disposable local fixtures. On the Mac, leave
the test panel visible on an unlocked display and record concurrent workloads.
The test does not change display modes or select any other application's content.

The output distinguishes application redraw requests, source presentation
intervals, callback arrival intervals, idle and blank samples, encoder admission
backpressure and time spent submitting to the encoder. The maximum encode submit
time includes warm-up. It excludes asynchronous hardware completion. A long
callback gap can include compositor, scheduling or source stalls. It does not
identify their root cause by itself.

Use `python3 -B capture.py trial.log` to classify the result. An occluded panel,
an unknown actual refresh rate or a mode below 120 Hz cannot qualify the
high-refresh experiment. A passing classification always leaves physical
input-to-photon latency and hardware throughput limits unverified. Run
`python3 -B -m unittest test_capture -v` to check rejection cases.

NativeLoop writes named `qa_failed` errors and returns a nonzero status for
invalid arguments, fixtures, saved-owner checks, paths and service checks.
Compile the QA programs with `-g` as well as `-O` to preserve source locations
for any future unexpected trap. Keep the matching binary, symbols, source digest
and private crash evidence until the defect is resolved. Never infer a resolved
crash from later passing trials alone.
