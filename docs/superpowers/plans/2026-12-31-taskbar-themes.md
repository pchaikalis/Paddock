# Taskbar Themes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Three themes for the Windows taskbar (Outline, Floating, Frosted) next to Plain, and a switch that fades the taskbar while it is not in use.

**Architecture:** Paddock draws in its own click-through windows right above (line, shadow, light edge) and right below (blur) each real taskbar. One new thread, "theme", owns all of them and pumps messages; the threads that set the taskbar's shape send it each shape they set. The same thread fades. Pure rules live apart from Windows.

**Tech Stack:** Rust stable (MSVC), edition 2024; `windows` 0.101. No new dependencies.

**Spec:** [2026-12-31-taskbar-themes-design.md](../specs/2026-12-31-taskbar-themes-design.md)

## Global Constraints

- Nothing runs inside Explorer. `SetWindowCompositionAttribute` only on Paddock's own window; loaded with `GetProcAddress`, and if it is missing or refuses, Frosted is Plain and the settings say so.
- Outline: line of 2 in `Look::accent`. Floating: shadow 14 wide, moved down by 3, and a light edge of 1. Frosted: blur and a light edge of 1. All at 96 DPI, scaled.
- Frosted: Classic and Dock only (Clear shows Plain); own opacity 40 to 90 %, at first 70; corners 0, 4 or 8, at first 8. The adjustments of the layouts are never overwritten by it.
- Fading: to 35 % within 300 ms, one second after the last use; back within 150 ms; 5 seconds back when a program asks for attention. If the user's opacity is below 35 %, it is not raised.
- Animations off in Paddock or Windows: no fade in steps, only the change.
- High contrast: no theme, no fading. Transparency effects off: Frosted is Plain.
- Plain without fading: the theme thread does not exist.
- No timer while nothing changes. At most 1 MB more private memory with three monitors, measured; more is reported to the user before anything is merged.
- Off by default: theme Plain, fading off. Old settings files load unchanged.
- **Trap:** a window owned by Explorer's taskbar ties the two threads' input together. So if owned windows are used at all, their thread does nothing that can wait: no UI Automation, no files, no message to Explorer that waits.
- **Trap:** the blur ignores window regions. One window per part, with corners from `DWMWA_WINDOW_CORNER_PREFERENCE` (1, 3 and 2 for 0, 4 and 8).
- **Trap:** a full-screen program takes "topmost" from the taskbar, not from our windows.
- **Trap:** a second Paddock on this PC needs the known patches (`mk.sh`); never run `--uninstall` or `--close` with one. Two Paddocks both shape the real taskbar, so the user's own is closed for live tests, after asking.
- Ask the user before closing or replacing their Paddock, restarting Explorer, and changing light mode or transparency. High contrast is not switched on this PC.
- Sources are CRLF in the working tree. Every task ends with `cargo test` and `cargo clippy --all-targets -- -D warnings` clean.

## Review Focus

1. A game or film in full screen starts while a button is sliding, or on the second monitor: no line, shadow or blur is over it, and all return afterwards. (Task 4)
2. The taskbar is faded and Start is opened with the Windows key, or a notification area window is open: it stays back as long as that is open. (Tasks 2, 5)
3. The user switches from Frosted to another theme or layout and back: their Dock corners and opacity are what they were. (Task 1)
4. Paddock closes, crashes or is ended while the taskbar is faded: opacity is normal on every way out that shape is, and after a forced end at the next start. (Task 5)
5. Two monitors side by side with different scaling: a shadow at the edge does not reach onto the other one, and sizes fit each. (Tasks 3, 4)

## File Structure

| File | Change |
|---|---|
| `src/taskbar.rs` | `Theme`, `Frost`, `fade` in the settings; which adjustments count |
| `src/taskbar_theme.rs` (new) | Pure rules: what to draw for a theme, its pixels, when to fade |
| `src/lib.rs` | The module |
| `src/win/taskbar_theme.rs` (new) | The thread and its windows: line, shadow, blur, order, fading |
| `src/win/taskbar.rs` | Sends each shape it sets; leaves opacity to the theme thread while that fades |
| `src/win/mouse.rs` | Tells when the mouse enters or leaves a taskbar |
| `src/win/app.rs` | Changes, values, colors, start and stop |
| `src/win/settings_window.rs`, `src/win/ui.rs` | Theme buttons with drawings, the switch, notes, new places |
| `README.md`, `docs/release-check.md`, `docs/releases/1.1.0.md` | What it does, its limits, measurements |

