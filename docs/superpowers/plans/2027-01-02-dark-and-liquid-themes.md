# Dark and Liquid Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Two more themes for the taskbar and the Start menu: Dark, with a darkness slider, and Liquid, a glass edge that swings.

**Architecture:** Both are new ways to paint the click-through window that the other themes use. Liquid also uses Frosted's blur window, made smaller so that it fits rounder corners, and a movement rule of its own in the thread that moves the taskbar's shapes. Dark switches Windows to dark mode through one small module that saves the earlier value first.

**Tech Stack:** Rust 1.101 (MSVC), edition 2024; `windows` 0.101. No new dependencies, no new threads that stay.

**Spec:** [2027-01-02-dark-and-liquid-themes-design.md](../specs/2027-01-02-dark-and-liquid-themes-design.md)

## Global Constraints

- All measures are at 96 DPI and go through `layout::scale`.
- Dark: black at the chosen darkness, 20 to 60 %, at first 30; line of 1, white at 16 %. The taskbar is solid (100 %). Start's opacity is 100 minus the darkness.
- Liquid: taskbar opacity 40 to 90 %, at first 70; corners 0 to 20, at first 20. Start: `opacity`, 60 to 90 %, shared with Frosted. Start's edge is 2 wide, right outside the panel.
- Without blur Liquid keeps edge and movement, with the layout's own opacity and corners; Start stays solid. High contrast: no theme.
- Liquid's movement: outward 150 ms as today, then a swing of a tenth of the way, 6 at most, over at 400 ms; inward 320 ms without a swing; thinner by up to 2 on each side for 200 ms if a part gets longer by 16 or more; the light around Start 520 ms, once each time it opens.
- Animations off in Paddock or Windows, or a remote session: nothing of that moves.
- The other themes draw and move exactly as before. Their tests stay as they are, apart from changed signatures.
- Windows' app mode (`AppsUseLightTheme`) is never written.
- Nothing runs inside Explorer or Start. No timer and no processor time at rest.
- Ask the user before closing or replacing their Paddock, restarting Explorer, or switching Windows' dark mode. Undo what a check has changed.

Work on a branch `feat/dark-and-liquid` from `main`. Each task ends with `cargo test` and `cargo clippy --locked --release --all-targets -- -D warnings`, both clean.

## Review Focus

1. The user chooses light in Windows while Dark is on, and later restarts Paddock: it stays light. (Task 2)
2. Three programs open within half a second: each new goal goes on from where the edge is, without a jump or a cut icon. (Task 4)
3. Dock with so many programs that it nearly touches the tray bar: the swing does not reach into it. (Task 4)
4. Start is closed, or the user types, while the light still runs: nothing stays, and it does not start again. (Task 5)
5. Two monitors with 100 % and 125 %: blur, edge and corners fit on each. (Tasks 3, 7)

## File Structure

| File | Change |
|---|---|
| `src/taskbar.rs` | `Theme::Dark`, `Theme::Liquid`; `Can`; which adjustments count; `flow` |
| `src/start_menu.rs` | Darkness, opacity of Start for each theme, the light's turn |
| `src/taskbar_theme.rs` | Painting both, `beyond`, `blur_inset` |
| `src/motion.rs` | `swing` |
| `src/dark_mode.rs` (new), `src/lib.rs`, `src/model.rs` | Rules for Windows' dark mode, and its record in the settings |
| `src/win/registry.rs`, `src/win/app.rs`, `src/win/uninstall.rs` | Switching it, and every way back |
| `src/win/taskbar.rs`, `src/win/taskbar_theme.rs`, `src/win/start_menu.rs`, `src/win/overlay.rs` | Showing and moving |
| `src/win/settings_window.rs`, `src/win/ui.rs` | Six themes, the sliders, notes |
| `README.md`, `docs/release-check.md`, `docs/releases/1.2.0.md` (new) | What they do, limits, measurements |

---

### Task 0: The checks that are still open

Throwaway programs in the scratchpad. Only the results are kept, in the spec under "What was tried". Ask the user once for all three, because their desktop changes for some seconds.

