# Independent static review at 603f075

**U5 e574d3b — accept direct knob rings; incomplete for EQ.** The plan
sums signed unipolar and bipolar limits, clips the normalized interval and
reads the Flow base through an atomic. The app checks descriptor identity
and rebuild state. Both generic knob paths forward travel separately from
the editable value. The range is potential travel, not measured peaks.
`views/devices/equalizer.rs` uses its own graph and DragValue controls
(around lines 296 and 364); neither reads `modulation`. A live EQ frequency
route therefore has no corresponding travel display there. Cover that
path and its reset/fine/entry gestures before claiming every control.

**U3 71a4fa9 and current shell/VM — accept registered built-ins.**
The guide is compiled into the crate. The shell scopes targets per viewport
and pass, favors hover over focus and resets the 600 ms timer on target
change, pointer down or blocked input. F1 uses the current registry card
without waiting for hover. Registry copy and offline anchor tests cover
different failure modes. Follow-up: EQ graph handles register frequency
alone even where a second axis changes gain; check the gain field separately.
This review does not establish help for hosted controls or exercise a GUI.

I did not access forbidden sources (§0.2).