The rules get their own file instead of growing `src/taskbar.rs`, which the spec had named.

---

### Task 0: The checks that are still open

Throwaway scripts in the scratchpad (`th/th.ps1` has the windows); nothing is committed but the result. Everything is undone, and region, style and opacity are compared before and after.

- [ ] **Step 1: Owned or not.** Draw Outline and Frosted once with the taskbar as owner and once without. Click the taskbar, a button, the clock; open Start and a tray window; open and close a full-screen window. On each notice of a new foreground window, put them beside the taskbar again.
      Expected: a table of what is above what. **Decision:** without an owner if the order is right within 100 ms every time; otherwise with one.
- [ ] **Step 2: Attention.** A hidden top-level window with `RegisterShellHookWindow`; another program calls `FlashWindowEx`.
      Expected: `HSHELL_FLASH` (0x8006) arrives with the window's handle.
- [ ] **Step 3: Second monitor, 125 %.** Outline and Frosted there.
      Expected: line and blur fit the shape to the pixel.
- [ ] **Step 4: Blur without region.** Classic: one blurred window of the whole taskbar. Dock: one for each part, corners 0, 4 and 8.
      Expected: nothing of the blur shows outside the taskbar's shape.
- [ ] **Step 5: Record** the results in the spec under "What was tried", and correct this plan where they contradict it. Commit: `docs: remaining checks for the taskbar themes`.

Light mode is checked in Task 7, because it changes the user's whole desktop. Drawing while buttons slide needs the real code, so it is checked in Task 4. If a check fails, stop and tell the user; no silent workaround.

### Task 1: Settings and rules for the adjustments

**Files:** Modify `src/taskbar.rs`. Tests in the same file.

