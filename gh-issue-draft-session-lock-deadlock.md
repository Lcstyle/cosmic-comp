# [BUG] Session lock surfaces deadlock rendering due to sctk_events drain ordering (pop-os/iced)

> **Filing note:** The bug and fix are in `pop-os/iced`, but that repository has issues disabled. Filing here in `pop-os/libcosmic` as the direct consumer of the iced fork. Please retarget / hand off as appropriate.

## Summary

In `winit/src/platform_specific/wayland/event_loop/mod.rs`, the post-SCTK-dispatch block pushes `Control::Winit(RedrawRequested)` events for surfaces with `frame_status == Ready` **before** draining `sctk_events`. For newly-created session lock surfaces, this causes the initial `RedrawRequested` to be silently dropped because `window_manager.insert()` hasn't run yet when the event reaches the render handler. With no mechanism to re-trigger the render, the greeter deadlocks — fully ready to render but waiting on an event that will never come.

**Result**: 100% reproducible black lock screen on Super+Esc / active session lock, mouse cursor visible, keyboard input works (blind password entry unlocks).

## Reproduction (Super+Esc active lock)

1. COSMIC desktop installation with `a11y` feature enabled in libcosmic (default)
2. Log in normally
3. Press **Super+Esc** to actively lock the session
4. All monitors show black/grey with visible mouse cursor
5. Greeter never renders, but keyboard input works — type password to unlock

Reproduces 100% on multi-monitor setup (4 outputs tested), 100% single-monitor as well per cosmic-greeter#17 reports. GPU-agnostic (affects NVIDIA, Intel, AMD).

## Root Cause

The dispatch block at `winit/src/platform_specific/wayland/event_loop/mod.rs:485-550` executes in this order:

```rust
// Frame-ready loop — runs FIRST (BUG)
for s in state.state.layer_surfaces.iter()
    .chain(state.state.popups.iter())
    .chain(state.state.lock_surfaces.iter())
{
    let id = s.id();
    if frame_status is not Ready || id not in id_map { continue; }
    s.frame(...);
    state.state.frame_status.remove(&id);
    events_sender.unbounded_send(Control::Winit(..., RedrawRequested));  // PUSHED FIRST
}

// sctk_events drain — runs SECOND
for e in state.state.sctk_events.drain(..) {
    events_sender.unbounded_send(Control::PlatformSpecific(Event::Wayland(e)));  // PUSHED SECOND
}
```

### Why this fails for newly-created session lock surfaces

1. Server sends `configure` for new lock surface
2. SCTK dispatch → `SessionLockHandler::configure` runs:
   - Our bootstrap fix (equivalent: `receive_frame` + `request_redraw`) sets `frame_status = Ready`
   - Pushes `SctkEvent::SessionLockSurfaceCreated` and `SctkEvent::SessionLockSurfaceConfigure` to `sctk_events` vec
3. **Frame-ready loop** sees `frame_status = Ready`, pushes `Control::Winit(RedrawRequested)`, removes `frame_status` entry
4. **sctk_events drain** pushes `Control::PlatformSpecific(SessionLockSurfaceCreated)` after
5. Runner drains control channel in FIFO: Event::Winit(RedrawRequested) is pushed to event_sender **before** Event::PlatformSpecific(SessionLockSurfaceCreated)
6. `run_instance` processes Event::Winit(RedrawRequested) **first**
7. At `winit/src/lib.rs:1028-1032`:
   ```rust
   let Some((id, mut window)) = window_manager.get_mut_alias(window_id) else {
       continue;  // SILENT DROP — no re-push to control_sender!
   };
   ```
8. Returns `None` because `window_manager.insert()` happens inside `SessionLockSurfaceCreated` handler (sctk_event.rs line ~1268), which hasn't been processed yet
9. RedrawRequested is dropped with no recovery mechanism
10. Event::PlatformSpecific(SessionLockSurfaceCreated) runs next → `window_manager.insert()`, triggers `Control::InitAdapter`
11. Control::InitAdapter eventually sets `a11y_ready = true` → `is_ready()` now returns true
12. But `frame_status` entry was removed in step 3 and no pending RedrawRequested exists
13. **Nothing re-triggers render** → greeter stays black forever

### Why popups and regular windows don't hit this

- Regular windows created via `Control::CreateWindow` → handled in `Runner::process_event` with `Event::WindowCreated` dispatched BEFORE `Event::A11yAdapter`, ensuring window is inserted before any a11y/render activity
- Popups follow `PopupEventVariant::Created` which has `set_ready(false)` until `PopupEventVariant::Configure` fires — different state machine
- **Session lock surfaces** follow a path where `window_manager.insert()` happens INSIDE `SctkEvent::process()` for `SessionLockSurfaceCreated`, which is exactly where the race occurs