- [x] **Step 1: Dark mode by program.** Write `SystemUsesLightTheme` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`, then `SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, "ImmersiveColorSet", SMTO_ABORTIFHUNG, 200)`. Go to the other mode and back.
      Expected: taskbar, Start and notifications follow within 2 s, apps stay as they are, and the value is as before. Note how long the call takes.
- [x] **Step 2: Black behind Start.** A topmost window filled with black at the panel's place, Start at 70 %.
      Expected: Start opens, takes the keyboard, and nothing of the wallpaper shows through. Afterwards style and opacity are as before.
- [x] **Step 3: The underline.** Cut the shape of a Dock on the real taskbar thinner by 1, then 2 on both sides, at 100 % and 125 %.
      Expected: no underline of a running or active program is cut. **Decision:** the largest that fits is `THINNER` in Task 4. If 1 does not fit either, it is 0.
**Result:** all three passed, `THINNER` is 2. Only 125 % is left, for Task 7.

- [x] **Step 4:** Undo and compare with the notes from before. Commit `docs: remaining checks for Dark and Liquid`. If step 1 or 2 fails, stop and tell the user.

### Task 1: Settings and which adjustments count

**Files:** Modify `src/taskbar.rs`, `src/start_menu.rs`; callers in `src/win/app.rs`. Tests in the first two.

**Interfaces — Produces:**

```rust
// src/taskbar.rs
pub enum Theme { #[default] Plain, Outline, Floating, Frosted, Dark, Liquid }
/// What Windows can show now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Can { pub blur: bool, /// Its taskbar and Start are dark.
    pub dark: bool }
pub const DARKNESS: (u32, u32) = (20, 60);
// TaskbarSettings gets: pub liquid: Frost (70, 20), pub darkness: u32 (30)
impl TaskbarSettings {
    pub fn theme_now(&self, can: Can) -> Theme;   // Dark without `dark` is Plain; Liquid stays
    pub fn look_now(&self, can: Can) -> Adjust;   // Dark: opacity 100. Liquid with blur: those of `liquid`
    pub fn set_opacity(&mut self, n: u32, can: Can);
    pub fn set_corners(&mut self, n: i32, can: Can);
}
/// For `deserialize_with`: one this version does not know is Plain.
pub fn known_theme<'de, D: Deserializer<'de>>(d: D) -> Result<Theme, D::Error>;

// src/start_menu.rs
// StartSettings gets: pub darkness: u32 (30)
impl StartSettings {
    pub fn theme_now(&self, can: Can) -> Theme;
    /// Of Start itself, in percent: 100 if it stays solid.
    pub fn opacity_now(&self, can: Can) -> u32;
}
```

- `Frost` gets no new `Default`; `liquid` is set in `TaskbarSettings::default`, and its missing fields are read as Frosted's. Both darkness fields use `model::whole`. Both `theme` fields use `known_theme`.
- `clamp`: `liquid.opacity` to `FROST_OPACITY`, `liquid.corners` to `CORNERS`, darkness to `DARKNESS`.
- `app.rs` gets `fn can(theme: Theme) -> Can` from `overlay::blur_for` and `ui::dark_taskbar`, used at each call. `overlay::blur_for` also asks for Liquid.

- [ ] **Step 1: Write the failing tests**

```rust
const ALL: Can = Can { blur: true, dark: true };

