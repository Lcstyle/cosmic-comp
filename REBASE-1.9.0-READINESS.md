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