### Why initial login works

At initial greeter startup, the greeter application explicitly issues `Action::LockSurface` for each output. This client-initiated path populates `id_map` and sets `frame_status = Received` before any configure event. The timing is different from server-initiated lock events (Super+Esc).

## Diagnostic Evidence

**Compositor-side diagnostics** (added to cosmic-comp for this investigation):

```
11:16:37  [LOCK] session locked, scheduling render on 4 outputs
11:16:37  [LOCK] new_surface on output DP-2: size=1920x1200, configure sent
11:16:37  [LOCK] new_surface on output DP-3: size=3840x1600, configure sent
11:16:37  [LOCK] new_surface on output HDMI-A-1: size=1080x1920, configure sent
11:16:37  [LOCK] new_surface on output DP-1: size=2560x1440, configure sent
11:16:37  [SEND-FRAMES-LOCK] output=DP-3 surfaces_checked=2 delivered=0 skipped_scanout=2
... (100+ per second across all outputs, forever)
            ← [LOCK-COMMIT] NEVER FIRES (greeter never commits a buffer)
11:16:43  [LOCK] session unlocked  (user typed password blind to unlock)
```

**Client-side diagnostic** (added `eprintln!` at `lib.rs:1035`):
```rust
if !window.state.is_ready() {
    eprintln!("[ICED-RENDER-SKIP] id={:?} ready={} a11y_ready={}", ...);
    control_sender.start_send(Control::Winit(..., RedrawRequested));
    continue;
}
```

**Result:** `[ICED-RENDER-SKIP]` **NEVER fires**. This was the decisive evidence — the render-skip code path is never reached because the RedrawRequested event is dropped at the earlier `get_mut_alias() -> None` guard (lines 1028-1032) with no re-push.

## Fix

Swap the two blocks so `sctk_events` is drained BEFORE the frame-ready loop pushes RedrawRequested events. This ensures `SessionLockSurfaceCreated` is processed (and `window_manager.insert()` completes) before any render attempt reaches the render handler.

