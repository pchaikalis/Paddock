# Settings Window, Auto Hide and Desktop Menu Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Part 1 of the design: a settings window, auto hide, auto collapse, and "New fence" / "New portal" in the classic desktop menu.

**Architecture:** As in version 1: rules live in plain, unit-tested modules, and thin code under `src/win/` calls Windows. A new pure module decides when a fence is dimmed or open; the app applies the answer and sets one timer for the next change. The settings window is an ordinary in-process window that is destroyed when closed. Menu entries start a second copy that hands its command to the running one and exits.

**Tech Stack:** Rust stable (MSVC), edition 2024; `windows` 0.101, `serde` 1, `serde_json` 1; `tempfile` 3 for tests only.

**Spec:** [2026-12-30-settings-and-auto-hide-design.md](../specs/2026-12-30-settings-and-auto-hide-design.md), part 1 only.

## Global Constraints

- Under 10 MB private memory when idle with five fences; about 0% CPU when idle. No timer while nothing is due to change.
- No admin rights, network, statistics, global mouse hook, browser engine or UI framework. No new dependencies.
- Never move, rename or delete a user's file unasked. Desktop icons never stay hidden after exit.
- Settings written by version 1 must load unchanged; missing fields take the defaults below.
- Defaults: double-click hide on; desktop menu entries on; auto hide off, 5 s, 30 %; auto collapse off.
- Limits: 1 to 600 seconds; 10 to 90 %. Open delay 150 ms, close delay 400 ms. Normal opacity 230 of 255.
- Never call a message box, menu or other message loop while `app::with` holds the state.
- **Testing trap:** registry and AppData writes made from Claude's own shell can land in a private copy that Explorer never sees. Start `paddock.exe` for hand checks from the app's Terminal panel.
- Ask the user before every Explorer restart, and before closing their running Paddock.

## Review Focus

1. A menu, rename box, drag or file dragged from Explorer while auto collapse is on: the fence must not close under it. (Tasks 2, 5)
2. A settings file with 0 seconds or 500 %, or edited by hand: must be held to the limits. (Task 1)
3. "New fence" chosen while Paddock is not running, or while it is still starting: exactly one fence appears. (Task 3)
4. The program was moved to another folder: the menu entries must point at the new place after the next start. (Task 3)
5. A fence rolled up by hand before auto collapse was turned on: still rolled up after it is turned off. (Task 5)

## File Structure

| File | Change |
|---|---|
| `src/model.rs` | New settings and their limits |
| `src/presence.rs` (new) | When a fence is dimmed or open |
| `src/desktop_menu.rs` (new) | Commands and registry entries, as data |
| `src/win/registry.rs` | Write and remove the entries |
| `src/win/settings_window.rs` (new) | The window |
| `src/win/tray.rs` | Shorter menu |
| `src/win/app.rs` | Apply settings, timer, opacity, commands |
| `src/win/drop_target.rs`, `fence_window.rs`, `paint.rs`, `src/layout.rs` | Drag-over, raise, no arrow |

---

### Task 1: New settings

**Files:** Modify and test `src/model.rs`; modify `src/store.rs` (load).

