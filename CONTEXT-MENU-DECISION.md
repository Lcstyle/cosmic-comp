# Decision: the context-menu architecture in cosmic-term and cosmic-edit (2026-09-28)

This is the one thing blocking the terminal and the editor from joining the epoch-1.9.0 stack.
Everything below was read out of the current trees, not recalled.

## What changed upstream

Through epoch-1.7.0 there was no native context-menu widget, so both forks and upstream itself built
one by hand: a `widget::popover` wrapped around the content, with the menu body assembled as a raw
`Element` and positioned manually. cosmic-edit's fork still carries the comment `// TODO use wayland
popups` at the top of that function — the author wanted real popups and could not have them.

libcosmic now ships `widget::context_menu`, and upstream's 1.9.0 terminal and editor were rewritten
onto it. The widget owns the parts that used to be hand-rolled:

- **Cursor positioning.** `src/widget/context_menu.rs` copies the recorded right-click position into
  the popup bounds (`bounds.x = my_state.context_cursor.x`).
- **Real Wayland popups.** It constructs `SctkPopupSettings` / `SctkPositioner` itself.
- **Lifecycle.** The struct owns `window_id`, `close_on_escape`, `item_width`, `on_open`, and the
  menu tree. Upstream's call site also uses `item_width`, `on_close`, `window_id` and
  `on_surface_action`, all of which exist in this libcosmic.

Menus are now data, not widgets. `MenuItem` covers `Button`, `ButtonDisabled`, `CheckBox`, `Folder`
(submenus), `Divider` and `Entry`, and the function returns `Vec<widget::menu::Tree<Message>>`.

## What each fork actually adds

### cosmic-edit — near drop-in

| | signature |
|---|---|
| fork | `context_menu(key_binds, entity, has_selection) -> Element<'a, Message>` |
| upstream 1.9.0 | `context_menu(key_binds, entity, has_selection) -> Vec<widget::menu::Tree<Message>>` |

Identical parameters. Only the return type differs. The `has_selection` parameter you committed at the
start of this session is *exactly* upstream's signature — the fork had already converged on it
independently. The work is converting the body from building an `Element` to listing `MenuItem`s, and
deleting the popover wrapper. Low risk, and it retires the fork's own TODO.

### cosmic-term — two extra parameters, six extra entries

Fork signature adds `is_extra_window: bool` and `is_pinned: bool`. Menu entries the fork has and
upstream does not:

| Entry | What it is | Expressible in `MenuItem`? |
|---|---|---|
| `pin-terminal` / `unpin-terminal` | toggles `Terminal.pinned` (a `pub pinned: bool`, 14 uses in main.rs) | yes — `CheckBox` |
| `move-to-new-window` | `Action::TabDetachToWindow` | yes — `Button` |
| `move-to-main-window` | `Action::TabAttachToMainWindow`, shown instead of the above when `is_extra_window` | yes — `Button` |
| `menu-sessions` | the saved-sessions feature | yes — `Button`, or `Folder` for a submenu |
| `show-headerbar` | upstream renamed this to `window-header` and kept it | already upstream |

Link handling (`open-link`, `copy-link`, the `link: Option<String>` parameter) is **not** fork-only —
upstream has it too. Nothing there to preserve.

So every fork-only entry maps onto the new API directly. Nothing in the feature set requires the old
popover.

## What the fork's popup machinery costs today

Beyond `menu.rs`, the terminal fork carries a hand-run popup state machine in `main.rs`:

- a `context_menu_popup: Option<(window::Id, pane_grid::Pane, segmented_button::Entity,
  Option<String>, widget::Id, Point)>` field, plus its initialiser
- roughly 65 lines building `SctkPopupSettings` with an explicit `SctkPositioner`, anchor rect,
  gravity and `grab: true`
- explicit `destroy_popup` teardown on close
- `menu.rs` fields `position` and `local_position` threaded through to place the menu

All of that is now the widget's job. Adopting upstream is a **net deletion** in the fork, not an
addition.

## What you gain by adopting, beyond deleting code

Upstream's rewrite also fixed real behaviour the fork does not have: when a context menu closes it
clears `active_regex_match` and sets `needs_update`, so a stale link highlight does not persist after
the menu goes away. Staying on the popover means reimplementing that by hand or living without it.

## What you lose by adopting

Nothing in the feature list, as far as I can see from the code. The risks are the ordinary ones:

- The pin toggle becomes a `CheckBox` row rather than the fork's `menu_checkbox` with a `toggler`
  widget. Visually it will match the rest of COSMIC instead of matching the fork's current look.
- The fork's menu builds keybinding hints into each row via `find_key` and a custom `key_style`.
  `MenuItem::Button` takes a label and an optional icon, so **check how upstream renders shortcut
  hints** before committing; if it does not, that is the one genuine regression and it applies to both
  apps.
- The multi-window lookups (`tab_model_for_entity`, `tab_model_for_pane`, `for_each_terminal`) are
  orthogonal. They stay either way. Upstream's single-window `pane_model.active()` calls in the
  conflicted regions get replaced by the fork's equivalents, which is mechanical.

## The recurring cost of not adopting

The fork and upstream would then be maintaining two different context-menu architectures in the same
files. Every future epoch bump re-conflicts `menu.rs` and the `view`/`update` arms in `main.rs`, and
each time the merge gets harder as upstream builds on its widget. This sync already cost the whole
of today's terminal and editor work.

## The three options

**A. Adopt upstream's widget, keep the multi-window features.** Convert both `menu.rs` bodies to
`MenuItem`, keep `is_extra_window` / `is_pinned` as parameters, delete the popover and the popup state
machine, keep the multi-window lookups. Editor is close to free. Terminal is a focused day. Future
syncs get much cheaper. Gets upstream's regex-highlight fix.

**B. Keep the fork's popover.** Resolve the four remaining conflicts by keeping the fork side and
re-siting upstream's changes around it. Faster right now, roughly an hour. Pays the same conflict
again at 2.0.0 and every epoch after, and forgoes the regex fix.

**C. Split.** Do A for cosmic-edit now, since it is nearly a signature-only change and already has the
TODO, and defer cosmic-term. Gets the editor onto 1.9.0 today and leaves the terminal on 1.7.0 until
you want to spend the day. The cost is that the stack is not uniform, which is the thing you said you
did not want.

**My recommendation: A.** The features all map cleanly, the change removes more fork code than it
adds, the editor is nearly free, and it is the only option that stops this conflict from recurring.
The one thing to check before starting is how upstream renders keyboard-shortcut hints in a
`MenuItem`, because that is the only capability I could not confirm the new API preserves.

## State right now

Both repos are clean and untouched on their 1.7.0 branches. The merge that produces the three-file
conflict is one command per repo and is reproducible at any time:

```
git checkout -B <new-branch> <1.7.0-branch> && git merge --no-commit --no-ff epoch-1.9.0
```