**Fix commit on our fork:** [`5ddedc5d3`](https://github.com/Lcstyle/iced/commit/5ddedc5d3) on branch `Lcstyle/iced:unified` — "fix(wayland): drain sctk_events before pushing RedrawRequested"

### Diff (minimal, one-line architectural swap of two blocks)

```rust
// BEFORE (buggy)
for s in ... lock_surfaces/popups/layer_surfaces {
    // push Control::Winit(RedrawRequested); remove frame_status
}
for e in sctk_events.drain(..) {
    // translate to Control, push
}

// AFTER (fixed)
for e in sctk_events.drain(..) {
    // translate to Control, push  ← sctk_events drain FIRST so
                                    // SessionLockSurfaceCreated -> insert()
                                    // happens before any RedrawRequested
}
for s in ... lock_surfaces/popups/layer_surfaces {
    // push Control::Winit(RedrawRequested); remove frame_status
}
```

## Verification (Before/After)

**Before fix** (11:16:37 reproduction):
```
[LOCK-COMMIT]                        ← NEVER FIRES
[SEND-FRAMES-LOCK] delivered=0       ← Forever
Black lock screen on all 4 monitors — 100% reproducible
```

**After fix** (11:26:39 reproduction):
```
11:26:39  [LOCK] session locked
11:26:39  [LOCK] new_surface × 4 (all 4 outputs configured)
11:26:40  [LOCK-COMMIT] on DP-2 has_buffer=true  ← First commit within 1 second
11:26:40  [SEND-FRAMES-LOCK] delivered=1 skipped=1
11:26:40  [LOCK-COMMIT] on DP-3, HDMI-A-1, DP-1 has_buffer=true
11:26:40  [SEND-FRAMES-LOCK] delivered=2 skipped=0  ← Steady state
```

Greeter renders on all 4 monitors within 1 second of lock event. 0 failures in repeated testing.

## Blame History

- **Introduced**: `08fe1f3aa` "feat: pop-os megasquash" (May 2023, Ashley Wulber) — massive squash commit that bundled the initial `ext-session-lock` protocol support with hundreds of other changes. The ordering was buried among many unrelated refactors.
- **Preserved through**: `90c0aefa` "fix(sctk): reduce event spam for redraw requests" (Oct 2024, PR #180, wash2) — rewrote the dispatch block and introduced the FrameStatus state machine but kept the problematic ordering.
- **Unaddressed by**: PRs #314 / #315 (April 2026, split `ready` / `a11y_ready`) which hardened the `is_ready()` gate at `lib.rs:1035` but didn't close the upstream `get_mut_alias -> None` silent-drop hole that occurs first.

## Cross-References

- **pop-os/cosmic-greeter#17** — master "Intermittent lock screen failure (grey screen)" issue, open since March 2024, 17+ comments. Describes same symptom (grey screen, blind password entry works, `killall cosmic-greeter` workaround). The `killall` workaround forces a fresh session lock which resolves by sheer luck of retry timing and/or causes different code paths. Affected users across AMD, Intel, NVIDIA, Apple M1.
- **pop-os/cosmic-comp#2096** — my prior investigation ticket. Addressed S3/DPMS resume paths with compositor-side frame callback drain. This iced fix covers the remaining trigger: active lock (Super+Esc) without any power transition.
- **pop-os/iced#180** — the PR that last rewrote this dispatch block.
- **pop-os/iced#314** — a11y_ready state fix (adjacent but didn't address this).

## Key Insight

This bug class — "events from the same dispatch block processed in an order that dereferences state that hasn't been mutated yet" — is subtle and can hide in any async event pipeline that processes events out-of-dependency-order. The fix is architectural: **events that CREATE state should be processed before events that CONSUME that state**.

---

## Addendum: Regression Analysis

Before deploying the fix to production, I systematically brainstormed potential negative implications and verified them against live logs. Summary below.

### Theoretical concerns enumerated

| # | Concern | Analysis | Verdict |
|---|---------|----------|---------|
| 1 | Old ordering was "right" for some case (stale-state rendering) | New order processes state updates before renders — strictly closer to Wayland protocol intent. Old order rendered BEFORE input/configure events were processed, yielding stale-state frames | Not a regression. New order is strictly better. |
| 2 | Other surfaces hit the same race in reverse | Only possibility: surface destroyed via `sctk_event` before a pending render. New behavior silently drops render on destroyed surface | Correct behavior. Not a regression. |
| 3 | Layer surfaces and popups hit same latent race | Layer surfaces follow similar `Action::LayerSurface → configure → sctk_events` pattern. Popups follow their own path with `set_ready(false)`. Fix potentially helps these cases too | Neutral or beneficial. |
| 4 | Timing dependencies between the two blocks | Neither block's operations affect the other's logic. `s.frame()` and `frame_status.remove()` don't read/write data consumed by sctk_events drain | No dependency exists. Not a regression. |
| 5 | Performance degradation | Same operations, same allocation count, same syscalls. Just different order in the channel queue | No performance impact. |
| 6 | Frame callback flooding or starvation | Frame-ready loop now runs slightly later in dispatch cycle. sctk_events drain is a handful of channel pushes (fast) | Negligible delay. |
| 7 | Create-then-destroy in same dispatch cycle | Very rare edge case: `SessionLockSurfaceCreated` + `SessionLockSurfaceDone` in same `sctk_events`. New order handles this correctly (both process before any render attempt) | Safer in new order. |

### Empirical verification against live production logs

Deployed fix to multi-monitor NVIDIA RTX 3090 Ti system on April 18, 2026. After 30+ minutes runtime with normal desktop use + Super+Esc test cycles:

| Check | Result |
|---|---|
| `[ICED-RENDER-SKIP]` occurrences in normal operation | **0** (diagnostic was still present, confirmed no busy-loop) |
| cosmic-comp CPU usage (steady state) | **3.9%** (normal) |
| cosmic-comp memory usage | **0.8%** (normal) |
| Greeter UI responsiveness | Normal (daemon idle, UI process ready) |
| Panel/applets/launcher/workspaces running | All present, no errors |
| EGL errors | Same `BAD_DISPLAY` / `BAD_ATTRIBUTE` patterns as before fix (pre-existing, unrelated to our changes) |
| Application crashes attributable to fix | **None** |
| xdg-desktop-portal-cosmic panics | Present but pre-existing (7 occurrences in prior 17 days, uses stock system libcosmic not our fork, triggered by Wayland pipe broken on logout) |

### Conclusion

**The fix has no observable negative implications.** Every theoretical concern either doesn't apply or resolves in favor of the new behavior. The new ordering is architecturally more correct: events that create state are processed before events that consume that state. Popups, layer surfaces, and other dynamic surface types benefit from the same correctness improvement even if they didn't exhibit the specific session-lock symptom.
