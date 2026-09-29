# Window session restore for native COSMIC apps — design

**Date:** 2026-09-29
**Repos touched:** `cosmic-comp`, `libcosmic` (its `iced` submodule), and `pop-os/winit`
**Status:** design only. No implementation has begun and none is authorised by this document.

## 1. Purpose and scope

Make native COSMIC applications come back where they were left. After a logout, a
compositor restart, or an app relaunch, `cosmic-term`, `cosmic-edit`, `cosmic-files` and
peers should reappear on their original workspace, on their original output, at their
original size and position.

**In scope:** applications built on libcosmic, because they all share one client stack we
control. The mechanism is generic Wayland, so any third-party client that implements the
same protocol gets the behaviour for free — but no work here is done on their behalf.

**Explicitly out of scope:**

- **X11 and XWayland.** No part of this design inspects, special-cases or accommodates
  X11 clients.
- **Chromium and other third-party browsers.** No heuristic, app-id sniffing or
  per-application shim. If Chromium later implements `xdg-session-management-v1`, it will
  work through the same path as everything else with no changes here.
- **Session *contents*.** Restoring which files an editor had open, or a terminal's
  scrollback, is the application's own business and stays there. This design restores
  *window management state* only.

## 2. Ground truth: what already exists

Every claim in this section was read off this machine or out of these trees, not recalled.

| Fact | Where verified |
|---|---|
| `xdg-session-management-v1` is a real, released staging protocol | `/usr/share/wayland-protocols/staging/xdg-session-management/xdg-session-management-v1.xml`, from `wayland-protocols-devel-1.49-1.fc44` |
| smithay has **no** support for it | smithay rev `e3d461a` (the rev this fork pins) has only `session_lock` under `src/wayland/`; grep for `xdg_session` / `session_management` in `src/` returns nothing |
| The Rust `wayland-protocols` crate does **not** expose it | 0.32.13 vendors `protocols/staging/xdg-session-management/xdg-session-management-v1.xml` but declares no matching module; `src/xdg.rs` lists 20 `pub mod`s and none is `session_management`. 0.32.10 (what the lockfile pins) does not even vendor the XML |
| No Rust compositor implements it | smithay issue #781's protocol table lists the protocol with an empty status column, against e.g. `ext-session-lock-v1 \|✅\| 1`. niri has nothing |
| Mutter is the sole implementation | merged on `main`: `meta-wayland-xdg-session-manager.c/.h` (416 lines), `meta-wayland-xdg-session.c/.h` (499), `meta-wayland-xdg-session-state.c/.h` (568) = **1,483** protocol lines, on top of a pre-existing `core/meta-session-manager` + `core/meta-session-state` foundation of **869** lines persisting to `session.gvdb` |
| cosmic-comp already generates protocol bindings inline from XML | `src/wayland/protocols/drm.rs:17,21` — `wayland_scanner::generate_interfaces!` and `generate_server_code!` against `resources/protocols/wayland-drm.xml`. `resources/protocols/` currently holds exactly that one file |
| cosmic-comp already persists per-output, per-workspace records | `pinned_workspaces` key, `cosmic-comp-config/src/lib.rs:80`; `PinnedWorkspace { output: OutputMatch, tiling_enabled, id: Option<String>, name: Option<String> }` at `cosmic-comp-config/src/workspace.rs:62`; written at `src/shell/mod.rs:1505-1514`, read back at `src/shell/workspace.rs:419` |
| Output identity matching already exists and already handles duplicate monitors | `output_match_for_output()` at `src/shell/workspace.rs:84` and `output_matches(&OutputMatch, &Output, disambiguate: bool)` at `:93`. `OutputMatch` is `{ name, edid: Option<EdidProduct> }` and the live store on this host records full EDID (manufacturer, product, serial, week, year) |
| Workspaces already have stable persistent string IDs | live `pinned_workspaces` RON on this host contains `id: Some("f7fe47")`, `id: Some("1f7c6fa")` |
| The maintainer's stated blocker was upstream protocol support | Drakulix, cosmic-comp#2774, 2024-05-14: "Not every application just has a single window and we don't have the necessary information to do this currently. This needs upstream support first." That protocol now exists |