#[test]
fn liquid_keeps_the_adjustments_of_the_layouts() {
    let mut t = TaskbarSettings { theme: Theme::Liquid, ..Default::default() };
    t.dock = Adjust { opacity: 77, corners: 14, space: 3, full: true };
    assert_eq!(t.look_now(ALL), Adjust { opacity: 70, corners: 20, space: 3, full: true });
    t.set_opacity(55, ALL);
    t.set_corners(5, ALL);
    assert_eq!((t.liquid, t.frost, t.dock.opacity), (Frost { opacity: 55, corners: 5 }, Frost::default(), 77));
    t.layout = Layout::Clear;
    assert_eq!((t.theme_now(ALL), t.look_now(ALL).opacity), (Theme::Liquid, 55));
}
#[test]
fn liquid_without_blur_has_the_look_of_the_layout() {
    let can = Can { blur: false, ..ALL };
    let mut t = TaskbarSettings { theme: Theme::Liquid, ..Default::default() };
    assert_eq!((t.theme_now(can), t.look_now(can)), (Theme::Liquid, t.dock));
    t.set_corners(4, can);
    assert_eq!((t.dock.corners, t.liquid.corners), (4, 20));
}
#[test]
fn dark_is_solid_and_needs_dark_mode() {
    let mut t = TaskbarSettings { theme: Theme::Dark, ..Default::default() };
    t.dock.opacity = 60;
    assert_eq!((t.theme_now(ALL), t.look_now(ALL).opacity, t.darkness), (Theme::Dark, 100, 30));
    let light = Can { dark: false, ..ALL };
    assert_eq!((t.theme_now(light), t.look_now(light)), (Theme::Plain, t.dock));
}
#[test]
fn an_unknown_theme_is_plain() {
    let t: TaskbarSettings = serde_json::from_str(r#"{"on":true,"theme":"Glitter","darkness":99.0}"#).unwrap();
    assert_eq!((t.on, t.theme), (true, Theme::Plain));
}
// start_menu.rs
#[test]
fn how_solid_start_is() {
    let now = |theme, can| StartSettings { theme, darkness: 45, ..Default::default() }.opacity_now(can);
    let no_blur = Can { blur: false, dark: true };
    assert_eq!([now(Theme::Dark, ALL), now(Theme::Liquid, ALL), now(Theme::Frosted, ALL), now(Theme::Outline, ALL)], [55, 80, 80, 100]);
    assert_eq!([now(Theme::Dark, no_blur), now(Theme::Liquid, no_blur)], [55, 100]);
}
```

  Also extend the two tests about values out of range with `liquid` (opacity 100 to 90, corners 99 to 20) and darkness (5 to 20, 99 to 60).

- [ ] **Step 2: Run** `cargo test --lib taskbar` and `cargo test --lib start_menu`. Expected: they do not compile.
- [ ] **Step 3: Implement.** Existing matches on `Theme` treat the two new ones as Plain until Tasks 3 to 6.
- [ ] **Step 4: Run** both again. Expected: PASS.
- [ ] **Step 5: Commit** `feat: settings for Dark and Liquid`

### Task 2: Windows' dark mode

**Files:** Create `src/dark_mode.rs`; modify `src/lib.rs`, `src/model.rs`, `src/win/registry.rs`, `src/win/app.rs`, `src/win/uninstall.rs`. Tests in `dark_mode.rs` and `uninstall.rs`.

**Interfaces — Produces:**

```rust
// src/dark_mode.rs
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DarkMode {
    /// Saved before Windows is switched to dark, so a crash can be undone.
    pub before: Option<Before>,
    /// The user went back to light while Dark was on. Until they choose Dark again.
    pub declined: bool,
}
/// Some: write this, or remove the value.
pub type Change = Option<Option<u32>>;
impl DarkMode {
    /// Dark begins to be used.
    pub fn enter(&mut self, current: Option<u32>) -> Change;
    /// It is used nowhere any more. Leaves alone what the user has chosen meanwhile.
    pub fn leave(&mut self, current: Option<u32>) -> Change;
    /// Windows tells of a change while Dark is used. True: the user has chosen light.
    pub fn noticed(&mut self, current: Option<u32>) -> bool;
}
// model.rs: Settings gets pub dark_mode: DarkMode
// registry.rs
pub fn light_taskbar() -> Option<u32>;                       // SystemUsesLightTheme
pub fn set_light_taskbar(to: Option<u32>) -> io::Result<()>; // and tells all windows
```

- 0 is dark; 1 and a missing value are light. `Before` is the one in `taskbar.rs`.
- `App` gets `dark_entered: bool` and `fn update_dark_mode(&mut self)`, built like `align_taskbar`: saved first, then written; on an error the record is put back and the tray tells "Windows could not be switched to dark mode: {e}". Wanted is: the taskbar or Start is switched on with `Theme::Dark`, not `declined`. In high contrast it returns without doing anything.
- A record left by a crash, while Dark is not wanted any more: `leave` at the start of the program, although `dark_entered` is false. Closed in high contrast, the record stays in the file and the next start outside of it gives the value back. The uninstaller gives it back in high contrast too.
- Order: entering runs before `update_taskbar` and `update_start_menu`, leaving after both have let go. Called from `change_taskbar`, `change_start_menu`, at the start of the program and when Paddock closes.
- Where `WM_REFRESH` refreshes the colors: if `dark_entered` and not in high contrast, `noticed`; if true, save, `dark_entered = false`, and update both themes and the settings window.
- `declined` is cleared by `Change::TaskbarTheme(Dark)`, `Change::StartTheme(Dark)`, and by `Taskbar(true)` or `StartMenu(true)` while that page has Dark. The settings window therefore sends the theme also when Dark is pressed again while it is already chosen and not shown (`settings_window.rs:727` and `:731` skip that now).
- The broadcast is a `SendMessageTimeoutW` as in Task 0, on a thread of its own while Paddock runs, and waited for when it closes, crashes or is removed.
- After a crash: a static record as `taskbar::note_alignment` has it, and the same undoing beside `start_menu::restore()` in the panic hook. The uninstaller does it beside the alignment.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn light_is_switched_and_given_back() {
    let mut m = DarkMode::default();
    assert_eq!(m.enter(Some(1)), Some(Some(0)));
    assert_eq!((m.before, m.leave(Some(0)), m), (Some(Before::Value(1)), Some(Some(1)), DarkMode::default()));
    assert_eq!((m.enter(None), m.leave(Some(0))), (Some(Some(0)), Some(None)));
}
#[test]
fn dark_already_is_left_alone() {
    let mut m = DarkMode::default();
    assert_eq!((m.enter(Some(0)), m.leave(Some(0)), m), (None, None, DarkMode::default()));
}
#[test]
fn the_user_has_the_last_word() {
    let mut m = DarkMode::default();
    m.enter(Some(1));
    assert!(!m.noticed(Some(0)));
    assert!(m.noticed(Some(1)));
    assert_eq!((m, m.leave(Some(1))), (DarkMode { before: None, declined: true }, None));
}
#[test]
fn a_crash_is_undone_from_what_was_saved() {
    // What the next start finds: it does not take its own dark for the user's.
    let mut m = DarkMode { before: Some(Before::Value(1)), declined: false };
    assert_eq!((m.enter(Some(0)), m.before), (None, Some(Before::Value(1))));
    assert_eq!(m.leave(Some(0)), Some(Some(1)));
}
```

  In `uninstall.rs`: `dark_mode_is_given_back`, with a saved 1 and a current 0, then with a current 1. In `model.rs`: old settings load with `DarkMode::default()`.

- [ ] **Step 2: Run** `cargo test --lib dark_mode`. Expected: does not compile.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test`. Expected: PASS.
- [ ] **Step 5: Commit** `feat: Windows' dark mode for the Dark theme`

### Task 3: Painting

**Files:** Modify `src/taskbar_theme.rs`, `src/start_menu.rs`. Tests in both.

**Interfaces — Produces:**

```rust
pub struct Drawing { /* as before, and */ pub dark: bool, pub darkness: u32, /// Of Liquid's light, in radians. 0 is at rest.
    pub turn: f32 }
/// Parts at an edge of the screen reach past it, so that no line shows there. For Dark and Liquid.
pub fn beyond(theme: Theme, parts: &[Shape], bar: Rect, screen: Rect, dpi: u32) -> Vec<Shape>;
/// How much smaller a blurred window has to be, whose corners Windows rounds by 8 at most.
pub fn blur_inset(radius: i32, dpi: u32) -> i32;
// start_menu.rs: drawing_of takes a Drawing without parts in place of theme, accent and dpi
pub fn drawing_of(look: Drawing, panel: Rect, work: Rect) -> (Drawing, Rect, Rect);
```

- `line_width`: Dark 1, Liquid 2 (only Start's line outside the panel uses it). `room`: as Outline.
- `beyond`: a side of a part that lies on that side of the taskbar, where the taskbar also lies on the screen's edge, moves out by 12. All other parts are returned as they are.
- `blur_inset` = `ceil(0.293 * (radius - scale(8)))`, never below 0.
- Dark: every pixel inside is black with `darkness`, and the line lies over it: white at 16 %.
- Liquid, for a pixel at `d` (0 at the edge, negative inside), normal `n`, light `L` at the angle -2.2 + `turn` (y points down):

```
dot   = n · L
glint = max(dot, 0)³ + 0.55 · max(-dot, 0)³
t     = clamp(1 + d / 8, 0, 1)
edge  = inside(d) - inside(d + 1.2)
white = min(1, edge · (0.18 + 0.7 · glint) + 0.22 · t³ · glint + sheen)
black = t² · (dark ? 0.16 : 0.10) · max(0, 1 - 1.2 · |dot|)
alpha = white + black · (1 - white);  color = white;  both times inside(d)
```

  `sheen` is 0.05 at the top of the part and 0 at its bottom, and 0 with Start, whose part covers the panel. 8 and 1.2 are at 96 DPI.
- `distance` also gives the normal, from the same branches. Use `Sheet::change` with the straight stretch beginning at `max(radius, 8)`, so the middle is copied and not computed.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn dark_covers_its_part_and_nothing_else()
// Dark, darkness 30, part 100 x 44 at (10, 2), radius 0: (60, 24) is [0, 0, 0, 76] or 77; (9, 24) is [0; 4];
// (60, 2) is lighter than (60, 24) and has more alpha; with darkness 60 (60, 24) has alpha 153
#[test] fn the_light_comes_from_the_upper_left()
// Liquid, radius 20, dark: alpha at (60, 2) > at (60, 45) > at (60, 24); color at (10, 24) > at (109, 24)
#[test] fn half_a_turn_moves_the_light_to_the_other_side() // turn PI: (60, 45) is brighter than (60, 2)
#[test] fn light_mode_has_a_fainter_shade() // sum of alpha with dark: false is less than with dark: true, same turn
#[test] fn nothing_is_drawn_at_the_edge_of_the_screen() {
    let (bar, screen) = (Rect { x: 0, y: 1032, w: 1920, h: 48 }, Rect { x: 0, y: 0, w: 1920, h: 1080 });
    let whole = parts_or_whole(&[], bar);
    assert_eq!(beyond(Theme::Liquid, &whole, bar, screen, 96)[0].rect, Rect { x: -12, y: 0, w: 1944, h: 60 });
    assert_eq!(beyond(Theme::Outline, &whole, bar, screen, 96), whole);
    let dock = drawing(Theme::Dark, 14).parts;
    assert_eq!(beyond(Theme::Dark, &dock, bar, screen, 96), dock);
}
#[test] fn blur_fits_into_round_corners() {
    assert_eq!([0, 8, 14, 20].map(|r| blur_inset(r, 96)), [0, 0, 2, 4]);
    assert_eq!(blur_inset(25, 120), 5);
}
```

  Extend `every_pixel_is_premultiplied` with both themes, both modes and `turn` 0 and 1, and `a_long_part_looks_as_if_every_pixel_was_computed` with Liquid. In `start_menu.rs`: with Dark, the part is the panel and 1 around it; with Liquid 2 around it and a radius of 10.

- [ ] **Step 2: Run** `cargo test --lib taskbar_theme`. Expected: does not compile.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test`. Expected: PASS, and no expected value of the older themes has changed.
- [ ] **Step 5: Commit** `feat: draw Dark and Liquid`

