# epoch-1.9.0 rebase — readiness assessment (2026-09-28)

Every number below was re-derived from the local trees, not taken from the prior session's summary.
Fetches are from 2026-09-27; the 1.9.0 tags are 2026-09-22/23. No refetch needed.

## 1. Gap table (prior session's figures: all confirmed)

| Repo | branch | behind 1.9.0 | fork commits to replay | dirty |
|---|---|---|---|---|
| cosmic-comp | epoch-1.7.0-parity | 47 | 30 | 1 tracked + 13 untracked |
| cosmic-applets | epoch-1.7.0-parity | 14 | 4 | clean |
| cosmic-panel | epoch-1.7.0-parity | 8 | 2 | clean |
| cosmic-files | desktop-show-on-display | 19 | 1 | clean |
| cosmic-edit | feature/integrated-enhancements-1.7.0 | 9 | 86 | 2 |
| cosmic-term | integrated-features-1.7.0 | 9 | 34 | 1 |
| cosmic-settings | rebased-clean-1.4.0 | 45 | 3 | clean |
| cosmic-session | master | 18 | 0 | 1 |
| libcosmic | unified-1.4.0-uplift | 58 behind upstream/master | 16 | 4 |

## 2. Correction to the prior analysis — cosmic-comp is NOT decoupled

The prior session concluded cosmic-comp is "fully decoupled" from the libcosmic problem because its
resolved pin is unchanged. The pin claim is true — `Cargo.lock` at both tags resolves libcosmic to
`d922ac3`. The conclusion does not follow.

`cosmic-comp/Cargo.toml` carries `[patch] libcosmic = { path = "../libcosmic" }`. It builds against
the **local fork**, not the pinned upstream rev, so it is decoupled from the upstream *bump* but
fully coupled to the local fork's state. Uplifting libcosmic rebuilds cosmic-comp too.

Who consumes what:

| Consumer | libcosmic source | upstream pin 1.7.0 → 1.9.0 |
|---|---|---|
| cosmic-comp | **local fork** `../libcosmic` | d922ac3 → d922ac3 (same) |
| cosmic-applets | **local fork** | 511384f → 03c8f93 (moved) |
| cosmic-term | **local fork** | 2a73fbc → 08a09e3 (moved) |
| cosmic-edit | **local fork** | 2a73fbc → 08a09e3 (moved) |
| cosmic-panel | upstream git | 20dfd7c → 23f5d63 (moved) |
| cosmic-files | upstream git | 2a73fbc → 08a09e3 (moved) |

Consequence: libcosmic cannot be uplifted "just for applets". The moment it moves, comp, applets,
term and edit all rebuild against it and must be revalidated together. Panel and files are the only
two genuinely independent repos, because they still track upstream git directly. (The memory note
saying "all path-patched apps use the fork" is stale — files is on upstream git now, not just panel.)

## 3. What the rebase does and does not fix

**Gets us** `7d1daab7` "fix: remove foreign toplevel handle too" — confirmed an ancestor of
epoch-1.9.0. That is the dock ghost-entry fix. Plus 46 others: 6 tablet/tool input commits, a new
`cosmic-session-lock-layer-v1` protocol, `a7d31a75` "check all connectors for primary gpu", i18n and
chores. Nothing breaking.

**Does not fix** either defect from this morning's lockout. The only two kms commits in the range are
a log-message typo and the primary-gpu connector check; the whole `src/backend/kms/` diff is 18
insertions and 9 deletions. Neither the masterless page-flip busy-loop nor the DRM-master handover
failure is addressed upstream. Both stay our own work, on top of whichever base we land on.

## 4. Blockers to clear before any rebase starts

1. **`bisect-ledger.txt` is untracked** — 1,323 lines of load-bearing evidence, including today's
   lockout analysis, sitting in a tree we are about to rebase. Commit it first.
2. **348 MB of untracked debris in cosmic-comp**: seven test binaries (`bisect-*-binary`,
   `pure-master-test-binary`, `comp-fixed-deploy-ready`, `comp-june28-base-ab-test`), plus two
   GitHub comment drafts. Move to `/root` or delete.
3. **`Cargo.lock` modified in cosmic-comp** (+53/−61) — decide whether that is intentional before it
   gets replayed.
