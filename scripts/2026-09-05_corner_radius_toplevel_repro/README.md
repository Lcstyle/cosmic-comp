# corner_radius toplevel `radius_too_large` reproducer

Reproduces the storm that wedged cosmic-panel on **2026-09-05**: 20,029
`Protocol error 1 on object cosmic_corner_radius_toplevel_v1` per minute, the panel left
alive at 100% CPU and never rendering again, journald at 63%.

Runs against its **own nested cosmic-comp** on its own Wayland socket. The live session is
never involved, and the fatal protocol error kills only the reproducer.

## Usage

```sh
./run.sh                                   # test the deployed /usr/local/bin/cosmic-comp
COSMIC_COMP=/path/to/some-comp ./run.sh    # test any other build
```

| exit | meaning |
|------|---------|
| 0 | **RED** — protocol error received, mechanism reproduced |
| 1 | **GREEN** — no protocol error; the theory is wrong, or that build guards the path |
| 2 | harness failure (no session, compositor would not start, …) |

## What it does

The client is a deliberately badly-behaved Wayland client, doing exactly what upstream
says a buggy client does:

1. map an `xdg_toplevel`, window geometry **400x400**
2. `set_radius(20,20,20,20)` — legal; the hook permits half the smaller dimension (200)
3. shrink window geometry to **30x30** *without re-setting the radius*
4. commit

`xdg_radius_hook` is a **pre-commit hook**, so it re-validates the still-pending radius
(20) against the new geometry (half of 30 = 15) on a commit that carried no `set_radius`
request at all, and posts a fatal `radius_too_large`.

## Verified results (2026-09-05)

| compositor | corner_radius.rs | result |
|---|---|---|
| `caf4af5c` | byte-identical to `pop-os/cosmic-comp` master | **RED** |
| `2ac2dde8` | + local guard `ae760b3b` (since reverted) | **GREEN** |

The two builds differ only in that guard, so the reproducer is sensitive to the root
cause and nothing else.

It also exercises the diagnostic added in `e45ec110`, which is the reason that commit
exists — the journal only ever attributes these errors to `cosmic-session`, the shared
stderr every session child inherits:

```
WARN cosmic_comp::wayland::protocols::corner_radius: corner_radius: killing toplevel
with radius_too_large - client did not update its radius when acking a smaller configure
  app_id=Some("corner-radius-toplevel-repro")
  title=Some("corner radius toplevel repro")
  geometry=Some(Rectangle { x: 0, y: 0, width: 30, height: 30 })
  corners=Some(Corners { top_left: 20, top_right: 20, bottom_right: 20, bottom_left: 20 })
```

## Upstream status — read before "fixing" this

**This is not an accepted bug.** cosmic-comp PR #2638 proposed exactly the guard we
reverted and was closed unmerged, with maintainer Drakulix ruling:

> `ack_configure` is acknowledged on commit, so in the same commit the client can submit
> a new radius. That is what acknowledging the new size brings.
> […] This is inline with other protocols and is why the atomic commit machinery exists.

So the compositor behaviour reproduced here is **intended**, and the defect belongs to
whichever client fails to update its radius atomically with the ack. libcosmic does
handle the normal path correctly (verified upstream with `WAYLAND_DEBUG`:
`set_radius(12..)` → `ack_configure` → `set_radius(0,0,0,0)`).

Do not file this against cosmic-comp. Use it to identify the real client — Drakulix
noted that **popups use `cosmic_corner_radius_toplevel_v1` too, even for layer
surfaces**, which puts panel and applet popups in frame.

## Provenance

- incident + causal ladder: `bisect-ledger.txt`, entries dated 2026-09-05
- diagnostic being exercised: `e45ec110`
- reverted local guard: `ae760b3b`, reverted by `2e008041`
- upstream discussion: pop-os/cosmic-comp PR #2638