### Task 4: On the taskbar, and how Liquid moves there

**Files:** Modify `src/motion.rs`, `src/taskbar.rs`, `src/win/taskbar.rs`, `src/win/taskbar_theme.rs`, `src/win/app.rs`.

**Interfaces — Produces:**

```rust
// motion.rs
pub const FLOW_MS: u64 = 400;
/// How far past its goal something is that swings, as a part of its way: 0 for the first 150 ms and from `FLOW_MS` on.
pub fn swing(passed: u64) -> f64;
// taskbar.rs
/// The shapes of Liquid, `passed` milliseconds after they have begun to move.
pub fn flow(pairs: &[(Shape, Shape)], passed: u64, bar: (i32, i32), dpi: u32) -> Vec<Shape>;
// win/taskbar.rs: Goal gets pub flow: bool, from Wanted.theme
// win/taskbar_theme.rs: Style gets pub darkness: u32
```

- `swing`: with s = passed / 1000, `1 - e^(-10.8 s) · (cos 14.4 s + 0.75 sin 14.4 s) - 1`, and nothing below 0. Highest: 0.095 at 218 ms.
- `flow`, for each end along the taskbar: outward `from + way · ease(passed, SHAPE_MS) + min(way · swing, 6)`; inward `ease(passed, 320)`. The swing ends at half of the gap to the next goal shape, and at the end of the taskbar. Across: thinner on both sides by `THINNER · sin(PI · passed / 200)` up to 200 ms, if the part gets longer by 16 or more. `THINNER` is 2. From `FLOW_MS` on the goals exactly. Shapes without size are left out, as in `between`.
- `Moving::step`: with `flow` the movement lasts `FLOW_MS` and uses `flow`, otherwise all as now. `at_once` and a movement without animations are not touched.
- `Over::update`: parts go through `beyond`; for Dark and Liquid without blur there are no blur windows, in Clear neither. `place_blurs` makes each window smaller by `blur_inset` on all sides. The theme thread is told whether there is blur by `Style.blur: bool`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_swing_comes_after_the_way_and_ends() {
    assert_eq!([0, 100, 150, 400, 9000].map(swing), [0.0; 5]);
    assert!((0.09..0.1).contains(&swing(218)));
    assert!((0..1000).all(|t| swing(t) >= 0.0));
}
const fn tile(x: i32, w: i32) -> Shape { Shape { rect: Rect { x, y: 2, w, h: 44 }, radius: 20, key: 0 } }
#[test]
fn an_end_that_moves_outward_is_never_behind_today() {
    let pairs = [(tile(800, 300), tile(778, 344))];
    for t in 0..=450 {
        let (new, old) = (flow(&pairs, t, BAR, 96)[0].rect, between(&pairs, ease(t, SHAPE_MS))[0].rect);
        assert!(new.x <= old.x && new.x + new.w >= old.x + old.w, "{t}");
        assert!(new.x >= 778 - 6 && new.y <= 4 && new.h >= 40, "{t}");
    }
    assert!((150..400).any(|t| flow(&pairs, t, BAR, 96)[0].rect.x < 778));
    assert_eq!(flow(&pairs, 400, BAR, 96), [tile(778, 344)]);
}
#[test]
fn what_gets_shorter_never_goes_inside_its_goal() // (778, 344) to (800, 300): at every t x <= 800 and the end >= 1100, h always 44
#[test]
fn a_swing_stays_away_from_its_neighbour_and_the_ends() // goals ending at 1000 and beginning at 1004: never past 1002; a goal at x 2 never below 0
#[test]
fn a_new_goal_goes_on_from_where_it_is() // three goals 120 ms apart, each from the last result: x never moves by more than 30 in 10 ms, and never inside the goal once it was outside
```

  `win/taskbar.rs`, pure: `only_liquid_flows` (`Goal.flow` from a `Wanted` with each theme, and false with `smooth: false`). `win/taskbar_theme.rs`, ignored, with its stand-in taskbar: `liquid_has_blur_inside_its_corners` (radius 20: blur windows are 4 smaller on each side; with `blur: false` there are none) and `dark_has_one_window_and_takes_no_clicks`.

- [ ] **Step 2: Run** `cargo test --lib motion taskbar` as two commands. Expected: they do not compile.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test`, then `cargo test --lib -- --ignored liquid_has dark_has`. Expected: PASS.
- [ ] **Step 5: On film**, after asking for the user's Paddock to be closed: Dock and Clear on every monitor, open and close programs, three at once. Expected: no icon and no underline is cut, and edge and shape are never more than a frame apart.
- [ ] **Step 6: Commit** `feat: Dark and Liquid on the taskbar`

