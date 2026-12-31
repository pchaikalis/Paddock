# Animations Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fences open, close, fade and scroll smoothly, and the Dock and Clear shapes follow the taskbar buttons smoothly.

**Architecture:** A plain, tested module holds a value on its way from one number to another. For fences, a thread that lives only while something moves asks the main window for a step at each screen frame; the main thread shows part of one finished picture, changes the opacity, or redraws. For the taskbar, a second thread moves the shapes toward what the reading thread found.

**Tech Stack:** Rust stable (MSVC), edition 2024; `windows` 0.101. No new dependencies or features.

**Spec:** [2026-12-31-animations-design.md](../specs/2026-12-31-animations-design.md)

## Global Constraints

- Times: open and close 180 ms, dim 200, wake 150, hide and show all 150, scroll 120, taskbar shapes 150. Curve: cubic ease-out, `1 - (1 - t)^3`.
- A new goal goes on from the current value, with the full time again.
- No animation if the setting is off, `SPI_GETCLIENTAREAANIMATION` says off, or `SM_REMOTESESSION` is set. Then everything goes straight to its end state.
- The setting is `animations`, on by default, also for settings files without it.
- Nothing moves, so nothing runs: no step thread, no timer, no kept picture. The taskbar's second thread sleeps.
- Settings, saving and the open, closed or hidden state change at once. Only the picture follows.
- At once, ending any movement: dragging or resizing, monitor or scaling changes, Explorer restarting, start, exit, uninstall; for the taskbar also layout and setting changes, a bar that hides itself, a new one, and one that cannot be read.
- No message box or message loop while `app::with` holds the state.
- **Trap:** `GetTickCount64` moves in steps of about 16 ms. Movements take their time from an `Instant`.
- **Trap:** `rect_of(hwnd)` is the size on the screen now, in the middle of a movement too.
- **Trap:** a second Paddock with its own `PADDOCK_HOME` still moves the real items in "Paddock items". Test copies need `shelf: None`, `shared_desktop: None`, and other mutex and window class names. Never run `--uninstall` with one.
- **Trap:** two programs shaping the taskbar at once disturb each other: no live taskbar tests while a copy with a layout runs.
- Ask the user before closing or replacing their installed Paddock, restarting Explorer, or changing the taskbar's edge, auto-hide or a monitor's scaling.

## Review Focus

1. The mouse leaves a fence that is half open, or comes back while it closes: it turns round from where it is and ends fully closed or open. (Tasks 1, 3)
2. The desktop is double-clicked twice quickly: fences that were fading out come back whole, take the mouse again, and none stays hidden or see-through. (Task 4)
3. Paddock closes, crashes or the layout is switched off while a taskbar shape moves: no late step cuts the taskbar again. (Task 6)
4. A program opens right after another closed, or many buttons have the same id: every button that was there stays whole. (Tasks 5, 6)
5. An icon arrives or a portal's folder changes while its fence opens: the picture is renewed and the movement goes on, with no jump. (Task 3)

## File Structure

| File | Change |
|---|---|
| `src/motion.rs` (new) | A number on its way; the times |
| `src/model.rs` | `animations` in `Settings` |
| `src/win/steps.rs` (new) | The step thread, and whether Windows wants animations |
| `src/win/paint.rs` | Drawing apart from showing; part of a picture; opacity only |
| `src/style.rs` | Rounding the moving edge |
| `src/win/fence_window.rs`, `src/win/app.rs` | What is moving in each fence, and the step |
| `src/taskbar.rs` | Keys, pairs, shapes in between, buttons that stay whole |
| `src/win/taskbar.rs` | The thread that moves shapes |
| `src/win/settings_window.rs` | The switch |
| `README.md`, `docs/release-check.md`, `docs/images/settings.png` | User text, checks, measurements |

---

### Task 1: The movement rules

**Files:** Create `src/motion.rs`; modify `src/lib.rs`, `src/model.rs`. Tests in the same files.

**Interfaces — Produces:**

```rust
pub const OPEN_MS: u64 = 180;   pub const DIM_MS: u64 = 200;    pub const WAKE_MS: u64 = 150;
pub const HIDE_MS: u64 = 150;   pub const SCROLL_MS: u64 = 120; pub const SHAPE_MS: u64 = 150;

/// A number on its way. Times are milliseconds from any fixed start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion { /* from, to: f64; since, ms: u64 */ }
impl Motion {
    pub fn still(at: i32) -> Motion;
    /// To another goal, from where it is. Does nothing if that is the goal already.
    pub fn go(&mut self, to: i32, ms: u64, now: u64);
    pub fn at(&self, now: u64) -> i32;   // rounded
    pub fn goal(&self) -> i32;
    pub fn arrived(&self, now: u64) -> bool;
}
/// How far along, from 0 to 1, after `passed` of `ms`.
pub fn ease(passed: u64, ms: u64) -> f64;
```