Two consequences worth stating plainly. First, **no protocol implementation in cosmic-comp
persists anything to disk today** — the session store is genuinely new machinery, not a
variation on an existing protocol module. Second, **the pieces that would otherwise be the
hard part are already built**: durable output identity, stable workspace IDs, and a
config-backed store with a calloop watch source.

## 3. The constraint that shapes everything: winit commits too early

This is the single most important finding, and it contradicts the earlier working
assumption that the client half could live entirely in the `iced` fork.

The protocol is explicit about ordering:

> `restore_toplevel` … must be called prior to the first commit on the associated
> wl_surface after creating the toplevel, otherwise an `already_mapped` error is raised.

And about the acknowledgement:

> The `restored` event is emitted prior to the first `xdg_toplevel.configure` for the
> toplevel.

Now trace how a libcosmic window is actually born. The `iced` fork does **not** create the
`xdg_surface` or `xdg_toplevel`. It adopts winit's, re-wrapping raw pointers into its own
proxies:

```rust
// iced/winit/src/platform_specific/wayland/event_loop/state.rs:369,384
pub fn xdg_surface(&self, conn: &Connection) -> XdgSurface {
    let window_handle = self.window.xdg_surface_handle().unwrap();
    // … ObjectId::from_ptr → XdgSurface::from_id(conn, id)
}
pub fn xdg_toplevel(&self, conn: &Connection) -> XdgToplevel { /* same shape */ }
```

And winit, inside `Window::new()`, does this (`winit-wayland/src/window/mod.rs`):

```rust
// line 177
if let (Some(xdg_activation), Some(token)) = (xdg_activation.as_ref(), activation_token) {
    xdg_activation.activate(token.into_raw(), &surface);
}

// XXX Do initial commit.
window.commit();                                   // line 182
…
event_queue.roundtrip(&mut state)?;                // line 203
// XXX Wait for the initial configure to arrive.
while !window_state.lock().unwrap().is_configured() {
    event_queue.blocking_dispatch(&mut state)?;    // line 207
}
```

By the time `Window::new()` returns — the first moment `iced` has any handle at all — the
surface has been committed **and** winit has blocked until the initial configure arrived.
Both protocol deadlines are already past.

**Therefore a client-side implementation confined to the `iced` fork is not possible.**
Calling `restore_toplevel` from there would raise `already_mapped` and kill the client
connection. Support must be threaded through winit, which makes this a **four-repo**
change rather than three.

That sounds worse than it is, because winit already has the exact pattern we need.
`activation_token` is a client-supplied token, carried as a plain field on the
Wayland-specific attributes struct, destructured at window creation, and applied to the
surface **on the line immediately before the initial commit**:

```rust
// winit-wayland/src/lib.rs:136
pub struct WindowAttributesWayland {
    pub(crate) name: Option<ApplicationName>,
    pub(crate) activation_token: Option<ActivationToken>,
    pub(crate) prefer_csd: bool,
}
```

```rust
// winit-wayland/src/window/mod.rs:110
let WindowAttributesWayland { name: app_name, activation_token, prefer_csd } = *attributes
    .platform.take().and_then(|p| p.cast::<WindowAttributesWayland>().ok()).unwrap_or_default();
```

A session field follows that path exactly: same struct, same destructure, applied at the
same point. winit also already binds `xdg_activation` itself, so winit binding
`xdg_session_manager_v1` itself is precedented rather than novel.

Also note `winit` here is already `pop-os/winit` (rev `9567503`, version `0.31.0-beta.2`),
not upstream winit — so this is a fork of a fork we are already consuming, not a new
upstream dependency to fight.

## 4. Architecture: four layers

```
cosmic-term / cosmic-edit / cosmic-files        (no code: they inherit it)
        │  opt in via one libcosmic setting; persist one token string
        ▼
libcosmic                                       Layer 4
        │  reads/writes the session token in the app's own cosmic_config store
        ▼
iced fork  (handlers/xdg_session.rs)            Layer 3
        │  owns the xdg_session_v1 object; passes (session_id, toplevel name) into winit
        ▼
pop-os/winit  (winit-wayland)                   Layer 2
        │  binds the manager, calls restore_toplevel BEFORE the initial commit
        ▼
──────────────────── Wayland ────────────────────
        ▼
cosmic-comp  (protocols/xdg_session.rs + store)  Layer 1
```

Layers 1 and 2 are load-bearing and ordering-critical. Layers 3 and 4 are plumbing.

