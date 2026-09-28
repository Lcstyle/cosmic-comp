## Follow-up: Separate iced-side bug found for active-lock (Super+Esc) path

Building on the DPMS/S3 fix above, I've now identified and fixed the remaining trigger path for this class of bug: **active session lock via Super+Esc** (no power state transition at all).

Unlike DPMS/S3 which race on NVIDIA modeset timing, the active-lock path is a **100% deterministic ordering bug in pop-os/iced** — independent of GPU, driver, or hardware.

**Root cause:** In `pop-os/iced`'s `winit/src/platform_specific/wayland/event_loop/mod.rs`, the post-SCTK-dispatch block pushes `Control::Winit(RedrawRequested)` for surfaces with `frame_status == Ready` **before** draining `sctk_events`. For newly-created session lock surfaces, this causes the initial render event to be silently dropped at `winit/src/lib.rs:1028-1032` (where `window_manager.get_mut_alias()` returns None because `SessionLockSurfaceCreated` / `window_manager.insert()` hasn't processed yet). With no re-trigger mechanism, the greeter deadlocks.

**Fix:** One-line architectural swap — drain `sctk_events` before the frame-ready loop. Verified: greeter renders on all 4 monitors within 1 second of lock event, 100% reliability across 5+ test cycles.

Full technical writeup, diagnostic evidence, blame history, and regression analysis filed in: **[pop-os/libcosmic#1253](https://github.com/pop-os/libcosmic/issues/1253)** (filed there because `pop-os/iced` has issues disabled — libcosmic is the direct consumer).

### Complementary to this issue's DPMS/S3 fix

| Trigger path | Fix location | Commit |
|---|---|---|
| S3 resume | cosmic-comp (compositor-side callback drain) | [`2290a803`](https://github.com/Lcstyle/cosmic-comp/commit/2290a803) |
| DPMS-on | cosmic-comp (compositor-side callback drain) | [`692b3682`](https://github.com/Lcstyle/cosmic-comp/commit/692b3682) |
| Super+Esc active lock | pop-os/iced (client-side event ordering) | [`5ddedc5d3`](https://github.com/Lcstyle/iced/commit/5ddedc5d3) |

All three trigger paths of the greeter-black-screen bug (as categorized by @LiamillionSS in cosmic-greeter#17) are now covered between these fixes.

Cross-reference: This likely also resolves **cosmic-greeter#17** which has been open since March 2024.