`Settings` gets `pub animations: bool`, default `true`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn starts_fast_and_ends_exactly() {
    let mut m = Motion::still(0);
    m.go(100, 200, 1000);
    assert_eq!([1000, 1100, 1200, 9000].map(|t| m.at(t)), [0, 88, 100, 100]); // 87.5 rounds up
    assert!(!m.arrived(1199) && m.arrived(1200));
}
#[test]
fn turns_round_from_where_it_is() {
    let mut m = Motion::still(0);
    m.go(100, 200, 0);
    m.go(0, 200, 100);
    assert_eq!((m.at(100), m.at(300), m.goal()), (88, 0, 0));
}
#[test]
fn the_same_goal_again_does_not_start_over() {
    let mut m = Motion::still(0);
    m.go(100, 200, 0);
    m.go(100, 200, 150);
    assert!(m.arrived(200));
}
#[test]
fn a_time_before_the_start_or_no_time_at_all_is_harmless() {
    let mut m = Motion::still(5);
    m.go(9, 200, 1000);
    assert_eq!(m.at(900), 5);
    m.go(1, 0, 1000);
    assert_eq!((m.at(1000), m.arrived(1000)), (1, true));
}
```

  In `model.rs`, extend `old_settings_get_the_new_defaults` with `assert!(s.animations);`.

- [ ] **Step 2:** `cargo test motion` fails: `Motion` not found.
- [ ] **Step 3: Implement**, then `cargo test`: all pass. `cargo clippy --release --all-targets -- -D warnings`: clean.
- [ ] **Step 4: Commit** `feat: rules for movements`

### Task 2: Pictures and steps

**Files:** Create `src/win/steps.rs`; modify `src/win/mod.rs`, `src/win/paint.rs`, `src/style.rs`.

**Interfaces — Produces:**

```rust
// style.rs
/// Rounds the corners of `rows`, premultiplied BGRA, the last rows of a rectangle `w` wide; with `top`, the first ones.
pub fn round_edge(rows: &mut [u8], w: i32, radius: i32, top: bool);

// paint.rs. `show` becomes `draw_fence` followed by `Picture::put`.
pub struct Picture { /* the finished Layer, w, h, corner radius */ }
pub fn draw_fence(w: i32, h: i32, v: &FenceView) -> Option<Picture>;
impl Picture {
    /// Shows as much of it as fits in `r`. `from_top`: its top part, otherwise its bottom part.
    pub fn put(&mut self, hwnd: HWND, r: Rect, from_top: bool, strength: u8);
}
/// Changes only the opacity of what the window shows.
pub fn fade(hwnd: HWND, strength: u8);