4. **libcosmic is dirty in a way that looks like real work**, not debris: the `iced` submodule
   pointer is modified, plus three untracked sources (`cosmic-theme/src/model/density.rs`,
   `src/app/multi_window.rs`, `src/widget/list/column.rs`). These must be understood and committed or
   discarded before a 58-commit uplift, or they will be lost.
5. Smaller dirt: cosmic-edit 2, cosmic-term 1, cosmic-session 1, clipboard-manager 3.

Rollback binaries for cosmic-comp are already parked in `/root` (8 of them, including the current
`comp-1.7.0-agefix-4abffdc2`). Deployed set today: comp `4abffdc2`, applets `1a0da264`, term
`3b5d6c1b`, files `deac2713`, edit `91743df6`, panel is the wrapper script `4dcb4415`.

## 5. Two scopes

**A — cosmic-comp only.** Replay 30 fork commits onto epoch-1.9.0. No libcosmic move, so nothing
else rebuilds. Gets `7d1daab7` and 46 other fixes. One binary to validate, one rollback to hold.
Lowest risk, and it is the shape of work already planned.

**B — full stack.** libcosmic uplift first (58 commits, reconciling 16 fork commits and the 3
untracked sources), then comp + applets + term + edit rebuild and revalidate together, then panel and
files independently. cosmic-edit's 86 fork commits are the long pole. cosmic-settings (45 behind,
never made the 1.7.0 move) and cosmic-session (18 behind) can be folded in or left.

The standing ruling from the 1.7.0 campaign was "a consistently updated build, not a frankenstein
that spans versions", which argues for B. The honest counterweight is that B is a multi-day job whose
riskiest step (the libcosmic uplift) is unrelated to anything currently broken, while A is a day and
delivers the one fix that was actually asked for.

**Recommendation: A first, then B as a separate campaign.** A is a strict prefix of B — the comp
fork commits get replayed onto 1.9.0 either way, and doing it now means the libcosmic uplift later
happens against an already-current compositor rather than compounding two moves at once. It also
keeps the base stable while the two open kms defects are still being worked.

## 6. Open items this rebase must not lose

- Masterless page-flip busy-loop (no backoff; 210k journal lines in 50 s). Ours to fix.
- DRM-master/input handover failure on VT return. Ours to fix.
- The instrumentation currently in `4abffdc2` (gated `reset_buffer_ages` + resume logging) is among
  the 30 fork commits and must survive the replay, or be deliberately retired.

---

# Outcome — full-stack execution, 2026-09-28

Dependency order turned out to be three levels deep, not two: **iced fork → libcosmic → consumers**.
libcosmic at epoch-1.9.0 pins iced `0968a10f`, which our iced fork was 21 commits behind, so the
libcosmic rebase stalled on an unrelated-histories submodule conflict until iced went first.

Target chosen: **`08a09e3`**, the newest libcosmic rev any epoch-1.9.0 consumer pins (term/edit/files).
It is an ancestor of upstream master and >= every other consumer pin, so one target satisfies all of
them without taking two days of unvetted master tip.

## Done and compiling

| Repo | branch | base | fork commits | build |
|---|---|---|---|---|
| iced (submodule) | unified-1.9.0-uplift | 0968a10f | 7 (was 7) | via libcosmic |
| libcosmic | unified-1.9.0-uplift | 08a09e3 | 14 (was 15) | ✓ |
| cosmic-comp | epoch-1.9.0-parity | epoch-1.9.0 | 30 (was 31) | ✓ |
| cosmic-panel | epoch-1.9.0-parity | epoch-1.9.0 | 2 | ✓ |
| cosmic-applets | epoch-1.9.0-parity | epoch-1.9.0 | 4 | ✓ |
| cosmic-files | desktop-show-on-display-1.9.0 | epoch-1.9.0 | 1 | ✓ |
| cosmic-settings | rebased-clean-1.9.0 | epoch-1.9.0 | 3 | ✓ (was 45 behind since 1.4.0) |
| cosmic-session | master-1.9.0 | epoch-1.9.0 | 1 | ✓ (was 18 behind since March) |

Backup branches `backup-*-20260928` exist in every repo touched.

### Commits retired as upstream-absorbed
- libcosmic `42918997b` context_menu None-guard — upstream's Live-context-menu rework contains the
  identical guard plus roots/reshape tracking.