### Task 5: On the Start menu

**Files:** Modify `src/start_menu.rs`, `src/win/start_menu.rs`, `src/win/app.rs`.

**Interfaces — Produces:**

```rust
pub const LIGHT_MS: u64 = 520;
impl Seen {
    /// Of Liquid's light, in radians: from -2 PI to 0. 0 before the panel stands, and once it has run since Start was opened.
    pub fn turn(&self, now: u64, smooth: bool) -> f32;
    /// As before. `light`: also while Liquid's light runs.
    pub fn next(&self, now: u64, smooth: bool, light: bool) -> Option<u64>;
}
// win/start_menu.rs: Style gets pub darkness: u32, pub blur: bool. Style.opacity is `opacity_now`, 100 if Start stays solid
```

- `Stage::frosted()` is split: `fades()` (opacity below 100: Frosted, Dark, Liquid with blur) decides about `can_fade`, `fade_start` and `restore_one`; `blurs()` (Frosted, Liquid with blur) about the blur window.
- Dark: its window is shown at full strength before Start's opacity goes down, so nothing behind shows through. When Start closes, it is made solid before that window goes, as with the blur.
- `turn` uses `ease(passed, LIGHT_MS)`. It runs from the moment the panel stands. Going from Start to the search results and back keeps its time; only `Hidden(Search)` or `Left` let it run again. Its start is kept apart from `stands`, which typing sets anew. `next` asks for its steps only with `light`, which is true for Liquid alone.
- While it runs, the same picture (`Layer`) is painted again and shown; it is kept only for that time. The place of the panel is not asked again for that.