// steps.rs
pub const WM_STEP: u32 = WM_APP + 9;
pub struct Steps { /* stop: Arc<AtomicBool> */ }   // Drop stops the thread, without waiting for it
impl Steps { pub fn start(notify: Notify) -> Option<Steps>; }
/// The last step was handled, so the next may come.
pub fn handled();
/// "Animation effects" is on in Windows, and this is not a remote session.
pub fn windows_animates() -> bool;
```

- [ ] **Step 1: Write the failing test** in `style.rs`

```rust
#[test]
fn a_moving_edge_is_rounded_like_a_real_one() {
    let (w, r) = (40, 8);
    let mut rows = vec![200u8; (w * r * 4) as usize];
    round_edge(&mut rows, w, r, false);
    for y in 0..r { for x in 0..w {
        let want = 200 * coverage(x, 100 - r + y, w, 100, r) / 255;
        assert!((rows[((y * w + x) * 4) as usize] as u32).abs_diff(want) <= 1);
    } }
    let mut top = vec![200u8; (w * r * 4) as usize];
    round_edge(&mut top, w, r, true);
    let row = |v: &[u8], y: i32| v[(y * w * 4) as usize..((y + 1) * w * 4) as usize].to_vec();
    assert_eq!(row(&top, 0), row(&rows, r - 1)); // mirrored
}
```

- [ ] **Step 2:** `cargo test moving_edge` fails: not found.
- [ ] **Step 3: Implement.** `put` saves the `radius` rows at the cut edge, rounds them (radius at most half the shown height), calls `UpdateLayeredWindow` with the source point at the kept part, then puts the rows back, so that the picture stays whole. If all of it fits, no row is touched. `fade` calls `UpdateLayeredWindow` with no source, size or position, only the blend.
- [ ] **Step 4: The step thread.** Each round: `DwmFlush`; if that failed or took under 4 ms, sleep 16 ms instead; then post `WM_STEP` unless the last one is not handled yet (a static `AtomicBool`, cleared by `handled` and by `start`).
- [ ] **Step 5: Verify.** `cargo test` and clippy pass. Every fence still goes through `draw_fence` and `put`: start a test copy with two fences, one of them at the bottom, and compare a screenshot with one from before the change: identical.
- [ ] **Step 6: Commit** `refactor: draw a fence once and show it as often as needed`

### Task 3: Opening, closing, dimming, and the switch

**Files:** Modify `src/win/fence_window.rs`, `src/win/app.rs`, `src/win/settings_window.rs`.

**Interfaces**
- Consumes: Tasks 1 and 2.
- Produces, for Task 4:

```rust
// FenceWin
/// What is on its way: its height, its opacity of 255, and how far it is scrolled.
pub height: Motion, pub strength: Motion, pub glide: Motion,
/// Only while the height moves: the open fence, and where the window ends up.
pub moving: Option<Moving>,          // struct Moving { picture: Picture, open: Rect, end: Rect }

// App
born: Instant, steps: Option<Steps>,
fn now(&self) -> u64;                       // ms since `born`
fn moves(&self) -> bool;                    // settings.animations && attached && windows_animates()
fn place_of(&self, id: u64) -> Option<Rect>;// `moving.end`, otherwise rect_of
fn roll(&mut self, id: u64);                // instead of `place` after opening or closing
fn settle(&mut self, id: u64);              // straight to the end of every movement of this fence
fn step(&mut self);                         // on WM_STEP
fn start_steps(&mut self);                  // no thread possible: settles all
```

- [ ] **Step 1: The switch.** Extend `a_switch_shows_and_changes_the_same_setting` with `Change::Animations(on) => v.animations = on` and see it fail to compile. Then add the row `row(111, 0, 1, "Animations", "Move and fade fences and the taskbar smoothly", Change::Animations, |v| v.animations)`, `Values::animations`, and in `apply` `a.set(|s| s.animations = on)`, settling every fence when it goes off.
- [ ] **Step 2: `place_of` everywhere.** Replace `rect_of(win.hwnd)` with it in the Customize box, `title_box`, `label_box`, `grid`, `paint`, `zone_at`, `mouse_down`, `moved` and `clamp_scroll`. In `zone_at`, for a fence at the bottom, `y` counts from the window's current top: add the height still missing. A closing fence is hit like a closed one.
- [ ] **Step 3: `roll`.** Called by `toggle_roll` and by `update_presence` for a fence that opens or closes; `place` stays for everything else and settles first. If `moves()`: draw the open fence (placement as if not rolled up, `rolled_up: false`), start `height` from the window's current height to the end height with `OPEN_MS`, and start the steps. The fence is not drawn if `drag` is set, as in `place`.
- [ ] **Step 4: Dimming.** `paint_at` takes the opacity from `strength.at(now)`. If its wanted value changed because the fence dims or wakes, `go` there with `DIM_MS` or `WAKE_MS`; for any other reason (the slider) or without animations, jump.
- [ ] **Step 5: `step`.** For each fence: if the height moves, put the part of the picture that fits, at the current opacity; the title's edge stays still, so with `at_bottom` the top edge moves and the bottom part is shown. If only the opacity moves, `fade`. When the height arrives, drop the picture and draw normally at the end place. When nothing moves any more, drop `Steps`. `main_proc` calls `steps::handled()` before `with(App::step)`, so that a busy state does not stop the steps.
- [ ] **Step 6: Changes meanwhile.** `paint` on a fence with `moving` draws the picture again and puts it at the current height. Icons are asked for as for an open fence.
- [ ] **Step 7: At once.** `settle` first in: `mouse_down` on a title or edge, `place`, `refresh`, `attach`, `wind_down`.
- [ ] **Step 8: Verify by hand** with a test copy, recording the window's height and opacity every 5 ms from a script while the mouse goes on and off a fence:

| Check | Expected |
|---|---|
| Open and close, by pointing, arrow and title double-click | 180 ms (±20), height only ever moves toward its goal |
| The same for a fence at the bottom of the screen | Its lower edge does not move by one pixel |
| Leave after 60 ms, return after another 60 ms | No jump: neighbouring heights differ by at most a frame's movement; ends fully open |
| Drop a file into the portal's folder while it opens | The file appears, the movement goes on |
| Drag a file from Explorer onto a closed fence | It opens, and the file lands in it |
| Press on the title while it closes, and drag | It is closed at once and follows the mouse |
| Dim and wake, also together with opening | 200 and 150 ms, ends at the set percentage |
| Setting off; animation effects off in Windows | One change of height, none in between |
| Threads, and private memory, 2 s after the last movement | As before the movement, at most 0.3 MB more |

- [ ] **Step 9:** `cargo test`, clippy. **Commit** `feat: fences open, close and dim smoothly`

### Task 4: Hiding all, and scrolling

**Files:** Modify `src/win/app.rs`, `src/win/fence_window.rs`, `src/layout.rs`.

**Interfaces**
- Consumes: Task 3.
- Produces: `FenceWin::leaving: bool`; `fw::let_through(h: HWND, on: bool)`, which sets or removes `WS_EX_TRANSPARENT`; `App::apply_visibility(&mut self, smooth: bool)`; and

```rust
// layout.rs, for Grid
/// Where a turn of the wheel leads, from the goal of the one before, and whether to glide there.
pub fn turned(&self, goal: i32, delta: i32) -> (i32, bool);
```

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn the_wheel_adds_to_where_it_is_going() {
    let g = Grid { width: 320, height: 200, count: 40, scroll: 0, dpi: 96, icon: 48 }; // 3 columns, rows of 92
    assert_eq!(g.turned(0, -120), (92, true));
    assert_eq!(g.turned(92, -120), (184, true));
    assert_eq!(g.turned(92, 240), (0, true));
    assert_eq!(g.turned(g.max_scroll(), -120), (g.max_scroll(), true));
    assert_eq!(g.turned(100, -30), (123, false)); // a touchpad's small steps are smooth already
}
```

