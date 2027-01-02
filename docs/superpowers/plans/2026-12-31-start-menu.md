# Start Menu Themes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A settings page "Start menu" with the taskbar's four themes, shown around the Windows Start menu while it is open.

**Architecture:** Pure rules decide when something shows and where. One thread, only while a theme is on, waits for Windows' notices that Start has opened or closed and shows one click-through drawing around the panel, plus one blurred window below it for Frosted. The pixels come from `taskbar_theme::paint`; what makes such windows moves to a module both themes use.

**Tech Stack:** Rust stable (MSVC), edition 2024; `windows` 0.101. No new dependencies.

**Spec:** [2026-12-31-start-menu-design.md](../specs/2026-12-31-start-menu-design.md)

## Global Constraints

- Nothing runs inside Windows' programs. Only Frosted changes Start's windows, only their opacity, only while Start is open.
- Outline: 2 px in `Look::accent`, right outside the panel. Floating: shadow 14, down 3, light edge of 1. Frosted: blur, light edge of 1, opacity 60 to 90 %, at first 80. At 96 DPI, scaled. Panel radius 8.
- The drawing comes in 120 ms once the panel stands, and is gone at once at the first notice of closing. No steps when animations are off in Paddock or Windows.
- Off by default, theme Plain. Independent of the taskbar's settings. Old settings files load unchanged.
- High contrast: nothing. Transparency effects off, or the blur refused: Frosted is Plain and the page says why.
- Off or Plain: the thread does not exist. Start closed: no timer, no processor time. At most 0.5 MB more private memory; more is told to the user before anything is merged.
- **Trap:** the titles "Start" and "Search" are translated. Windows are known by class `Windows.UI.Core.CoreWindow` and program `StartMenuExperienceHost.exe` or `SearchHost.exe`.
- **Trap:** our windows are always below Start, and can lie above the taskbar. So everything is cut to the monitor's work area.
- **Trap:** while the user types, "Start" is cloaked and "Search" stays. That is not closing.
- **Trap:** changing a style of a window of another program waits for it. Only this thread does so, never the main one, and never while the window hangs (`IsHungAppWindow`).
- **Trap:** a second Paddock on this PC needs the known patches (`mk.sh`); never run `--uninstall` or `--close` with one.
- Ask the user before closing or replacing their Paddock, ending Start's programs, and changing light mode, transparency, alignment or auto-hide. High contrast is not switched on this PC.
- Sources are CRLF in the working tree. Every task ends with `cargo test` and `cargo clippy --all-targets -- -D warnings` clean.

## Review Focus

1. Win is pressed several times quickly: at the end nothing is on the screen if Start is closed, and the theme is there if it is open. (Task 1)
2. The user opens Start and types at once, before the panel stands: the theme stays around the results. (Task 1)
3. Start opens on another monitor with other scaling than the last time: place, line and blur are those of the new one. (Tasks 1, 3)
4. Paddock closes, crashes, or the theme is changed while a Frosted Start is open: Start is solid at once. After a forced end, at the next start of Paddock. (Task 4)
5. Start's program ends or hangs while the theme is on: no line stays, Paddock goes on, and the theme works with the new one. (Tasks 3, 4)

## File Structure

| File | Change |
|---|---|
| `src/start_menu.rs` (new) | Pure: settings, the panel's place, the drawing, when it shows |
| `src/model.rs`, `src/lib.rs` | `Settings.start_menu`; the module |
| `src/win/overlay.rs` (new) | Click-through windows and the blur, moved out of `src/win/taskbar_theme.rs` |
| `src/win/start_menu.rs` (new) | The thread, notices, drawing, blur, opacity, undo |
| `src/win/app.rs` | Changes, values, start and stop, crash |
| `src/win/settings_window.rs`, `src/win/ui.rs` | The page and its drawings |
| `README.md`, `docs/release-check.md`, `docs/releases/1.1.0.md` | What it does, limits, measurements |

---

### Task 0: What the spec still wants to know

Throwaway scripts in the scratchpad (`sm/look.ps1`, `sm/ring.ps1`, `sm/frost.ps1`). Nothing is committed but the result. Everything is undone and compared. For each case: place of the `SearchHost` window, the panel's edge on a picture, and the order of notices.