**Interfaces — produces:** on `Settings`: `double_click_hides: bool`, `desktop_menu: bool`, `auto_hide: bool`, `auto_hide_secs: u32`, `auto_hide_percent: u32`, `auto_collapse: bool`; `pub fn clamp(&mut self)`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn old_settings_get_the_new_defaults() {
    let s: Settings = serde_json::from_str(r#"{"version":1,"fences":[],"replace_desktop_icons":true}"#).unwrap();
    assert!(s.replace_desktop_icons && s.double_click_hides && s.desktop_menu);
    assert!(!s.auto_hide && !s.auto_collapse);
    assert_eq!((s.auto_hide_secs, s.auto_hide_percent), (5, 30));
}

#[test]
fn limits_are_kept() {
    let mut s = Settings { auto_hide_secs: 0, auto_hide_percent: 500, ..Default::default() };
    s.clamp();
    assert_eq!((s.auto_hide_secs, s.auto_hide_percent), (1, 90));
    let mut s = Settings { auto_hide_secs: 9999, auto_hide_percent: 0, ..Default::default() };
    s.clamp();
    assert_eq!((s.auto_hide_secs, s.auto_hide_percent), (600, 10));
}
```

In `src/store.rs`: `loaded_settings_are_within_limits` saves `auto_hide_secs: 0` and expects `store::load` to return 1.

- [ ] **Step 2:** Run `cargo test --lib model store`. Expected: does not compile, "no field `auto_hide_secs`".
- [ ] **Step 3:** Add the fields and `clamp`; call `clamp` in `store::load`.
- [ ] **Step 4:** Run `cargo test`. Expected: all pass.
- [ ] **Step 5:** Commit: `feat: settings for auto hide, auto collapse and the desktop menu`.

### Task 2: When a fence is dimmed or open

**Files:** Create and test `src/presence.rs`; add it to `src/lib.rs`.

**Interfaces — produces:**

```rust
pub const OPEN_MS: u64 = 150;
pub const CLOSE_MS: u64 = 400;
pub struct Rules { pub dim_after_ms: Option<u64>, pub collapse: bool }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look { pub dimmed: bool, pub open: bool }
pub struct Presence { /* here: bool, since: u64, look: Look */ }
impl Presence {
    pub fn new(now: u64) -> Self;                       // away, not dimmed, closed
    pub fn set_here(&mut self, here: bool, now: u64);   // same value again does not restart the wait
    /// The look at `now`, and how many ms until it can change by itself.
    pub fn update(&mut self, rules: &Rules, now: u64) -> (Look, Option<u64>);
}
impl Rules { pub fn of(s: &Settings) -> Rules; }
```

"Here" means: the mouse is over the fence, or the fence is busy (Task 5). Times come from `GetTickCount64`.

- [ ] **Step 1: Write the failing tests.** `D` is `Rules { dim_after_ms: Some(5000), collapse: false }`, `C` is `Rules { dim_after_ms: None, collapse: true }`.

```rust
#[test]
fn dims_after_the_wait_and_wakes_at_once() {
    let mut p = Presence::new(1000);
    assert_eq!(p.update(&D, 5999), (Look { dimmed: false, open: false }, Some(1)));
    assert_eq!(p.update(&D, 6000), (Look { dimmed: true, open: false }, None));
    p.set_here(true, 7000);
    assert_eq!(p.update(&D, 7000), (Look { dimmed: false, open: false }, None));
}

#[test]
fn opens_and_closes_with_a_delay() {
    let mut p = Presence::new(0);
    p.set_here(true, 1000);
    assert_eq!(p.update(&C, 1149), (Look { dimmed: false, open: false }, Some(1)));
    assert_eq!(p.update(&C, 1150), (Look { dimmed: false, open: true }, None));
    p.set_here(false, 2000);
    assert_eq!(p.update(&C, 2399), (Look { dimmed: false, open: true }, Some(1)));
    assert_eq!(p.update(&C, 2400), (Look { dimmed: false, open: false }, None));
}

#[test]
fn crossing_quickly_does_not_open() {
    let mut p = Presence::new(0);
    p.set_here(true, 1000);
    p.update(&C, 1000);
    p.set_here(false, 1100);
    assert_eq!(p.update(&C, 1200), (Look { dimmed: false, open: false }, None));
}

#[test]
fn moving_inside_does_not_restart_the_wait() {
    let mut p = Presence::new(0);
    p.set_here(true, 1000);
    p.set_here(true, 1100);
    assert!(p.update(&C, 1150).0.open);
}

#[test]
fn both_rules_report_the_nearest_change() {
    let both = Rules { dim_after_ms: Some(5000), collapse: true };
    let mut p = Presence::new(0);
    p.set_here(true, 0);
    assert!(p.update(&both, 200).0.open);
    p.set_here(false, 1000);
    assert_eq!(p.update(&both, 1000).1, Some(400));
    assert_eq!(p.update(&both, 1400), (Look { dimmed: false, open: false }, Some(4600)));
}

#[test]
fn nothing_is_due_when_both_are_off() {
    let mut p = Presence::new(0);
    assert_eq!(p.update(&Rules { dim_after_ms: None, collapse: false }, 1), (Look { dimmed: false, open: false }, None));
}
```

- [ ] **Step 2:** Run `cargo test --lib presence`. Expected: does not compile, "cannot find type `Presence`".
- [ ] **Step 3:** Implement. **Step 4:** Run `cargo test`. Expected: all pass.
- [ ] **Step 5:** Commit: `feat: rules for dimming and collapsing fences`.

### Task 3: Classic menu entries and their commands

**Files:** Create and test `src/desktop_menu.rs`; modify `src/win/registry.rs`, `src/win/app.rs`, `src/main.rs`, `src/win/mod.rs`.

**Interfaces — produces:**

```rust
// desktop_menu.rs
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action { NewFence = 1, NewPortal = 2 }
impl Action {
    pub fn from_arg(arg: &str) -> Option<Action>;   // "--new-fence", "--new-portal"
    pub fn from_code(code: usize) -> Option<Action>;
}
pub struct Entry { pub key: &'static str, pub text: &'static str, pub command: String, pub icon: String }
pub fn entries(exe: &str) -> [Entry; 2];
// registry.rs
pub fn set_desktop_menu(on: bool) -> io::Result<()>;
// app.rs: run() becomes
pub fn run(first: Option<Action>) -> Result<()>;
// win/mod.rs
pub const WM_ACTION: u32 = WM_APP + 7;   // wparam: Action code
```

- [ ] **Step 1: Write the failing tests** in `desktop_menu.rs`: both arguments parse and `--icons` gives `None`; for `C:\My Apps\paddock.exe` the first entry has key `Paddock.NewFence`, text `New fence`, command `"C:\My Apps\paddock.exe" --new-fence`, icon `"C:\My Apps\paddock.exe",0`; the second has `Paddock.NewPortal`, `New portal...`, `--new-portal`. In `registry.rs`, next to the existing registry tests and below their test key: writing twice with two different program paths leaves the second path; removing leaves a neighbouring key made by the test; removing twice succeeds.
- [ ] **Step 2:** Run `cargo test`. Expected: does not compile, "cannot find type `Action`".
- [ ] **Step 3:** Implement. Entries go under `HKCU\Software\Classes\DesktopBackground\Shell\<key>`: default value = text, `Icon`, and subkey `command`. Removal deletes only these two keys. `paddock.exe` has no icon resource, so leave `Icon` out if the menu shows a blank page (then drop it from `Entry` and its test).
- [ ] **Step 4:** Deliver the command. If the mutex exists, the second copy looks for the window class `PaddockMain` for up to 5 s, calls `AllowSetForegroundWindow` for its process, posts `WM_ACTION` and exits. Otherwise it starts normally and posts `WM_ACTION` to its own window once `APP` is set. `WM_ACTION` runs the same code as the tray commands. At start, `run` calls `set_desktop_menu(true)` when `desktop_menu` is on; a failure there is ignored.
- [ ] **Step 5:** Run `cargo test` and `cargo clippy -- -D warnings`. Expected: all pass, no warnings.
- [ ] **Step 6: Check by hand,** started from the Terminal panel: both entries under "Show more options"; each works with Paddock running and closed; one fence per click.
- [ ] **Step 7:** Commit: `feat: New fence and New portal in the classic desktop menu`.

### Task 4: Settings window and shorter tray menu

**Files:** Create `src/win/settings_window.rs`; modify `src/win/mod.rs`, `src/win/tray.rs`, `src/win/app.rs`.

**Interfaces — consumes:** Task 1 fields, `registry::set_desktop_menu`, `switch_classic_menu`, `App::toggle_replace`, `registry::set_autostart`. **Produces:**

```rust
// settings_window.rs
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change { DoubleClick(bool), ClassicMenu(bool), DesktopMenu(bool), ReplaceIcons(bool), Autostart(bool),
                  AutoHide(bool), Seconds(u32), Percent(u32), AutoCollapse(bool) }
pub struct Values { /* one field per Change, same types */ }
pub fn open(owner: HWND, v: &Values);          // brings an open one forward instead
pub fn show(v: &Values);                       // refreshes an open window
pub fn is_dialog_message(msg: &MSG) -> bool;   // Tab, Space and Esc
// app.rs
pub fn apply(change: Change);                  // free function: may show message boxes
```

- [ ] **Step 1: Write the failing test** in `settings_window.rs` for `fn typed_number(text: &str, min: u32, max: u32) -> Option<u32>`: `"5"` gives 5; `""` and `"abc"` give `None`; `"0"` with limits 1 to 600 gives 1; `"99999999999"` gives 600.
- [ ] **Step 2:** Run `cargo test --lib typed_number`. Expected: does not compile.
- [ ] **Step 3:** Build the window: fixed size, caption and close button, `BUTTON` check boxes in the design's order, two number fields with up-down controls, the message font for the window's DPI, laid out again on `WM_DPICHANGED`. Labels as in the design. The number fields are disabled while auto hide is off. A number applies 500 ms after typing stops and when the field loses focus.
- [ ] **Step 4:** `apply` changes one setting, saves, puts it into effect, then calls `show` with the real values, so a failed or refused change flips its box back. `Autostart` and `DesktopMenu` failures show the existing "This setting could not be changed." message.
- [ ] **Step 5:** `WM_DOUBLE_CLICK` does nothing while `double_click_hides` is off. The tray menu becomes New fence, New portal..., Hide or Show, Settings..., Exit; remove the unused `Checks` fields and commands.
- [ ] **Step 6:** Run `cargo test` and `cargo clippy -- -D warnings`. Expected: all pass, no warnings.
- [ ] **Step 7: Check by hand:** every box survives a restart of the app; Tab, Space and Esc work; opening twice shows one window; the window is sharp on monitors with different scaling; private memory returns to within 0.5 MB after closing it.
- [ ] **Step 8:** Commit: `feat: settings window`.

### Task 5: Auto hide and auto collapse on screen

**Files:** Modify `src/win/app.rs`, `src/win/fence_window.rs`, `src/win/drop_target.rs`, `src/win/paint.rs`, `src/layout.rs` (and its tests).

**Interfaces — consumes:** `Presence`, `Look`, `Rules::of`. **Produces:** `FenceWin { presence: Presence, look: Look, pointer: bool, drag_over: bool, busy: bool, .. }`; `App::rolled(&self, id: u64) -> bool`; `layout::zone(.., arrow: bool)`; `fence_window::set_dim(h: HWND, percent: Option<u32>)`; timer `T_PRESENCE = 7`.

- [ ] **Step 1: Write the failing test** in `layout.rs`: with `arrow` false, the point that was `Zone::Arrow` is `Zone::Title`. In `presence.rs`, for `pub fn rolled(rules: &Rules, look: Look, by_hand: bool) -> bool`: with collapse on it is `!look.open` whatever `by_hand` is; with collapse off it is `by_hand`.
- [ ] **Step 2:** Run `cargo test`. Expected: does not compile.
- [ ] **Step 3:** Implement both. `App::rolled` calls `presence::rolled` and replaces every read of `f.rolled_up` in `app.rs` except where the user's own choice is stored or saved. In `moved`, a height changed while open is stored as usual.
- [ ] **Step 4:** Track who is "here": `pointer` is set on any `WM_MOUSEMOVE` (then `track_leave`) and cleared on `WM_MOUSELEAVE`; `drag_over` on `DragEnter`, cleared on `DragLeave` and `Drop`; `busy` around fence and item menus and until the rename box is done; an active `drag` also counts. When a busy state ends, `pointer` is read again from the real cursor position.
- [ ] **Step 5:** `App::update_presence` calls `update` for every fence, applies what changed (opacity through `set_dim`: 230 × percent ÷ 100, `None` is 230; size through `place`), and sets `T_PRESENCE` for the nearest change or stops it. It runs after every change in step 4, after `apply`, when a fence is made, and on the timer.
- [ ] **Step 6:** When a fence opens, put it above the other fences: insert it after the window just above the highest fence, never with `HWND_TOP`.
- [ ] **Step 7:** Run `cargo test` and `cargo clippy -- -D warnings`. Expected: all pass, no warnings.
- [ ] **Step 8: Check by hand:** each line of Review Focus 1 and 5; a portal and a shortcut fence; Win+D with an open fence; two overlapping fences; a fence at the bottom edge of the screen.
- [ ] **Step 9:** Commit: `feat: auto hide and auto collapse`.

### Task 6: Measure, document, review

- [ ] **Step 1:** Run `cargo clippy --release -- -D warnings`, `cargo test` and `cargo build --release`. Expected: no warnings, all pass.
- [ ] **Step 2:** Measure with five fences and both features on: private memory under 10 MB; CPU 0.0% over 60 s with the mouse still; handles and GDI objects unchanged after opening and closing the settings window 50 times and 200 open and collapse cycles.
- [ ] **Step 3:** Update `README.md` (settings window with a screenshot, the menu entries and how to remove them before deleting the program) and `docs/release-check.md` (the hand checks above).
- [ ] **Step 4:** Commit: `docs: settings window, auto hide and the desktop menu`. Then one independent review of the whole branch.