- cosmic-comp `ff993ac2` and `c77600f6` — both were literal cherry-picks of upstream `9fe22c86` /
  `86919566`, now in epoch-1.9.0. Detected automatically by matching the "cherry picked from commit"
  trailer against epoch-1.9.0 ancestry.

### Conflicts that needed judgement
- **libcosmic `segmented_button/widget.rs`** — kept upstream's generic `surface::Action<Message>` and
  our `on_empty_double_click`; kept upstream's hover redraw *and* our tooltip-delay redraw as two
  independent blocks.
- **cosmic-comp `stack/tab.rs`** — kept our `iced_core` import migration, added `touch` to it because
  upstream's new Touch event arms need it.
- **cosmic-comp `Cargo.toml`** — took epoch-1.9.0's smithay `e3d461a` + smithay-egui, kept our
  `cosmic-text` path patch.
- **cosmic-comp `focus/mod.rs` + `state.rs`** — smithay `e3d461a` changed `MotionEvent.time` from a
  millis integer to `InputTime`, so our captured-millis version could not typecheck; took upstream's
  `InputTime::now()` and deleted the dead bindings. Kept **both** upstream's `session_lock_layer_state`
  and our `pending_pointer_focus_update`. Same API drift fixed at `src/backend/mod.rs:88`.
- **cosmic-files `app.rs`** — kept our `create_desktop_surface()` refactor; it already carries
  upstream's newer surface fields including `input_zone`.

### Known cosmetic leftover
cosmic-comp still carries the `ae760b3b` / `2e008041` add-then-revert corner-radius pair. They cancel
out, so they are harmless; a filtered `rebase -i` would remove them if the history matters.

## Parked, and why — cosmic-term and cosmic-edit

Both are clean and untouched on their 1.7.0 branches. Rebase is the wrong tool for them (conflicts at
commit 1 of 29 and 1 of 77); a merge collapses each to **3 conflicted files**, which is the right
shape and matches the memory note "upstream sync = merge-not-rebase for cosmic-edit".

The blocker is not mechanical. **Upstream 1.9.0 replaced the terminal/editor context menu
architecture.** It now uses libcosmic's native `widget::context_menu` returning
`Vec<widget::menu::Tree<Message>>` built from `MenuItem` enums, with `item_width`, `on_close`,
`on_surface_action` and `window_id`. Our forks build the old `widget::popover` + hand-rolled `Element`
path and have grown features on top of it:

- multi-window lookups (`tab_model_for_entity`, `tab_model_for_pane`, `for_each_terminal`) where
  upstream uses single-window `pane_model.active()`
- real Wayland popups (`SctkPopupSettings`, `app_popup`, `destroy_popup`) with `context_menu_popup`
  state carrying `(window_id, pane, entity, link, id, point)`
- a pin/unpin toggle and link-aware menu items

Upstream also added behaviour worth absorbing: clearing `active_regex_match` and setting
`needs_update` when a context menu closes.

So this is a **feature port onto a rewritten API**, not a conflict resolution, and it needs a decision
first: are the fork's popover-based context menu and pin/unpin still wanted now that libcosmic
provides a native context menu with popup handling built in? Porting blind risks reimplementing
something the new widget already does. cosmic-edit is in the same position, and already carries a
half-done adaptation (the `has_selection` parameter committed at the start of this session).

## Not done
Release builds and deployment. Nothing has been deployed; the running compositor is still `4abffdc2`
on the 1.7.0 base, and `/root` holds the rollback binaries.

---

# Option A executed — cosmic-term and cosmic-edit, 2026-09-28

The open question ("can the new `MenuItem` still show keybinding hints?") is **answered yes**:
`libcosmic/src/widget/menu/menu_tree.rs` takes `key_binds: &HashMap<KeyBind, A>` and looks each
action up to render the shortcut. That was the only suspected regression, and it does not exist.

Both apps now use `widget::context_menu`. Full stack, all nine repos on epoch-1.9.0, all compiling:

| Repo | branch | fork commits |
|---|---|---|
| libcosmic | unified-1.9.0-uplift | 14 |
| cosmic-comp | epoch-1.9.0-parity | 32 |
| cosmic-panel | epoch-1.9.0-parity | 2 |
| cosmic-applets | epoch-1.9.0-parity | 4 |
| cosmic-files | desktop-show-on-display-1.9.0 | 1 |
| cosmic-term | integrated-features-1.9.0 | 36 |
| cosmic-edit | feature/integrated-enhancements-1.9.0 | 88 |
| cosmic-settings | rebased-clean-1.9.0 | 3 |
| cosmic-session | master-1.9.0 | 1 |