- [ ] **Step 2:** `cargo test wheel_adds` fails. **Implement** `turned`; it passes.
- [ ] **Step 3: Scrolling.** `win.scroll` stays what is on the screen, so clicks hit what is seen. `wheel` sends `glide` to the new goal with `SCROLL_MS`, or sets both at once; `step` copies `glide.at(now)` to `scroll` and draws. Everything else that sets `scroll` (zoom, another folder, `clamp_scroll_in` when it changes something) also sets `glide` still there.
- [ ] **Step 4: Hiding.** `toggle_hidden` passes `smooth: true`, all other callers `false`. Hiding: `leaving`, let the mouse through, `strength` to 0 with `HIDE_MS`; on arrival `SW_HIDE`. Showing: if the window was hidden, `strength` starts at 0 and `fade(0)` comes before `ShowWindow`; if it was leaving, it goes on from where it is. Either way it takes the mouse again. `settle` on a leaving fence hides it. While leaving, `strength` ignores dimming and waking.
- [ ] **Step 5: Verify by hand** with a test copy:

| Check | Expected |
|---|---|
| Double-click the desktop; again to show | Fades out and in, 150 ms each |
| Twice within 100 ms | All fences whole and at their normal opacity, `WS_EX_TRANSPARENT` gone |
| Click where a fence is fading out | The click reaches the desktop |
| "Replace desktop icons" on, off | At once, as before |
| One notch, and three quick ones | 120 ms after the last, exactly one and three rows further |
| Wheel at the end of the list | Nothing moves, no steps run |
| Ctrl + wheel while gliding | Icons change size, no jump back afterwards |
| Fence with 100 items at 480×360: time per step | At most one in twenty steps later than 25 ms |

- [ ] **Step 6:** `cargo test`, clippy. **Commit** `feat: fences fade when hidden, and scroll smoothly`

### Task 5: The rules for moving shapes

**Files:** Modify `src/taskbar.rs`.

**Interfaces — Produces:**