The asymmetry is deliberate: **winit owns the request, iced owns the object.** winit must
issue `restore_toplevel` because only winit is inside the pre-commit window. iced holds
the `xdg_session_v1` because only iced survives across window creations and can add,
rename and remove toplevels over the app's lifetime.

## 5. Protocol bindings

Both sides need locally generated bindings, because the `wayland-protocols` crate vendors
the XML without wiring up a module (§2). This is a single consistent approach rather than
two:

- **cosmic-comp:** copy the XML to `resources/protocols/xdg-session-management-v1.xml`
  and generate server code inline, following `src/wayland/protocols/drm.rs:10-22`
  verbatim — a `generated` module wrapping `generate_interfaces!` and
  `generate_server_code!`, with a narrow `pub use`.
- **winit / iced:** the same, with `generate_client_code!`.

Copying the XML into the repo rather than reading it from `/usr/share` is correct and
matches existing practice: the build must not depend on a host package, and a staging
protocol can change under us. The file is pinned, reviewable, and diffable against a
wayland-protocols bump.

Interfaces to generate, all version 1: `xdg_session_manager_v1`, `xdg_session_v1`,
`xdg_toplevel_session_v1`.

## 6. Server, part 1: the protocol module

New file `src/wayland/protocols/xdg_session.rs`, registered in
`src/wayland/protocols/mod.rs`. Modelled structurally on `toplevel_info.rs` (724 lines),
which is the closest existing analogue: a global, per-client state, a handle type per
tracked object, and a trait the compositor implements.

```rust
pub struct XdgSessionState {
    global: GlobalId,
    sessions: HashMap<String, SessionEntry>,   // session_id → live + stored state
    dirty: bool,                               // set on any mutation; drives debounced save
}

pub struct SessionEntry {
    /// The client currently holding this session, if any. `None` after the holder
    /// disconnects; the stored state outlives the resource.
    holder: Option<Client>,
    resource: Option<XdgSessionV1>,
    toplevels: HashMap<String, ToplevelRecord>,
}
```

Constructed and stored exactly like its peers — `XdgSessionState::new::<State, _>(dh,
client_not_sandboxed)` alongside `toplevel_info_state` and `workspace_state` on `Common`
(`src/state.rs:315,319`, constructed at `:753,765`). The `client_not_sandboxed` filter is
reused unchanged, which also settles the security question in §13.

Request handling, and the one subtlety in each:

| Request | Behaviour |
|---|---|
| `get_session(id, reason, session_id)` | `None` or unknown id → mint a new id and emit `created`. Known id held by the *same* client → `in_use` error. Known id held by *another* client → take it over, emit `replaced` on the old resource and make it inert, per spec. Known id, no holder → emit `restored`. Invalid `reason` → `invalid_reason` |
| `add_toplevel(id, toplevel, name)` | Registers a name with empty state. Duplicate name in the session → `name_in_use`; same toplevel added twice → `already_added`. **Must not** emit `restored` |
| `restore_toplevel(id, toplevel, name)` | Unknown name → behaves as `add_toplevel`, no `restored` event. Known name → stash the stored record against the pending window and arm the `restored` event (§8). Surface already committed → `already_mapped` |
| `remove_toplevel(name)` | Drops the record and makes the handle inert |
| `xdg_toplevel_session_v1.rename(name)` | Re-keys the record, preserving state. Collision → `name_in_use` |
| `xdg_session_v1.destroy` | Stops tracking, **keeps** stored state |
| `xdg_session_v1.remove` | Deletes stored state. This is the only client-driven eviction path |

The `destroy` / `remove` distinction is the part most easily got wrong and the part most
worth a test: one is "stop updating", the other is "forget".

Session IDs are minted compositor-side, with a **128-bit CSPRNG value rendered as hex**.
They deliberately do *not* reuse `random_workspace_id()`
(`src/shell/workspace.rs:79`) despite the stylistic temptation, because that function is

```rust
let id = rand::random_range(0..(2 << 24));   // ~16.7M values
```

which is fine for a workspace id that only needs to be locally unique, and unacceptable
for a session id, which is a capability another client can guess (§13).

The `reason` enum is honoured rather than ignored, because it is the protocol's own answer
to a real question — whether a restored window should drag you to another workspace:

| `reason` | Restore |
|---|---|
| `launch` (1) | size and position only; place on the **active** workspace |
| `recover` (2) | full state including original workspace and output |
| `session_restore` (3) | full state including original workspace and output |

## 7. Server, part 2: the session store

New module in the config crate, `cosmic-comp-config/src/session.rs`, and one new key on
`CosmicCompConfig`. It reuses existing types rather than inventing parallel ones:

```rust
pub struct ToplevelRecord {
    /// Client-supplied, opaque, stable across runs. Never parsed.
    pub name: String,
    pub output: OutputMatch,            // reused from workspace.rs:56
    pub workspace_id: Option<String>,   // the existing stable workspace id
    pub geometry: Option<RectangleRecord>,
    pub maximized: bool,
    pub fullscreen: bool,
    pub sticky: bool,
    pub minimized: bool,
    pub tiled: Option<TiledRecord>,     // tile position within the workspace's tree
    pub last_seen: u64,                 // unix seconds, for eviction
}

pub struct SessionRecord {
    pub id: String,
    pub app_id: Option<String>,         // diagnostics and eviction policy only
    pub toplevels: Vec<ToplevelRecord>,
    pub last_seen: u64,
}
```

Reusing `OutputMatch` is the highest-value decision in this document. It means monitor
identity, EDID disambiguation and the duplicate-monitor case are already solved and
already battle-tested by `pinned_workspaces` on this host — `output_matches(match, output,
disambiguate)` at `src/shell/workspace.rs:93` is called as-is.

Persistence copies the `pinned_workspaces` mechanism (`src/shell/mod.rs:1505-1514`):
serialise, `config.set("sessions", …)`, log on failure, never propagate. Writes are
debounced on a calloop timer rather than issued per state change, because unlike
workspace pinning this fires on every window move and resize. A dirty flag plus a 5-second
coalescing timer, flushed on clean shutdown.

`tiled` is listed here but is the first thing to cut (§16). Restoring a position in a
tiling tree is a different and much harder problem than restoring a floating rectangle,
and the design is complete and useful without it.

## 8. Server, part 3: restoring at map time

This is where the design earns its keep, and it turns out cosmic-comp is already shaped
for it. `PendingWindow` exists precisely to carry pre-map intent:

```rust
// src/shell/mod.rs:261
pub struct PendingWindow {
    pub surface: CosmicSurface,
    pub seat: Seat<State>,
    pub fullscreen: Option<Output>,
    pub minimized: bool,
    pub maximized: bool,
    pub sticky: bool,
}
```

Adding `pub session: Option<SessionRestore>` is structurally identical to the four intent
fields already there. Three hooks, in protocol order:

**Hook 1 — arm the restore.** `new_toplevel` (`handlers/xdg_shell/mod.rs:48`) fires on
`get_toplevel` and pushes the `PendingWindow`. `restore_toplevel` necessarily arrives
after that and before the first commit, so its handler finds the pending entry by surface
and populates `session`. The ordering the protocol demands is the ordering smithay already
gives us; no new sequencing machinery is required.

**Hook 2 — put the restored size in the initial configure, and emit `restored` before it.**
`send_initial_configure_and_map` (`handlers/compositor.rs:384`) already derives a
pre-configure size from pending intent:

```rust
let initial_size = if let Some(output) = pending.fullscreen.as_ref() {
    Some(output.geometry().size.as_logical())
} else if pending.maximized {
    let active_output = shell.seats.last_active().active_output();
    let zone = layer_map_for_output(&active_output).non_exclusive_zone();
    Some(zone.size)
} else {
    None
};
```

A restored geometry is one more `else if` branch in that expression. The `restored` event
is emitted immediately before `toplevel_ensure_initial_configure`, which is what satisfies
"prior to the first `xdg_toplevel.configure`". Getting these two in the wrong order is the
most likely correctness bug in the whole feature, and it is invisible without a conformance
test, so §15 tests it directly.

**Hook 3 — place the window.** `map_window` (`src/shell/mod.rs:2873`) already destructures
`PendingWindow`, so `session` arrives where placement decisions are made. Resolve the
output via `output_matches`, resolve the workspace by stored id, apply geometry and flags.

**This hook is the main risk.** `map_window` is where the fork's own clamp-to-output and
primary-display placement commits live, and a restore that fights them produces windows
half off-screen or on the wrong monitor. Two rules keep it honest:

1. **Restore proposes, existing placement disposes.** The restored rectangle is fed in as
   a *preferred* geometry and still passes through the fork's clamping. A restore must
   never be able to place a window somewhere the compositor would otherwise refuse to.
2. **Missing target means fall back, never fail.** Output gone, workspace deleted,
   geometry off every current output → drop that part of the record and place normally.
   The protocol explicitly permits this: *"Clients must account for missing sessions and
   partial session restoration."*

## 9. Client, part 1: the winit patch

Smallest of the four changes, and the one that unblocks the rest. Two files in
`pop-os/winit`'s `winit-wayland` crate, following `activation_token` step for step.

In `src/lib.rs`, one field and one builder method on `WindowAttributesWayland`:

```rust
pub struct WindowAttributesWayland {
    pub(crate) name: Option<ApplicationName>,
    pub(crate) activation_token: Option<ActivationToken>,
    pub(crate) prefer_csd: bool,
    pub(crate) session: Option<SessionRestore>,   // new
}

pub struct SessionRestore {
    /// `None` starts a new session; the id then arrives via the `created` event.
    pub session_id: Option<String>,
    /// Stable, client-chosen identity for this window within the session.
    pub toplevel_name: String,
    pub reason: SessionReason,
}
```

In `src/window/mod.rs`, destructure it at line 110 with its siblings, and apply it in the
pre-commit slot at line 177-182 — beside `xdg_activation.activate`, before
`window.commit()`.

winit binds `xdg_session_manager_v1` itself, mirroring how it already binds
`xdg_activation`, and caches one `xdg_session_v1` per session id so multiple windows share
a session. The `created` event and the per-toplevel `restored` event surface to the
embedder; `created` matters because that id is what the app must persist.

One real complication to name rather than gloss: winit blocks in
`event_queue.blocking_dispatch` waiting for the initial configure (line 207), and the
`restored` event arrives *inside* that loop. The dispatch handler must therefore record the
event into window state rather than assume an embedder is listening yet.

## 10. Client, part 2: iced and libcosmic

**iced fork.** New `handlers/xdg_session.rs`, registered in
`handlers/mod.rs`. `ext_background_effect.rs` (115 lines) is the template and it is a
close one: a struct holding the bound manager, `globals.bind(queue_handle, 1..=1,
GlobalData)?`, a `Dispatch` impl per interface, and a `delegate_dispatch!` per interface.
Sibling handlers run 80–165 lines, so this one should land in that band.