- [ ] **Step 1: Monitors.** Start on the 125 % monitor and on the third, one after another, opened by a click on their Start buttons. Expected: panel = window less 12 px at 96 DPI (15 at 120) on each side (found: not so at 125 %, see the spec), and "Search" moves before it is uncloaked.
- [ ] **Step 2: Search alone** (Win + S). Expected: the same window and margin; note which notices come without "Start".
- [ ] **Step 3: Inside Start.** "Show all" of Recommended, scrolling, the account menu, the power menu. Expected: the panel keeps its place.
- [ ] **Step 4: Quick presses.** Win five times, 80 ms apart. Expected: the last notice tells the state at the end.
- [ ] **Step 5: Ask the user**, then: buttons at the left, a taskbar that hides itself, light mode, transparency effects off. Undo each.
- [ ] **Step 6: Record** the results in the spec under "What was tried", correct this plan where they contradict it. Commit: `docs: remaining checks for the Start menu themes`.

If one fails, stop and tell the user; no silent workaround.

### Task 1: Settings and rules

**Files:** Create `src/start_menu.rs`; modify `src/lib.rs`, `src/model.rs`. Tests in the same files.

**Interfaces:**
- Consumes: `taskbar::{Theme, Shape}`, `taskbar_theme::{Drawing, room}`, `layout::{Rect, scale}`, `motion::ease`.
- Produces:
  - `struct StartSettings { on: bool, theme: Theme, opacity: u32 }`, serde default, `Settings.start_menu: StartSettings`; `const OPACITY: (u32, u32) = (60, 90)`; `fn clamp(&mut self)`; `fn theme_now(&self, blur: bool) -> Theme`.
  - `fn panel_of(search: Rect, start: Option<Rect>, work: Rect, dpi: u32) -> Option<Rect>`; `start` is Start's search box while "Start" is there
  - `fn drawing_of(theme: Theme, panel: Rect, work: Rect, accent: [u8; 3], dpi: u32) -> (Drawing, Rect, Rect)`: the drawing, the box its parts are in (the panel, larger by the line), and the window's place.
  - `enum Which { Start, Search }`, `enum Notice { Shown(Which), Hidden(Which), Moved(Which) }`
  - `struct Seen` with `new()`, `note(&mut self, Notice, now: u64)`, `is_open(&self) -> bool`, `strength(&self, now: u64, smooth: bool) -> u32` (percent), `next(&self, now: u64, smooth: bool) -> Option<u64>`
  - `const SETTLE_MS: u64 = 300`, `const APPEAR_MS: u64 = 120`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn it_is_off_and_plain_at_first() {
    let s: Settings = serde_json::from_str(r#"{"version":1}"#).unwrap();
    assert_eq!(s.start_menu, StartSettings { on: false, theme: Theme::Plain, opacity: 80 });
}
#[test]
fn nonsense_in_the_file_is_put_right() { /* opacity 0 and 1000 -> 60 and 90 after clamp */ }
#[test]
fn frosted_is_plain_without_blur() { /* theme_now(false) == Plain; Outline and Floating stay */ }

#[test]
fn the_panel_is_inside_the_search_window() {
    let work = Rect { x: 0, y: 0, w: 1920, h: 1032 };
    let search = Rect { x: 531, y: 142, w: 858, h: 890 };
    assert_eq!(panel_of(search, None, work, 96), Some(Rect { x: 543, y: 154, w: 834, h: 866 }));
    // Not there yet, or something else than Start.
    assert_eq!(panel_of(Rect { w: 0, h: 0, ..search }, None, work, 96), None);
    assert_eq!(panel_of(Rect { x: 1900, ..search }, None, work, 96), None);
    assert_eq!(panel_of(Rect { x: 0, y: 0, w: 1920, h: 1080 }, None, work, 96), None);
}
#[test]
fn start_can_be_narrower_than_search() {
    // 125 %: search -1460,82 1000x938, box -1321,117 721x40, work -1920,0 1920x1020 -> -1362,97 803x908; without the box -1445,97 970x908.
    // A box that is not at the top of it (the panel still slides), or has no size: None.
}
#[test]
fn the_line_is_right_outside_the_panel() {
    // Outline at 96: box 541,152 838x870, one part of all of it with radius 10. At 120 larger by scale(2, 120) on each side, radius scale(8, 120) more than that.
}
#[test]
fn nothing_reaches_over_the_taskbar() { /* Floating: the window's place ends at the work area's edge */ }

#[test]
fn it_shows_when_the_panel_stands() {
    let mut s = Seen::new();
    s.note(Notice::Shown(Which::Start), 0);
    s.note(Notice::Shown(Which::Search), 0);
    s.note(Notice::Moved(Which::Search), 0);
    assert_eq!((s.strength(150, true), s.next(150, true)), (0, Some(300)));
    s.note(Notice::Moved(Which::Start), 200);
    assert_eq!((s.strength(200, true), s.strength(320, true)), (0, 100));
    assert_eq!(s.strength(200, false), 100);
    assert_eq!(s.next(320, true), None);
}
#[test]
fn search_alone_shows_without_start() { /* Shown(Search) at 0: 0 % at 299, 100 % at 420, next None after that */ }
#[test]
fn typing_is_not_closing() { /* open, then Moved(Start) and Hidden(Start): 100 %; the same when it comes 50 ms after Shown */ }
#[test]
fn it_is_gone_at_the_first_notice_of_closing() { /* open, then Hidden(Search): 0 % at once, next None, is_open false */ }
#[test]
fn after_quick_presses_the_last_one_counts() { /* Shown, Hidden, Shown, Hidden within 200 ms: closed and next None; one more Shown: 100 % 420 ms later */ }
```

- [ ] **Step 2: Run** `cargo test --lib start_menu`. Expected: does not compile.
- [ ] **Step 3: Implement.** Only `Search` decides open or closed. `Moved(Start)` counts only while the panel slides. The line's widths come from the same constants as `taskbar_theme::paint` uses; make them `pub` there, do not repeat them.
- [ ] **Step 4: Run** `cargo test`. Expected: PASS.
- [ ] **Step 5: Commit** `feat: settings and rules for Start menu themes`

### Task 2: One place for theme windows

**Files:** Create `src/win/overlay.rs`; modify `src/win/taskbar_theme.rs`, `src/win/mod.rs`, `src/win/app.rs`, `src/win/settings_window.rs`.

**Interfaces:** Produces, moved without a change in what they do: `overlay::{CLASS, make(owner: Option<HWND>, topmost: bool) -> Result<HWND>, set_blur(h: HWND, dark: bool) -> bool, corners(h: HWND, preference: i32), Blur, blur() -> Blur, blur_for(Theme) -> Blur, strength(percent: u32) -> u8, STAY, program_of(h: HWND) -> String}`. The window procedure hands messages it does not know to a function given per thread, so that the shell notice stays in `taskbar_theme`.

- [ ] **Step 1: Move**, no other change.
- [ ] **Step 2: Run** `cargo test` and the window tests `cargo test --lib -- --ignored theme_windows the_line_never`. Expected: PASS, as before.
- [ ] **Step 3: Commit** `refactor: one place for the windows of themes`

### Task 3: Outline and Floating around Start

**Files:** Create `src/win/start_menu.rs`; modify `src/win/mod.rs`. Tests in the same file.

**Interfaces:**
- Consumes: Tasks 1 and 2, `paint::{Layer, put, fade}`, `taskbar_theme::paint`, `steps::next_frame`.
- Produces: `struct Style { theme: Theme, accent: [u8; 3], dark: bool, opacity: u32, smooth: bool }`; `struct StartMenu` with `start(Style) -> Option<StartMenu>`, `set(&self, Style)`, `stop(&self) -> bool` (waits at most 500 ms); `const THREAD: &str = "start menu"`.

- [ ] **Step 1: Write the failing test** (ignored, on the real screen): `a_line_is_around_the_real_start_menu`. Start with Outline, press Win, wait 900 ms: one visible window of `overlay::CLASS` without an owner, its box is `drawing_of(..).2` for the place of the search window now, and the foreground window is still that of `SearchHost.exe`. Press Win, wait 100 ms: none is visible. Stop: none is left.
- [ ] **Step 2: Run** `cargo test --lib -- --ignored a_line_is_around`. Expected: does not compile.
- [ ] **Step 3: Implement.** Hooks out of context on this thread: `EVENT_OBJECT_CLOAKED` and `EVENT_OBJECT_UNCLOAKED` of all programs, filtered by object 0, class and program; `EVENT_OBJECT_LOCATIONCHANGE` only for the program of `Start`, set when its window is first seen. The names of programs are asked once per window. On start the thread looks for itself whether Start is open. The place is read again at each opening, at `Moved(Search)`, and when `Start` comes or goes. While `Start` is uncloaked its search box is asked through UI Automation, with short timeouts as in `win/taskbar.rs`; without an answer nothing shows, tried again every 50 ms for 1 s. The drawing is made while the panel slides, and shown by its strength. Its picture is released after use. `MsgWaitForMultipleObjects` without end while `next` is None.
- [ ] **Step 4: Run** the test. Expected: PASS. Film opening and closing at 100 % and 125 %: no line without a panel for more than one frame.
- [ ] **Step 5: Commit** `feat: Outline and Floating around the Start menu`

### Task 4: Frosted, and undoing it

**Files:** Modify `src/win/start_menu.rs`.

**Interfaces:** Produces `pub fn restore()`: makes solid every window that has the mark, callable from any thread, also while crashing.

- The mark is a property of the window itself (`SetPropW`, `"Paddock.Opacity"`), set before the first change. It goes with the window, so nothing is saved in the settings.
- Opening: when the panel stands, blur below the panel (corners preference 2) and opacity from 100 % to the chosen one in the same steps, on both windows. Closing, another theme, stop: opacity 100 % first, then the blur is hidden. Only `restore` and `stop` take the style bit and the mark away.
- `restore` leaves a window that hangs and returns; its opacity then goes with that program.

- [ ] **Step 1: Write the failing tests** (ignored): `start_is_solid_again_after_frosted`: note the extended styles of both windows; with Frosted at 80 and Start open for 900 ms the opacity is 204 on both and there is one blurred window right below the panel's place; 100 ms after closing it is 255; after `stop` styles are as noted and `GetPropW` finds no mark. `a_forced_end_is_undone`: set mark, style and 50 % by hand as a killed Paddock would leave them, call `restore`: as noted.
- [ ] **Step 2: Run** `cargo test --lib -- --ignored start_is_solid a_forced_end`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** again. Expected: PASS, and Task 3's test still does.
- [ ] **Step 5: Commit** `feat: Frosted Start menu`

### Task 5: The page

**Files:** Modify `src/win/app.rs`, `src/win/settings_window.rs`, `src/win/ui.rs`.

**Interfaces:**
- `Change::StartMenu(bool)`, `StartTheme(Theme)`, `StartOpacity(u32)`; `Values { start_on, start_theme, start_opacity, start_blur: Blur }`.
- `App::update_start_menu()`: starts, sets or stops the thread. Called after a change, at the start of the program, and where `wanted_taskbar` is refreshed (accent, light mode, contrast, transparency). At the start of the program `start_menu::restore()` runs first, on a thread of its own so that a hanging Start holds up nothing. The panic hook calls `start_menu::restore()` for the main thread and for `start_menu::THREAD`; after a crash of the latter the theme stays off until it is chosen again.
- `PAGES` gets `"Start menu"` between Taskbar and Folders, icon `\u{E71D}`; page ids are numbered 401 to 406 in order, because `CheckRadioButton` needs them so.
- Switch id 115, "Customize the Start menu", "Returns to normal when you close Paddock". Theme buttons ids 541 to 544, 4 x 109 wide with gaps of 8, 92 high, at the second row's place; names for screen readers "Start menu theme: Outline" and so on. Slider id 206, "Opacity", only with Frosted as it shows. All but the switch are dimmed while it is off.
- `ui::Kind::Theme` gets `panel: bool`: the same four drawings around a small Start panel (44 x 44, two rows of three dots) in place of a bar.
- Note, one line below: with Frosted as it shows, "Opacity fades the text and icons too." If Frosted cannot show, the taskbar's two sentences for it. Otherwise "Windows sets the color, in Personalization."

- [ ] **Step 1: Write the failing tests:** `everything_on_the_start_menu_page_fits`; `the_start_menu_note_says_why_frosted_does_not_show`; `opacity_shows_only_with_frosted`; extend `a_switch_shows_and_changes_the_same_setting`, `a_slider_shows_and_changes_the_same_setting`, `every_theme_can_be_chosen_once` (ids stay unique).
- [ ] **Step 2: Run** `cargo test --lib settings_window`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test`. Expected: PASS. Look at every page in the test copy at 100 % and 125 %, in light and dark mode after asking: no text is cut, six categories fit, Tab and arrow keys go through the page in order.
- [ ] **Step 5: Commit** `feat: settings page for the Start menu`

### Task 6: Last checks and documents

- [ ] **Step 1: By hand**, after asking for the user's Paddock to be closed: each theme on every monitor; typing at once after Win; quick presses; Win + S; clicks right beside the panel close Start as before; the taskbar with each theme at the same time; settings changed while Start is open; exit, end by force and start again with a Frosted Start open.
- [ ] **Step 2: Ask the user**, then end `StartMenuExperienceHost` and `SearchHost` while the theme is on (Windows starts them again); light mode; transparency off. Undo.
- [ ] **Step 3: Measure** in the test copy: private memory with the switch off, and with each theme after Start was opened ten times; processor time in 10 s with Start closed; time from Win to a standing panel with and without the theme, ten times each. Limits: 0.5 MB, 0 ms, no difference above one frame.
- [ ] **Step 4: Documents.** README: the page, limits (text and icons fade with Frosted, other versions of Windows 11 not tested). Release notes: the same in short. Release check: a new item 25 and its results.
- [ ] **Step 5: Run** `cargo test`, clippy and `installer/build.ps1`. Expected: clean, `Paddock-Setup-1.1.0.exe`.
- [ ] **Step 6: Commit** `docs: Start menu themes`

Then one fresh review of the whole branch from the commit before Task 1, fixes with a failing test first, and the list of decisions for the user.
