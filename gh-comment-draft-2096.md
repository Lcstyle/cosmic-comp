## Update: DPMS-on Black Lock Screen — Root Cause Found and Fixed

Following up on this issue. All 7 original suspend/resume commits continue to work correctly after rebasing onto epoch 1.0.9 (58 upstream commits forward) with no modifications needed. S3 suspend/resume, PrepareForSleep handling, inhibitor re-acquisition, surface state reset — all solid. Only one additional commit was needed to address the remaining DPMS-on intermittent failure.

### Background: The Gap in the Original Fix

The original v3 fix sent `frame_done` callbacks after both S3 resume and DPMS-on via `send_frames(&output, None)` ([`73946193`](https://github.com/Lcstyle/cosmic-comp/commit/73946193)). S3 worked reliably (10+ hour tests), but DPMS-on was always intermittent: ~6/7 success rate, with the 1-in-7 failure documented as an outstanding risk but never root-caused.

After rebasing onto epoch 1.0.9, I retested with a 30-second DPMS timeout and the failure reproduced immediately on the first attempt. That gave me a fast reproduction path. I added `warn!()` diagnostics to `send_frames` and `set_all_surfaces_dpms_on()` to trace exactly where the frame callback delivery chain breaks.

### Root Cause

`send_frames()` in `output_power.rs` calls `surface_primary_scanout_output()` for each surface in the lock surface tree. During DPMS-on, the NVIDIA modeset is still in-flight (evidenced by the `Failed to destroy old mode property blob` errors), and `surface_primary_scanout_output()` returns `None` for subsurfaces. This causes `send_frames` to **silently skip** delivering frame callbacks to the lock surface children — leaving the greeter stuck at `RequestedRedraw` and unable to render.

### Diagnostic Evidence

Added `warn!()` instrumentation to `send_frames` and `set_all_surfaces_dpms_on()`. On a failed DPMS wake:

```
[DPMS-ON] surfaces restored, calling send_frames on all outputs
[DPMS-ON] send_frames for output: DP-2
[SEND-FRAMES] delivering frame callback to lock surface on DP-2
[SEND-FRAMES] SKIPPED surface on DP-2: primary_scanout=None (expected Some(DP-2))
[SEND-FRAMES] SKIPPED surface on DP-2: primary_scanout=None (expected Some(DP-2))
...
[DPMS-ON] send_frames complete for 4 outputs
Failed to destroy old mode property blob (x4)
```

The lock surface itself exists, but its child surfaces have `primary_scanout=None` → callbacks dropped → greeter never renders → black screen with visible cursor.

### Why S3 Resume Works But DPMS Didn't

The S3 resume path in `kms/mod.rs` already has a **direct callback drain** that bypasses the `surface_primary_scanout_output` check ([`2290a803`](https://github.com/Lcstyle/cosmic-comp/commit/2290a803)):

```rust
// S3 resume path (kms/mod.rs) — already had this
let stuck_callbacks = compositor::with_states(lock_surface.wl_surface(), |states| {
    let mut attrs = states.cached_state.get::<SurfaceAttributes>();
    if attrs.current().frame_callbacks.is_empty()
        && !attrs.pending().frame_callbacks.is_empty()
    {
        Some(std::mem::take(&mut attrs.pending().frame_callbacks))
    } else {
        None
    }
});
```

The DPMS-on path in `output_power.rs` only called `send_frames()` without this safety net. That was the gap — `send_frames` is fine for normal rendering but insufficient for power-state recovery where scanout output tracking is stale.

### Fix

The S3 resume path already had a safety net for this exact scenario — [`2290a803`](https://github.com/Lcstyle/cosmic-comp/commit/2290a803) ("drain pending frame callbacks for lock surfaces on resume") directly inspects lock surfaces for stuck pending callbacks and calls `callback.done()` on them, bypassing the scanout check entirely. This was only in the S3 path (`kms/mod.rs`), not the DPMS path (`output_power.rs`). That was the oversight.

Ported the same callback drain to `set_all_surfaces_dpms_on()` in [`692b3682`](https://github.com/Lcstyle/cosmic-comp/commit/692b3682). After the existing `send_frames` loop, directly inspect each lock surface for stuck pending callbacks and force-deliver them.

**Result:** 15+ DPMS wake cycles with zero black screens, including on the epoch 1.0.9 rebase that previously failed on the first attempt. The drain fires reliably and the greeter renders on all 4 outputs every time. Journal confirms:

```
[DPMS-ON] draining stuck pending frame callbacks for lock surface (x4 outputs)
Failed to destroy old mode property blob (x4) ← still happens, but no longer breaks rendering
```

### Directly Related Issues (grey/black lock screen on DPMS wake or sleep resume)

The following issues report the same user-visible symptom: grey or black lock screen after DPMS wake or S3 resume, greeter accepts input but never renders, mouse cursor visible.

- **cosmic-greeter #17** — Master greeter issue (open since Mar 2024, 17+ comments). Grey screen, input works, cursor visible, fixed by `killall cosmic-greeter`. Reporter `teabreaking` notes `Failed to destroy old mode property blob` on every wake — same NVIDIA blob errors. Affects AMD, Intel, and NVIDIA. Both active-lock and resume triggers.

- **cosmic-comp #1113** — Wake from sleep on NVIDIA (3080 Ti, triple DP). Blank screen with mouse pointer on resume. Reporter notes surfaces "only redraw when something provokes a re-render" — exactly what happens when frame callbacks are dropped.

- **cosmic-epoch #1822** — Lock screen fails requiring reboot after sleep (System76 Thelio Major, NVIDIA). Blank lock screen, progressed from "can type password blind" to needing reboot.

- **cosmic-epoch #1966** — Grey screen with mouse cursor on boot/resume, only mouse responds. `Device is currently paused, operation rejected` in logs. Restart greeter fixes it. Heavily cross-referenced as master tracking issue.

- **cosmic-epoch #3195** — Grey screen after suspend, ~1-in-20 intermittent rate. Closed as duplicate of cosmic-greeter #17 by maintainer.

- **cosmic-epoch #1806** — Grey screen on lock and sleep. Same symptom, both trigger paths.

The bug is **not GPU-specific** — it's compositor-level frame callback lifecycle management. The `surface_primary_scanout_output` check in `send_frames` is correct for normal rendering but must be bypassed for power-state recovery. The S3 path already does this; the DPMS path was missing it.

**Note:** This gap was actually flagged in my original investigation by a second opinion review as verification point #3: *"Resume ordering: Ensure send_frames fires after outputs are logically active. Re-probe timer handles this."* The re-probe timer handles it for S3, but the DPMS path had no equivalent delay or bypass — it was just assumed `send_frames` would deliver unconditionally. The diagnostic instrumentation proved it doesn't.

### My Fork

The full suspend/resume fix set (8 commits) plus this DPMS drain fix on [`Lcstyle/cosmic-comp:rebased-clean`](https://github.com/Lcstyle/cosmic-comp/tree/rebased-clean):

| Commit | Description |
|--------|-------------|
| [`5bb36e9b`](https://github.com/Lcstyle/cosmic-comp/commit/5bb36e9b) | PrepareForSleep D-Bus signal handler |
| [`73946193`](https://github.com/Lcstyle/cosmic-comp/commit/73946193) | Send frame callbacks after DPMS-on and S3 resume |
| [`5c2d16e1`](https://github.com/Lcstyle/cosmic-comp/commit/5c2d16e1) | Reset KMS surface state on S3 resume |
| [`2290a803`](https://github.com/Lcstyle/cosmic-comp/commit/2290a803) | Drain pending frame callbacks for lock surfaces on S3 resume |
| [`2d7e1a78`](https://github.com/Lcstyle/cosmic-comp/commit/2d7e1a78) | Timeout on surface suspend (deadlock prevention) |
| [`ee383738`](https://github.com/Lcstyle/cosmic-comp/commit/ee383738) | Restore DPMS-on before suspending surfaces |
| [`004a3720`](https://github.com/Lcstyle/cosmic-comp/commit/004a3720) | Synchronous sleep inhibitor re-acquisition |
| [`692b3682`](https://github.com/Lcstyle/cosmic-comp/commit/692b3682) | **NEW: Drain stuck frame callbacks for lock surfaces on DPMS-on** |

Happy to submit a PR if there's interest in upstreaming this. The DPMS callback drain ([`692b3682`](https://github.com/Lcstyle/cosmic-comp/commit/692b3682)) is a small, self-contained change to `output_power.rs` (~25 lines).

---

### Addendum: Other QoL Fixes on the Same Branch

The branch also carries a few unrelated quality-of-life fixes that have been working well:

- [`115e5168`](https://github.com/Lcstyle/cosmic-comp/commit/115e5168) — **Clamp floating window size to target output on cross-monitor drop** — prevents oversized windows when dragging between monitors of different resolutions
- [`c10c8b78`](https://github.com/Lcstyle/cosmic-comp/commit/c10c8b78) — **Clamp floating window to target output in map_internal** — same clamping applied when windows are initially mapped
- [`cf3bc42f`](https://github.com/Lcstyle/cosmic-comp/commit/cf3bc42f) — **Place new windows on primary display when set** — respects the xwayland_primary output preference instead of always using the seat's active output
- [`c9d19654`](https://github.com/Lcstyle/cosmic-comp/commit/c9d19654) — **Center cursor on primary display at login** — places the initial cursor on the primary output's center rather than the first enumerated output
- [`1e9059a8`](https://github.com/Lcstyle/cosmic-comp/commit/1e9059a8) — **Deferred pointer focus for layer surfaces under stationary cursor** — when a layer surface (e.g., panel applet popup) maps under a stationary cursor, re-evaluates pointer focus in the post-render callback so the surface receives input without requiring mouse movement. Includes guards against focus changes during active grabs and stale scene data. (Experimental — under investigation for potential interaction with click delivery)