```rust
/// `key` tells buttons apart from one reading to the next. Never 0.
pub struct Button { pub rect: Rect, pub key: u64 }
/// From the automation ids in reading order: equal ones are told apart by their count.
pub fn keys(ids: &[String]) -> Vec<u64>;
pub struct Shape { pub rect: Rect, pub radius: i32, pub key: u64 }   // key: the button's in Clear, 0 in Dock
pub fn cut(layout: Layout, a: &Adjust, bar: (i32, i32), apps: &[Button], tray: &[Button], dpi: u32) -> Cut;

/// Which shape becomes which. One without a partner comes from or goes to its own middle.
pub fn pair(from: &[Shape], to: &[Shape], upright: bool) -> Vec<(Shape, Shape)>;
/// The shapes at `part`, 0 to 1, of the way. Those of no length are left out.
pub fn between(pairs: &[(Shape, Shape)], part: f64) -> Vec<Shape>;
/// A shape for each button that was there before (`before`: its keys), so that none is cut on the way.
pub fn kept(layout: Layout, a: &Adjust, bar: (i32, i32), now: &[Button], before: &[u64], dpi: u32) -> Vec<Shape>;
```

`during` stays for use without animations.

- [ ] **Step 1: Write the failing tests** (`s(x, w, key)` is a shape at `y: 2, h: 44`, radius 14)

```rust
#[test]
fn bars_of_a_dock_move_to_their_new_place() {
    let p = pair(&[s(668, 101, 0), s(1603, 315, 0)], &[s(646, 145, 0), s(1603, 315, 0)], false);
    assert_eq!(between(&p, 0.0), [s(668, 101, 0), s(1603, 315, 0)]);
    assert_eq!(between(&p, 0.5), [s(657, 123, 0), s(1603, 315, 0)]);
    assert_eq!(between(&p, 1.0), [s(646, 145, 0), s(1603, 315, 0)]);
}
#[test]
fn bars_that_join_follow_the_one_they_overlap_most() {
    let p = pair(&[s(4, 160, 0), s(668, 101, 0), s(1603, 315, 0)], &[s(646, 145, 0), s(1603, 315, 0)], false);
    assert_eq!(between(&p, 0.0).len(), 3);
    assert_eq!(between(&p, 0.5), [s(657, 123, 0), s(1603, 315, 0), s(44, 80, 0)]); // the first shrinks to its middle, 84
    assert_eq!(between(&p, 1.0).len(), 2);
}
#[test]
fn tiles_belong_to_their_button() {
    // The first closes, and the second slides half over to where it was.
    let p = pair(&[s(676, 41, 7), s(721, 40, 8)], &[s(699, 40, 8), s(742, 40, 9)], false);
    assert_eq!(between(&p, 1.0), [s(699, 40, 8), s(742, 40, 9)]);
    let half = between(&p, 0.5);
    assert!(half.contains(&s(710, 40, 8)) && half.contains(&s(752, 20, 9)));
}
#[test]
fn at_the_side_a_new_shape_grows_along_the_taskbar() { /* upright, new { x: 2, y: 300, w: 44, h: 40 }: at 0.5 { x: 2, y: 310, w: 44, h: 20 } */ }
#[test]
fn equal_ids_are_told_apart() {
    let k = keys(&["Appid: a".into(), "Appid: a".into(), "Appid: b".into()]);
    assert!(k[0] != k[1] && k[1] != k[2] && k[0] != k[2] && !k.contains(&0));
    assert_eq!(k, keys(&["Appid: a".into(), "Appid: a".into(), "Appid: b".into()]));
}
#[test]
fn only_buttons_that_were_there_are_kept_whole() {
    // Dock: x 674 and w 45 as they are, y 2, h 44. The new button, key 2, is not in the result.
    assert_eq!(kept(Dock, &std(Dock), BAR, &[b(674, 45, 1), b(719, 44, 2)], &[1], 96), [s(674, 45, 0)]);
    // Clear: the same tile as `cut` gives.
}
```

- [ ] **Step 2:** `cargo test taskbar` fails to compile. **Implement:** pair by key if any key is not 0; otherwise in order if the numbers are equal, else each old bar with the new one it overlaps most, each new one used once. The existing tests keep their expected values: their helpers use key 0 for shapes, and in Clear compare without the key.
- [ ] **Step 3:** All tests and clippy pass. **Commit** `feat: rules for moving taskbar shapes`

### Task 6: The taskbar follows smoothly

**Files:** Modify `src/win/taskbar.rs`, `src/win/app.rs`.

**Interfaces**
- Consumes: Tasks 1 and 5, `steps::windows_animates`.
- Produces: `Wanted` gets `pub smooth: bool`, set from `App::moves()`; `update_taskbar` runs again when the setting changes, and from `refresh` when `moves()` is no longer what `bars` was told.