## What was kept, dropped and gained

**Kept, all of it.** Terminal: pin/unpin (now a `MenuItem::CheckBox`), move-to-new-window and
move-to-main-window, the fork's menu *ordering* rather than upstream's, and every multi-window
lookup (`tab_model_for_entity`, `tab_model_for_pane`, `for_each_terminal`, `terminal_for_entity`,
`set_pane_focus`), the `extra_windows` map and the extra-window render path. Editor: `list-matches`,
the markdown view modes, the JSON banner, `on_edit`, the JSON-tree cursor-move hook, line numbers and
the fold gutter.

**Dropped, because the widget now does it.** The six-field `context_menu_popup` tuple and its
initialiser; ~50 lines of hand-built `SctkPopupSettings` / `SctkPositioner`; the `destroy_popup`
teardown; `MenuState.position` / `local_position`; both `widget::popover` wrappers. Upstream's own
duplicate render path in the editor was also removed, leaving `build_editor` as the single one.

**Gained.** Upstream's fix: closing a context menu now clears `active_regex_match` and sets
`needs_update`, so a stale link highlight no longer lingers.

## Call sites converted
- cosmic-edit `build_editor` (used by every markdown view-mode arm)
- cosmic-term main window (`view` tab column)
- cosmic-term **extra windows** (`render_extra_window`) — no upstream counterpart, found only by the
  compiler after the merge resolved

## Note
The editor's JSON tree pane was *already* using `widget::context_menu` with the same deferred-items
pattern, so this change makes the two paths consistent rather than introducing a new one.

## Still not done
Release builds and deployment. Nothing deployed; the running compositor is still `4abffdc2` on the
1.7.0 base, rollbacks in `/root`.

---

# Deployed 2026-09-28 09:46

Built release (thin LTO) and installed to `/usr/local/bin`, which precedes `/usr/bin` in the session
PATH. The Fedora 1.8.0 RPMs in `/usr/bin` are untouched and remain the fallback (`rpm -Va` reports
zero modified files). All nine binaries are mode 755 and labelled `bin_t`.

| binary | md5 | note |
|---|---|---|
| cosmic-comp | ea832634 | replaces 4abffdc2 |
| cosmic-panel-1.9.0 | eea66253 | wrapper repointed from cosmic-panel-1.7.0 |
| cosmic-applets | 60170357 | multi-call; 15 symlinks unchanged |
| cosmic-files | a573692d | |
| cosmic-files-applet | 60085cd4 | separate workspace package |
| cosmic-term | 4564db88 | |
| cosmic-edit | a00e2940 | |
| cosmic-settings | 3a828955 | **new** — no longer adaptation-only, carries the primary-display toggle |
| cosmic-session | 6c8e875f | **new** — carries the 5 s restart throttle |

Rollbacks: `/root/cosmic-1.7.0-rollback-20260928/` (8 previous binaries incl. the old wrapper).

## Two things the root `cargo build --release` missed

`cosmic-files` is a three-package workspace and only the main package is a default member, so
`cosmic-files-applet` (and `cosmic-files-thumbnailer`, not deployed here or before) needed
`--package`. That matters beyond packaging: the applet build is the only one that compiles the code
behind `desktop-applet`, and it caught a real API break the default build could not see —
`create_desktop_surface` still used `cosmic::action::cosmic(cosmic::app::Action::Surface(..))`, which
libcosmic has flattened to `cosmic::Action::Surface(..)`. Fixed in `2c6af94`. Any future sync should
build that package explicitly or the fork ships a desktop-icons path that cannot compile.

## Takes effect at next login
The running compositor is still `4abffdc2` from 08:03. Log out and back in for the 1.9.0 stack.

## Unrelated, noticed and not touched
`/usr/local/bin/cosmic-greeter-start` still exports `WAYLAND_DEBUG=1` and redirects to
`/tmp/cosmic-greeter-debug.log`, now 4.5 MB. It looks like a leftover from an earlier debugging
session. Left alone deliberately: it sits in the login path and should not change in the same move as
a compositor swap.