**Interfaces — Produces:**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Theme { #[default] Plain, Outline, Floating, Frosted }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frost { pub opacity: u32, pub corners: i32 }   // 70, 8
pub const FROST_OPACITY: (u32, u32) = (40, 90);

// TaskbarSettings gets: pub theme: Theme, pub frost: Frost, pub fade: bool
impl TaskbarSettings {
    /// What shows: Frosted is Plain in Clear, and wherever `blur` is not possible.
    pub fn theme_now(&self, blur: bool) -> Theme;
    /// The adjustments that count now. In Frosted, opacity and corners are those of `frost`.
    pub fn look_now(&self, blur: bool) -> Adjust;
    pub fn set_opacity(&mut self, n: u32, blur: bool);   // goes to frost or to the layout
    pub fn set_corners(&mut self, n: i32, blur: bool);   // the same
}
/// 0, 4 or 8, whichever is nearest; 2 becomes 4, 6 becomes 8, more than 8 becomes 8.
pub fn frost_corners(n: i32) -> i32;
```

`now()` and `now_mut()` stay for the layout's own values. `frost.opacity` uses `crate::model::whole` like the others.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn frosted_keeps_the_adjustments_of_the_layouts() {
    let mut t = TaskbarSettings { on: true, theme: Theme::Frosted, ..Default::default() };
    t.dock = Adjust { opacity: 77, corners: 14, space: 3, full: true };
    assert_eq!(t.look_now(true), Adjust { opacity: 70, corners: 8, space: 3, full: true });
    t.set_opacity(55, true);
    t.set_corners(5, true);
    assert_eq!((t.frost, t.dock.opacity, t.dock.corners), (Frost { opacity: 55, corners: 4 }, 77, 14));
    t.theme = Theme::Outline;
    assert_eq!(t.look_now(true), t.dock);
}

#[test]
fn frosted_is_plain_where_it_is_not_possible() {
    let mut t = TaskbarSettings { theme: Theme::Frosted, layout: Layout::Clear, ..Default::default() };
    assert_eq!((t.theme_now(true), t.look_now(true)), (Theme::Plain, t.clear));
    t.layout = Layout::Dock;
    assert_eq!((t.theme_now(true), t.theme_now(false)), (Theme::Frosted, Theme::Plain));
    t.set_opacity(60, false);
    assert_eq!((t.dock.opacity, t.frost.opacity), (60, 70));
}

#[test]
fn settings_without_a_theme_are_plain_and_wrong_ones_are_brought_into_range() {
    let t: TaskbarSettings = serde_json::from_str(r#"{"on":true}"#).unwrap();
    assert_eq!((t.theme, t.frost, t.fade), (Theme::Plain, Frost { opacity: 70, corners: 8 }, false));
    let mut t: TaskbarSettings = serde_json::from_str(r#"{"frost":{"opacity":100.0,"corners":7}}"#).unwrap();
    t.clamp();
    assert_eq!(t.frost, Frost { opacity: 90, corners: 8 });
}
```

- [ ] **Step 2: Run** `cargo test --lib taskbar`. Expected: does not compile, `Theme` not found.
- [ ] **Step 3: Implement** the types and functions above; `clamp` also covers `frost`.
- [ ] **Step 4: Run** `cargo test --lib taskbar`. Expected: PASS.
- [ ] **Step 5: Commit** `feat: settings for taskbar themes`.

### Task 2: Rules for drawing and fading

**Files:** Create `src/taskbar_theme.rs`; modify `src/lib.rs`. Tests in the same file.

**Interfaces — Consumes:** `Theme`, `Shape` from `crate::taskbar`; `Rect`, `scale` from `crate::layout`. **Produces:**

```rust
pub const REACH: i32 = 14;   // of the shadow, 96 DPI

/// What one taskbar's window above it shows, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing { pub theme: Theme, pub parts: Vec<Shape>, pub accent: [u8; 3], pub dpi: u32 }

/// Where that window goes on the screen: the taskbar, for Floating larger by the shadow,
/// but never past its monitor.
pub fn room(theme: Theme, bar: Rect, screen: Rect, dpi: u32) -> Rect;
/// Premultiplied BGRA, `at.w * at.h * 4` bytes. `bar`: the taskbar's place, to which the parts belong.
pub fn paint(d: &Drawing, bar: Rect, at: Rect, pixels: &mut [u8]);
/// In Classic there are no shapes: the whole taskbar, without corners.
pub fn parts_or_whole(shapes: &[Shape], bar: Rect) -> Vec<Shape>;

/// Why a taskbar is in use now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Use { pub mouse: bool, pub open: bool }

/// The fading of one taskbar. Times are milliseconds since any fixed moment.
pub struct Fade { /* private */ }
impl Fade {
    pub fn new(now: u64) -> Fade;                    // in use until now
    pub fn note(&mut self, u: Use, now: u64);
    pub fn attention(&mut self, now: u64);           // back for 5000
    /// Percent of the opacity the user has set, from 0 to 100, 100 being all of it.
    pub fn at(&self, now: u64, floor: u32, smooth: bool) -> u32;
    /// When to look again. None while nothing will change by itself.
    pub fn next(&self, now: u64, smooth: bool) -> Option<u64>;
}
/// 35 of 100, as a part of the user's opacity: `floor_of(100) == 35`, `floor_of(70) == 50`, never above 100.
pub fn floor_of(opacity: u32) -> u32;
/// A window that belongs to the taskbar or that it opens: Start, search, the tray, quick settings.
pub fn belongs_to_taskbar(class: &str, program: &str) -> bool;
```

Pixels come from the signed distance to the rounded rectangle, so edges are smooth: line and light edge lie inside the shape, the shadow only outside. The inner area is empty (alpha 0). Only rows and columns near an edge are computed; the straight stretches between corners are copied.

`belongs_to_taskbar`: classes `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`, `TopLevelWindowForOverflowXamlIsland`, `XamlExplorerHostIslandWindow`; or class `Windows.UI.Core.CoreWindow` of `StartMenuExperienceHost.exe`, `SearchHost.exe` or `ShellExperienceHost.exe`; names without regard to case. Task 0 adds what else it sees.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_line_is_inside_its_part_and_the_middle_stays_free() // Outline, part 100 x 44 at (10, 2), radius 0, 96 DPI:
// alpha 255 in accent at (10, 20) and (11, 20); alpha 0 at (9, 20), (12, 20) and (60, 24)
#[test]
fn a_line_has_soft_round_corners() // radius 8: alpha 0 at the part's corner pixel, some pixel with 0 < alpha < 255
#[test]
fn a_shadow_fades_outward_and_is_not_under_the_part() // Floating, below the part: strictly less from row to row, 0 past REACH + 3; middle of the part 0
#[test]
fn every_pixel_is_premultiplied() // each color <= alpha, for all three themes, white accent
#[test]
fn the_shadow_stays_on_its_monitor() {
    let (screen, bar) = (Rect { x: 0, y: 0, w: 1920, h: 1080 }, Rect { x: 0, y: 1032, w: 1920, h: 48 });
    assert_eq!(room(Theme::Floating, bar, screen, 96), Rect { x: 0, y: 1021, w: 1920, h: 59 });
    assert_eq!(room(Theme::Outline, bar, screen, 96), bar);
}
#[test]
fn it_fades_a_second_after_the_last_use_and_comes_back_faster() {
    let mut f = Fade::new(0);
    let at = |f: &Fade, t| f.at(t, 35, true);
    assert_eq!((at(&f, 999), at(&f, 1300)), (100, 35));
    assert!((36..100).contains(&at(&f, 1150)));
    assert_eq!(f.next(2000, true), None);
    f.note(Use { mouse: true, open: false }, 2000);
    assert_eq!((at(&f, 2150), f.next(9000, true)), (100, None));
    f.note(Use::default(), 9000);
    assert_eq!((at(&f, 9999), at(&f, 10_300)), (100, 35));
}
#[test]
fn it_turns_around_from_where_it_is() // use begins at 1150 in the middle of fading: no jump, never darker again
#[test]
fn an_open_menu_and_a_call_for_attention_hold_it() // open: 100 after 60 s; attention(0): 100 at 5900, 35 at 6300
#[test]
fn without_animations_it_only_changes() // smooth false: 100 at 999, 35 at 1000
#[test]
fn it_never_makes_the_taskbar_more_solid() { assert_eq!((floor_of(100), floor_of(70), floor_of(35), floor_of(20)), (35, 50, 100, 100)); }
#[test]
fn windows_of_the_taskbar_are_known() // each name above, one in other case; not "Chrome_WidgetWin_1", not a CoreWindow of another program
```

  The shadow is moved down by 3, so above the taskbar it reaches 14 - 3 = 11: hence `y: 1021`.

- [ ] **Step 2: Run** `cargo test --lib taskbar_theme`. Expected: does not compile.
- [ ] **Step 3: Implement.** Use `motion::ease` for the fade.
- [ ] **Step 4: Run** the same. Expected: PASS.
- [ ] **Step 5: Commit** `feat: rules for drawing and fading the taskbar themes`.

### Task 3: The theme thread and its windows

**Files:** Create `src/win/taskbar_theme.rs`; modify `src/win/mod.rs`, `Cargo.toml` only if a feature of `windows` is missing.

**Interfaces — Consumes:** Task 2. **Produces:**

```rust
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style { pub theme: Theme, pub accent: [u8; 3], pub corners: i32, pub opacity: u32, pub fade: bool, pub smooth: bool }

/// Can be sent to other threads and cloned; sending never waits.
#[derive(Clone)]
pub struct Themes { /* channel and the thread's id */ }
impl Themes {
    pub fn start(s: Style) -> Option<Themes>;
    pub fn set(&self, s: Style);
    /// The shape a taskbar has from now on; empty for all of it.
    pub fn follow(&self, bar: HWND, shapes: &[Shape]);
    /// Hidden, sliding or unknown: nothing is drawn.
    pub fn hide(&self, bar: HWND);
    pub fn mouse(&self, bar: Option<HWND>);
    /// All windows are gone when this returns, or after one second.
    pub fn stop(&self);
}
/// Transparency effects are on, there is no high contrast, and the function exists.
pub fn blur_possible() -> bool;
```

Windows: class `PaddockTheme`, styles `WS_POPUP`, `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_TOPMOST`, the drawing also `WS_EX_LAYERED`; `WM_NCHITTEST` answers `HTTRANSPARENT`. The picture's memory is released after each `UpdateLayeredWindow` (`paint::Layer`). Blur: state 4, tint from `Look` (dark `0x40302830`, light to be judged by eye). Several `follow` messages waiting for one taskbar count as the last one.

- [ ] **Step 1: Write the failing test** (ignored, on the real screen, its own fake taskbar): a plain topmost window of the test, 800 x 48, stands in for the taskbar. Assert after `follow` with two parts: one drawing right above it in the window order, for Frosted two windows below it with the parts' places; `WindowFromPoint` inside gives the fake taskbar; after `hide` none is visible; after `stop` no window of the class exists.
- [ ] **Step 2: Run** `cargo test --lib -- --ignored theme_windows`. Expected: does not compile.
- [ ] **Step 3: Implement**: the drawing is owned by the taskbar, the blur has no owner (Task 0).
- [ ] **Step 4: Run** the same, then the whole suite. Expected: PASS.
- [ ] **Step 5: Commit** `feat: windows for the taskbar themes`.

### Task 4: Following the real taskbar

**Files:** Modify `src/win/taskbar.rs`, `src/win/taskbar_theme.rs`.

**Interfaces — Consumes:** `Themes`. **Produces:** `Wanted` gets `pub theme: Option<Style>` (None: Plain without fading). `Bars` starts, changes and stops `Themes`; `Mover` and `Goal` get a clone of it.

- Wherever `show(h, shapes)` is called for a wanted shape, `follow` goes out right after it, in `Moving::step` too. `restore` and `crashed` send nothing.
- `hide` for `Bar.strip`, for a hung Explorer and while the shape is unknown.
- `Ask::Set` with only a new `Style` must not make the shape jump: `fresh` stays false then. **Test:** `only_a_new_theme_leaves_the_shape_alone` for a pure `fn only_style(old: &Wanted, new: &Wanted) -> bool`.
- The theme thread hooks `EVENT_SYSTEM_FOREGROUND` of all programs. At each notice, only if its taskbar has gained or lost "topmost": the drawing (owned by the taskbar) gets the same, and without topmost it is put right above the taskbar. The blur (without owner) is put right below if it is not there. Once more 200 ms later, because some programs become full screen only after they are in front.
- A taskbar that is gone (Explorer restarted) loses its windows; `follow` for a new one makes new ones.

- [ ] **Step 1: Write the failing tests:** the one above; and ignored `the_theme_follows_the_real_taskbar`: after `Bars::start` with Outline the drawing's box is the taskbar's box, and after `stop` nothing is left and region and style are as before.
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test`, and after asking for the user's Paddock to be closed `cargo test -- --ignored taskbar`. Expected: PASS.
- [ ] **Step 5: Look at it on film** (as for the layouts): open and close programs while Outline follows in Dock and Clear on all monitors. Expected: the line is never more than one frame away from the shape. A full-screen window, opened during a slide and on the second monitor: nothing over it.
- [ ] **Step 6: Commit** `feat: taskbar themes follow the taskbar`.

### Task 5: Fading

**Files:** Modify `src/win/taskbar_theme.rs`, `src/win/taskbar.rs`, `src/win/mouse.rs`, `src/win/app.rs`.

- While `Style.fade` is on, only the theme thread sets the taskbar's opacity, `opacity * Fade::at / 100`, with the drawing's and the blur window's at the same time; `Worker::check_bar` then leaves `set_opacity` alone. It marks `LAYERED`, so `restore` and `crashed` undo it as now, and changes go through `change`.
- The mouse: `mouse.rs` gets `pub fn watch_taskbars(t: Option<Themes>)`. On each `WM_INPUT` it compares the cursor with the places of the taskbars, which the theme thread keeps in a shared list, and calls `mouse` only on entering or leaving. Without fading it returns at once.
- `open`: at each notice of a foreground window, by `belongs_to_taskbar`; for the taskbar on that window's monitor.
- Attention: `HSHELL_FLASH`, for the taskbars of all monitors.
- Wait with `MsgWaitForMultipleObjects` until `Fade::next`; frames by `steps::next_frame` only while something fades.

- [ ] **Step 1: Write the failing tests:** pure `fn taskbar_at(places: &[(isize, Rect)], x: i32, y: i32) -> Option<isize>` with two monitors, edges and a gap; ignored `fading_is_undone`: with fading on, wait 2 s, opacity is 35 %; `stop`; style as before.
- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** all, with the ignored ones as in Task 4. Expected: PASS.
- [ ] **Step 5: Commit** `feat: fade the taskbar while it is not in use`.

### Task 6: Settings page and app

**Files:** Modify `src/win/app.rs`, `src/win/settings_window.rs`, `src/win/ui.rs`.

- `Change` gets `TaskbarTheme(Theme)` and `TaskbarFade(bool)`; `Values` gets `theme: Theme` (as chosen), `blur: Blur` and `fade: bool`; `adjust` becomes `look_now`. Opacity and corners go through `set_opacity` and `set_corners`.

```rust
/// Whether Frosted can show.
pub enum Blur { Yes, NotInClear, NoTransparency, Refused }
```

- Accent, transparency, light mode and high contrast: `WM_SETTINGCHANGE` and `WM_DWMCOLORIZATIONCOLORCHANGED` lead to a new `Style`, sent only if it differs. In high contrast `theme` is None.
- `LAYOUTS` get ids 501 to 503 as now, themes 504 to 507, "Fade when not in use" ("Stands back until you need it") id 114.
- With Frosted, the opacity slider goes to 90 and the corner slider to 8. The ranges are set again when the theme changes.
- The page gets too long for the window. New places on it at 96 DPI: switch y 54 h 58; layouts y 118 h 72; themes y 196 h 58, four of w 109 with 8 between; slider card y 260; Full width and the fade row below it, 6 apart; one line of note. `SIZE` is (640, 556), which still fits 1080 lines at 175 %. The heading "Theme" in the spec is left out for room; the buttons' accessible names are "Theme: Outline" and so on.
- Notes, one line each: normally "Opacity fades the icons too. Windows sets the color, in Personalization."; Clear with Frosted "Frosted needs Classic or Dock, so Plain is shown."; no transparency "Frosted needs Transparency effects: Settings > Personalization > Colors."; refused "This version of Windows does not allow Frosted, so Plain is shown."; the taskbar cannot be read "Paddock cannot read this taskbar, so it was left as it is."
- `ui::Kind::Theme(Theme)`: a small bar as in `Kind::Layout`, with a line, a shadow, or a lighter bar over two stripes.

- [ ] **Step 1: Write the failing tests:** extend `everything_on_the_taskbar_page_fits` (every layout with every theme, nothing overlaps), `a_switch_shows_and_changes_the_same_setting` and `a_slider_shows_and_changes_the_same_setting`; new `one_theme_is_chosen` and `the_note_says_why_frosted_does_not_show`.
- [ ] **Step 2: Run** `cargo test --lib settings_window`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test`. Expected: PASS. Look at the page in the test copy at 100 % and 125 %: no text is cut, Tab and arrow keys go layouts, themes, sliders, switches.
- [ ] **Step 5: Commit** `feat: choose a taskbar theme in the settings`.

### Task 7: Last checks and documents

**Files:** Modify `README.md`, `docs/release-check.md`, `docs/releases/1.1.0.md`, the spec if something differs.

- [ ] **Step 1: By hand**, with the user's Paddock closed after asking: each theme with each layout; Start, tray, clock, jump lists; full screen on each monitor; a hiding taskbar; turn off, exit, end by force and start again. Compare region, style and opacity before and after.
- [ ] **Step 2: Ask the user**, then check light mode and "Transparency effects" off, and undo both.
- [ ] **Step 3: Measure** private memory and processor time over 30 s at rest and over 30 s of mouse movement: Dock with Plain, then each theme, then fading. Expected: at most 1 MB more, idle close to zero. If not, tell the user.
- [ ] **Step 4: Documents.** README: themes, the switch, limits (no Frosted in Clear, corners, undocumented function, icons fade too), memory. Release notes: the same in short; the line "without blur or shadow" goes. Release check: a new item with these steps, and the results.
- [ ] **Step 5: Run** `cargo test`, clippy and `installer/build.ps1`. Expected: clean, `Paddock-Setup-1.1.0.exe`.
- [ ] **Step 6: Commit** `docs: taskbar themes`.