- [ ] **Step 1: Write the failing tests:** `the_light_runs_once_each_time_start_opens`

```rust
let mut s = Seen::new();
s.note(Shown(Search), 0);
assert_eq!(s.turn(100, true), 0.0);
s.note(Moved(Start), 200);
assert!((s.turn(200, true) + TAU).abs() < 0.01 && s.turn(300, true) > s.turn(210, true));
assert_eq!((s.next(400, true, true), s.next(400, true, false)), (Some(400), None));
assert_eq!((s.turn(720, true), s.next(720, true, true)), (0.0, None));
// The user types, and goes back.
s.note(Hidden(Start), 800);
s.note(Shown(Start), 900);
assert_eq!(s.turn(1300, true), 0.0);
s.note(Hidden(Search), 2000);
s.note(Shown(Search), 3000);
assert!(s.turn(3310, true) < -1.0);
assert_eq!(s.turn(3310, false), 0.0);
```

  Ignored, with the real Start: extend `start_is_solid_again_after_frosted` with Dark at 30 (opacity 178 on both windows, no blur window, one drawing) and Liquid at 80, each also closed 250 ms after opening: after 100 ms 255 and no window of ours.

- [ ] **Step 2: Run** `cargo test --lib start_menu`. Expected: does not compile.
- [ ] **Step 3: Implement.** Other themes must ask for no step that they did not ask for before.
- [ ] **Step 4: Run** `cargo test`, and after asking the user the ignored ones `cargo test --lib -- --ignored start_is_solid`. Expected: PASS.
- [ ] **Step 5: Commit** `feat: Dark and Liquid on the Start menu`