```rust
/// Sets the shapes, step by step. The only one that does while it exists.
struct Mover { goals: Option<Sender<Goal>>, rest: Arc<Mutex<Vec<(isize, RECT)>>>, thread: Option<JoinHandle<()>> }
struct Goal { bar: isize, shapes: Vec<Shape>, kept: Vec<Shape>, upright: bool, at_once: bool }
impl Mover {
    fn start() -> Option<Mover>;
    /// False if its thread is gone.
    fn go(&self, g: Goal) -> bool;
    /// The box of a taskbar's shape, once it has arrived.
    fn rest(&self, h: HWND) -> Option<RECT>;
}   // Drop: closes `goals`, then waits for the thread
```

- [ ] **Step 1: Write the failing live tests** (`#[ignore]`, one at a time, as the others there). They start `charmap.exe`, and end and wait for it afterwards:
  - `a_smooth_dock_passes_through_shapes_in_between`: Dock with `smooth: true`; start Character Map and collect `visible_box` of the main taskbar's left edge for 1.5 s. At least 4 different values, only decreasing, the last equal to what `smooth: false` gives.
  - `stopping_in_the_middle_leaves_the_taskbar_as_it_was`: call `stop()` as soon as the box changes; it returns true, and `now()` equals the start then and 300 ms later.
  - `a_crash_in_the_middle_leaves_the_taskbar_normal`: the same with `crashed()`, then `stop()`.
- [ ] **Step 2:** They fail to compile (`smooth`), then the first fails on its count.
- [ ] **Step 3: The reader** returns `Button`s with keys. `check_bar` works out the goal as today; with a `Mover` it sends it if it differs from the last goal, instead of calling `show`, and sends it again at once if `rest` is known and `visible_box` differs from it (Explorer undid it). `kept` comes from the buttons read now and the keys of the reading before. `at_once` for the first goal of a taskbar, after `Ask::Set` and `Ask::Again`, for one that is hidden, whole or unknown.
- [ ] **Step 4: The mover.** Waits for goals while nothing moves; otherwise takes all that are there, then for each moving taskbar shows `between(pairs, ease(..))` together with `kept`, and waits for the next frame as `steps` does. A new goal starts from the shapes shown last. The last step shows exactly the goal, then notes the box in `rest`. Every `show` goes through `change`. A taskbar whose window is hung or gone is skipped until its next goal.
- [ ] **Step 5: Its life.** The worker has one while `smooth` is on and the layout is Clear or Dock. It is dropped, and so waited for, before `restore` at the end. If `go` says the thread is gone, the worker shows shapes itself again.
- [ ] **Step 6: Verify.** `cargo test -- --ignored taskbar`: 6 pass. `cargo test`, clippy. With a test copy on all three monitors, Dock and Clear: open and close Character Map, and look at pictures taken every 30 ms: every button that was there is whole in each. Taskbar process and Paddock at rest 2 s later: no processor time in 10 s beyond that without animations.
- [ ] **Step 7: Commit** `feat: Dock and Clear follow the buttons smoothly`

### Task 7: Release check and texts

**Files:** Modify `README.md`, `docs/release-check.md`, the spec if something came out differently; replace `docs/images/settings.png`, which is from before the Taskbar category.

- [ ] **Step 1: README.** The Animations row under General; that desktop icons disappear at once while fences fade under "Known limits"; size and memory again.
- [ ] **Step 2: Release check.** Add item 22, "Animations", with the checks of Tasks 3, 4 and 6, and the results.
- [ ] **Step 3: Measure** with a copy that has the user's fence sizes, with and without animations, one after the other: private memory at rest and the most while three fences open together (under 10 MB), processor time in 60 s of rest, handles and threads before and after 100 openings (the same).
- [ ] **Step 4: Undoing.** During a movement of the taskbar: switch off, close, end by force and start again. Each time regions, extended style and `TaskbarAl` equal the start state.
- [ ] **Step 5: Ask the user, then check** the taskbar at another edge, hiding itself, and changed scaling, each while a program opens. Undo each at once.
- [ ] **Step 6: Commit** `docs: animations, and what was checked`

## After the last task

- `cargo test`, `cargo test -- --ignored taskbar`, `cargo clippy --release --all-targets -- -D warnings` and `cargo build --release`: all clean.
- One fresh review of the whole branch, with the Review Focus above.