Its job: own the `xdg_session_v1` for the app's lifetime, hand `(session_id,
toplevel_name, reason)` to winit at each window creation, surface `created` / `restored` /
`replaced` as iced events, and call `remove_toplevel` when a window closes for good. That
last one matters — without it the store accretes records for windows the user deliberately
closed.

**libcosmic.** One opt-in on the application settings struct, plus token persistence:

```rust
Settings::default().session_restore(true)
```

When enabled, libcosmic reads a `session_id` from the app's own `cosmic_config` store on
startup, passes it down, and writes back whatever id the `created` event delivers. Every
COSMIC app already has such a store — `com.system76.CosmicTerm`,
`com.system76.CosmicEdit`, `com.system76.CosmicFiles` all exist on this host — so no new
persistence mechanism is needed.

Toplevel naming is libcosmic's responsibility and needs to be *stable across runs*, which
rules out the obvious choice. `window::Id` is a per-run counter; using it would make
window 1 of this run inherit window 1 of the last run's geometry regardless of which window
it actually is. The name must derive from something the app knows about the window's
identity. Default: a monotonic per-session window index, which is correct for the
single-window case and predictable for the multi-window case; with an app-facing override
so an app that has a better answer — a terminal that knows its working directory, an editor
that knows its file — can supply it. **This is the one place where the four apps might each
want a line of their own code**, and it is optional for all of them.

## 11. What gets restored

| State | Restored | Source |
|---|---|---|
| Size | yes | `geometry`, applied via the initial configure |
| Position | yes, subject to clamping | `geometry` |
| Output | yes | `OutputMatch` + `output_matches` |
| Workspace | yes, for `recover` and `session_restore` | `workspace_id` |
| Maximized / fullscreen | yes | existing `PendingWindow` fields |
| Sticky / minimized | yes | existing `PendingWindow` fields |
| Tiling position | deferred | see §16 |
| Stacking order | no | needs cross-toplevel ordering; not attempted |
| Window contents | no | out of scope by §1 |

## 12. Eviction, limits, policy

The protocol hands these to the compositor: *"Policies such as cache eviction are declared
an implementation detail of the compositor."* Deliberate, conservative choices:

- **Age.** Drop sessions untouched for 30 days.
- **Count.** Cap total sessions at 64, evicting least-recently-seen first.
- **Per-session toplevels.** Cap at 32. Beyond that, refuse new names rather than evict,
  so a leaking client degrades instead of destroying a well-behaved session's state.
- **Client-driven.** `xdg_session_v1.remove` deletes immediately, as spec'd.

These bound the store to a few hundred KB — the same order as the 2 KB
`pinned_workspaces` file times a realistic session count.

## 13. Security

The existing `client_not_sandboxed` filter already used for `toplevel_info_state` and
`workspace_state` (`src/state.rs:753,765`) is reused unchanged, so sandboxed clients cannot
bind the global. This matters more than for most protocols: a session id is a capability.
Any client that can guess or obtain another client's session id can, per spec, take it over
and be told the geometry and workspace of another application's windows. Mitigations:

- Mint ids with enough entropy that guessing is impractical: 128 bits from a CSPRNG.
  **The existing `random_workspace_id()` must not be reused.** It draws from `0..(2 << 24)`
  — roughly 16.7 million values — which an attacking client can exhaust over a local socket
  in a trivial amount of time. That would turn "guess a session id" into "read any
  application's window layout, and take over its session". This was checked against the
  source rather than assumed.
- Never expose a session id to a client that did not create it or already hold it.
- Do not store window titles. Geometry is far less sensitive than content.

## 14. Failure modes

| Condition | Response |
|---|---|
| Client calls `restore_toplevel` after first commit | `already_mapped` protocol error — the client's bug, per spec |
| Duplicate toplevel name | `name_in_use` |
| Same toplevel added twice | `already_added` |
| Bad `reason` value | `invalid_reason` |
| Non-UTF-8 or oversized id/name | `invalid_session_id` / `invalid_name` |
| Unknown session id | Treated as `None`: new session, `created` emitted. Explicitly spec'd, not an error |
| Stored output no longer present | Fall back to active output, keep size |
| Stored workspace deleted | Fall back to active workspace |
| Restored geometry entirely off-screen | Discard position, keep size, place normally |
| Config store unreadable or corrupt | Start with an empty store, log, continue. Never block startup |
| Two clients race for one session id | Second wins; first gets `replaced` and goes inert |

The through-line: a protocol error only for a client contract violation. Everything
environmental degrades to normal window placement.

## 15. Testing

- **Store round-trip.** Unit tests on serialise/deserialise, including a record whose
  output is absent and one whose workspace id is unknown.
- **Eviction.** Age and count limits, and that `remove` deletes while `destroy` preserves.
  This pair is the easiest thing in the design to invert.
- **Ordering conformance.** A small standalone Wayland test client — not a COSMIC app —
  that asserts `xdg_toplevel_session_v1.restored` arrives **before** the first
  `xdg_toplevel.configure`, and that the configure carries the restored size. This is the
  highest-value test here, because it pins the one invariant that is silent when broken and
  it does not depend on the winit patch existing.
- **Protocol errors.** Drive each row of §14's top half and assert the right error.
- **Manual, per app.** `cosmic-term`, `cosmic-edit`, `cosmic-files`: place on workspace 3
  of the secondary output, restart the compositor, confirm the window returns. Repeat with
  the second monitor unplugged to exercise fallback. This host's two same-model DP-1
  monitors make it a genuinely good EDID-disambiguation test rig.
- **Regression.** Confirm a client that never binds the global is completely unaffected,
  and that `pinned_workspaces` still round-trips.

## 16. Effort

Sizing is anchored on measured neighbours: cosmic-comp protocol modules run 239
(`a11y.rs`), 302 (`toplevel_management.rs`), 483 (`overlap_notify.rs`), 724
(`toplevel_info.rs`); their handler shims 55-67; client handlers 80-165. Mutter spent 1,483
lines on the protocol plus 869 on a session foundation we largely already have.

| # | Layer | Lines | Confidence |
|---|---|---|---|
| 1 | winit: attributes field + pre-commit call + manager bind | 150-250 | high — `activation_token` is a line-for-line precedent |
| 2 | cosmic-comp: XML + generated bindings | 30-40 | high — `drm.rs` is copy-shaped |
| 3 | cosmic-comp: protocol module + handler shim | 450-650 | medium — sized against `toplevel_info.rs` |
| 4 | cosmic-comp: config types + debounced persistence | 150-250 | high — `pinned_workspaces` is the template |
| 5 | cosmic-comp: `PendingWindow` + configure + `map_window` | 100-200 | **low — the risk sits here** |
| 6 | iced: client handler | 120-200 | high — five siblings to copy from |
| 7 | libcosmic: opt-in, token persistence, naming | 80-150 | medium — naming is a design choice, not a transcription |
| 8 | Tests incl. the conformance client | 200-300 | medium |
| | **Total** | **1,280-2,040** | |

**Nine to fourteen working days**, and the honest reading of that range is that the spread
is dominated by items 5 and 7, not by volume. Item 5 is 100-200 lines that interact with
the fork's most-modified placement code.

This is a revision upward from the 900-1,450 lines and 6-9 days estimated before the winit
constraint was found. The earlier number assumed three repos and no pre-commit problem.

**Sequencing.** Order matters, because most of the value lands before most of the risk:

1. Items 2, 3, 4 — the server, standalone. Testable end-to-end with the §15 conformance
   client and **no client-side work at all**. This is the natural stopping point if the
   feature is ever paused: a complete, tested, spec-conformant server implementation with
   zero user-visible change and zero regression risk.
2. Item 5 — restore at map time. First point at which anything can break for windows that
   are not using the feature. Gate on item 1 being green.
3. Item 1 — the winit patch. First point at which a real app can restore.
4. Items 6, 7 — iced and libcosmic. First user-visible behaviour.
5. Item 8 throughout, not at the end.

**Cut lines, in order.** `tiled` (§7) first; workspace restore second, leaving
size/position/output, which is most of the perceived benefit; the `reason` distinction
third, treating everything as `session_restore`.

## 17. Open questions

Three of these are genuinely undecided and should be settled before any implementation,
not during. The fourth is recorded as resolved because getting it wrong would have been a
security bug, and the first draft of this design did get it wrong:

1. **Toplevel naming for multi-window apps.** §10 proposes a per-session index with an
   app-facing override. A terminal with six tabs across two windows is the case that will
   expose whether that is good enough. Worth prototyping against `cosmic-term`
   specifically before committing the libcosmic API, because the API is the hard part to
   change later.
2. ~~**Session-id entropy.**~~ **Resolved while writing this document.**
   `random_workspace_id()` is a 24-bit draw and is unsuitable; session ids get their own
   128-bit CSPRNG generator. See §6 and §13. Recorded here because the first draft of this
   design proposed reusing it, and that would have been a security bug.
3. **Does the libcosmic opt-in default on or off?** Off is safer and makes the four apps
   explicit opt-ins. On is the behaviour actually wanted and avoids four follow-up commits.
   Leaning off for the first landing, on once it has run for a while.
4. **Upstreamability of the winit patch.** The patch is small and idiomatic enough to
   offer to `pop-os/winit`. If accepted it stops being fork maintenance. Not a blocker
   either way, but worth knowing before styling the patch.

## 18. Maintenance cost

This lands in four repos that are already rebased together every epoch, and it adds
conflict surface in the two worst places: `map_window` and `send_initial_configure_and_map`
in cosmic-comp, both of which the fork already patches and upstream actively changes. The
epoch-1.9.0 campaign is the reference point for what that costs.

Two things reduce it. The protocol module is a **new file** and new files do not conflict —
that is 450-650 of the lines, conflict-free by construction. And the same is true of the
iced handler and the config module. The genuinely exposed surface is item 5's 100-200
lines, plus one field on `PendingWindow` and one field on `WindowAttributesWayland`.

The counter-consideration worth stating: if upstream cosmic-comp implements this protocol
later — and the maintainer's objection in §2 was specifically that the protocol did not
exist, which is no longer true — a fork implementation becomes a large semantic conflict
against upstream's own. That argues for keeping the module structurally close to how
upstream would plausibly write it, which is why §6 follows `toplevel_info.rs` rather than
inventing a shape.