### Task 6: The settings pages

**Files:** Modify `src/win/settings_window.rs`, `src/win/ui.rs`, `src/win/app.rs`.

- `THEMES` gets 508 "Dark" and 509 "Liquid", `START_THEMES` 545 and 546, accessible names like the others. `theme_place(i)`: x + i * 78, w 70.
- `Change` gets `TaskbarDarkness(u32)` and `StartDarkness(u32)`. `Values` gets `darkness`, `start_darkness` and `dark_mode: bool` (`ui::dark_taskbar()`).
- Sliders 207 "Darkness" ("Taskbar: darkness, in percent") before the taskbar's Opacity and 208 ("Start menu: darkness, in percent") before Start's, range `DARKNESS`, step 10. Which ones show is a function of `Values`:

| Chosen | Taskbar | Start |
|---|---|---|
| Dark | Darkness in place of Opacity, the rest as the layout | Darkness |
| Liquid, blur | Opacity 40 to 90, corners 0 to 20 in Clear and Dock | Opacity |
| Liquid, no blur | As without a theme | None |

  Darkness also shows while Dark is chosen but Windows is light.
- Notes, in this order, each only while the page is switched on:

| When | Text |
|---|---|
| Dark, Windows is light | "Dark needs Windows' dark mode. Press Dark again to turn it on." |
| Dark | "Darkness reaches the icons and text too. Windows is in dark mode meanwhile." |
| Liquid, no blur because of transparency | "Without Transparency effects in Windows, Liquid shows only its edge." |
| Liquid, blur refused | "This version of Windows does not allow blur, so Liquid shows only its edge." |
| Liquid in Clear | "In Clear, Liquid has no blur." |

- `draw_theme`: Dark is a black bar with a thin lighter line; Liquid has Frosted's stripes behind, a bar with round ends, light along its upper edge and a little at the lower right.

- [ ] **Step 1: Write the failing tests:** extend `every_theme_can_be_chosen_once` to six, the two tests that everything fits (six places, 8 apart, last one ends with the row; every layout with every theme ends above the note), and the slider and switch tests. New: `the_sliders_follow_the_theme` and `the_notes_tell_about_dark_and_liquid`, one assertion for each row of both tables.
- [ ] **Step 2: Run** `cargo test --lib settings_window`. Expected: FAIL.
- [ ] **Step 3: Implement.** The fixed `THEMES[3]` and `(0..4)` go by the length of the list.
- [ ] **Step 4: Run** `cargo test`. Expected: PASS. Look at both pages in a test copy at 100 % and 125 %, in light and dark: no label or note is cut, and Tab and arrow keys reach all six.
- [ ] **Step 5: Commit** `feat: choose Dark and Liquid in the settings`

### Task 7: Last checks and documents

- [ ] **Step 1: By hand**, after asking for the user's Paddock to be closed: both themes with Classic, Clear and Dock and with Start, on every monitor; a program in full screen while Liquid swings; the taskbar at another edge and one that hides itself; Fade with both; typing and closing while the light runs; exit and end by force in the middle.
- [ ] **Step 2: Ask the user**, then: light mode with Liquid; light mode with Dark (switch, choose light meanwhile, restart Paddock, press Dark again, exit, end by force and start again, the uninstaller in Windows Sandbox); "Transparency effects" off; "Animation effects" off. Undo each.
- [ ] **Step 3: Measure** in a test copy, Dock on the widest monitor: private memory and processor time over 30 s at rest with Plain, Frosted, Dark and Liquid; processor time of 20 swings and of Start opened 20 times with Liquid, divided by 20; memory two seconds afterwards. Limits: 0 ms at rest, 50 ms, 60 ms, 0.2 MB more than Frosted at rest, and at most 1 MB more than Plain. Tell the user about more.
- [ ] **Step 4: Documents.**
  - README: the features line, both tables, the measured table, limits (Dark darkens icons and text, Liquid bends nothing and has no blur in Clear), and under "If something goes wrong": "**Windows stays in dark mode.** This can happen if Paddock was ended by force. Start Paddock again and choose Exit, or choose the mode in Windows Settings > Personalization > Colors." The sentence that Windows' color stays gets the exception of Dark.
  - `docs/release-check.md`: item 26 with the checks of steps 1 and 2, and a table of results with what was not checked.
  - `docs/releases/1.2.0.md`: both themes, their limits, and "Before you go back to 1.1.1 or older, choose another theme than Dark or Liquid. Otherwise it starts without your fences and keeps your settings as `settings.damaged-1.json`." The version in `Cargo.toml` stays: more features may come first.
  - The spec, where something turned out differently.
- [ ] **Step 5: Run** `cargo test`, clippy and `installer\build.ps1`. Expected: clean.
- [ ] **Step 6: Commit** `docs: Dark and Liquid`

Then one fresh review of the whole branch, and fixes with a failing test first.
