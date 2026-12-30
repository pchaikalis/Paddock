# Desktop Fences (Paddock) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a lightweight Windows 11 tray app with shortcut fences, portal fences, double-click desktop hiding and a classic right-click menu switch.

**Architecture:** One Rust executable. Decisions (settings, layout, navigation, click detection, hide state, registry logic) live in plain modules with unit tests. Thin modules under `src/win/` call Windows and are checked by hand. Slow work (folder listing, icons) runs on one worker thread that posts results back to the UI thread; file menus run in a short-lived copy of the same executable.

**Tech Stack:** Rust stable (MSVC), edition 2024; `windows` 0.101, `serde` 1, `serde_json` 1; `tempfile` 3 for tests only.

**Spec:** [2026-12-30-desktop-fences-design.md](../specs/2026-12-30-desktop-fences-design.md)

## Global Constraints

- Under 10 MB private memory when idle with five fences, aiming for 2 to 5 MB; about 0% CPU when idle.
- Never move, rename or delete a user's file unasked. Shortcut fences store links only.
- Desktop icons must never stay hidden after exit.
- No admin rights, network connections or statistics.
- No global mouse hook, browser engine or UI framework. Drawing is GDI only.
- Never trigger a download of a cloud-only file to draw it.
- No dependencies beyond the Tech Stack line.
- Windows 11 26H2 (build 26300.10251), three monitors.
- Settings live in `%APPDATA%\Paddock\settings.json`; the `PADDOCK_HOME` environment variable overrides the folder.
- **Testing trap:** registry and AppData writes made by a program launched from Claude's own shell can land in a private copy that Explorer never sees. Launch `paddock.exe` for every hand check from the app's Terminal panel or from Explorer.
- Ask the user before every install and every Explorer restart.

## Review Focus

1. The app is killed while icons are hidden: the next launch must bring them back. (Task 8)
2. Greek or other non-English names, and paths over 260 characters: must display, save and open correctly. (Tasks 2, 7)
3. A slow or huge portal folder: the fence must stay responsive, and a late result must not replace a newer folder. (Task 7)
4. Monitors left of or above the primary, with different scaling: fences must return to the same place. (Task 3)
5. The settings file is damaged: the app must start, and keep the damaged file rather than overwrite it. (Task 2)

## File Structure

| File | Responsibility |
|---|---|
| `src/main.rs` | Arguments, single instance, start the app or the menu helper |
| `src/lib.rs` | Module list |
| `src/model.rs` | Settings and fence types |
| `src/store.rs` | Load and save settings |
| `src/layout.rs` | Item grid, scrolling, monitor placement |
| `src/portal.rs` | Portal navigation and sorting |
| `src/desktop_state.rs` | Double-click detection and what should be visible |
| `src/classic_menu.rs` | Registry logic for the classic menu |
| `src/win/app.rs` | Message loop, owns all state, routes events |
| `src/win/desktop.rs` | Find the desktop, attach fences, toggle icons, hit test |
| `src/win/fence_window.rs` | One fence window: input, move, resize, rename |
| `src/win/paint.rs` | GDI drawing |
| `src/win/tray.rs` | Tray icon and menu |
| `src/win/worker.rs` | Background thread: listings, icons, missing checks |
| `src/win/watcher.rs` | Folder change notifications |
| `src/win/item_menu.rs` | Shell menu helper process |
| `src/win/drop_target.rs` | Accept dropped items |
| `src/win/registry.rs` | Real registry, autostart, Explorer restart |

---

### Task 1: Tools and risk prototype (stop point)

**Files:**
- Create: `Cargo.toml`, `src/lib.rs`, `src/main.rs`, `examples/spike.rs` (throwaway), `docs/spike-results.md`

**Interfaces:**
- Produces: a building project, and a recorded decision on which desktop attachment method Task 4 uses.

- [ ] **Step 1: Install the tools, with the user's approval**

  Rust through `winget install Rustlang.Rustup`; then Visual Studio Installer, Community 2026, "Desktop development with C++". If company policy blocks the workload, stop and discuss the `x86_64-pc-windows-gnu` toolchain, which does not need Visual Studio.
  Run: `cargo --version; rustc -vV`. Expected: a version, and host `x86_64-pc-windows-msvc`.

- [ ] **Step 2: Create the project**

  Work in `C:\GitRepos\Paddock` (remote `https://github.com/pchaikalis/Paddock`) on branch `feat/fences-v1`; do not commit to `main`, and push only when the user asks. Run `cargo init --name paddock` with the Tech Stack dependencies. Release profile: `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = true`. Keep the default `panic = "unwind"`. The existing `.gitignore` already covers `target`; commit `Cargo.lock`.
  Run: `cargo build --release`. Expected: finishes without errors. Commit: `chore: create paddock project`.

- [ ] **Step 3: Prototype the desktop layer in `examples/spike.rs`**

  Five 320x220 borderless windows drawn with GDI. Find the desktop by enumerating top-level windows for the one that contains `SHELLDLL_DefView`; do not assume `Progman`. Try in this order and stop at the first that passes Step 5:
  - A: tool window with `WS_EX_NOACTIVATE`, held at `HWND_BOTTOM` in `WM_WINDOWPOSCHANGING`, ignoring moves to -32000.
  - B: A, with the desktop window set as owner.
  - C: A, plus a foreground `SetWinEventHook` that raises the fences just above the desktop while Show Desktop is active.

- [ ] **Step 4: Prototype double-click hiding in the same file**

  Raw Input mouse registration with `RIDEV_INPUTSINK`. On left-button-down only: `GetCursorPos`, `WindowFromPoint`, then `AccessibleObjectFromPoint` to tell an icon from empty desktop. Toggle with `WM_COMMAND` 0x7402 sent to `SHELLDLL_DefView`, after reading `WS_VISIBLE` on its `SysListView32`.

- [ ] **Step 5: Check by hand and record each result in `docs/spike-results.md`**

  | Check | Pass |
  |---|---|
  | Open and close normal windows | Fences always stay behind them |
  | Win+D twice | Fences visible on the bare desktop both times |
  | Restart Explorer (ask first) | Fences and hiding work again without relaunch |
  | Double-click empty desktop, an icon, a fence | Only empty desktop toggles |
  | Private memory after 5 minutes idle | Under 10 MB |
  | CPU idle; then while moving the mouse constantly | About 0%; then under 1% of total CPU |

- [ ] **Step 6: Test the classic menu fix, with the user's approval**

  In the Terminal panel, not elevated, after noting whether either key already exists:

  ```powershell
  reg add "HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32" /ve /f
  reg add "HKCU\Software\Classes\CLSID\{51668040-5e31-4023-bbe3-149163bd80f1}\InprocServer32" /ve /f
  ```

  Restart Explorer and right-click the desktop and a file. Record the result, then delete the keys that were added and restart Explorer again.

- [ ] **Step 7: Report to the user and stop.** Continue only if every check passes or the user accepts the exception. Commit: `docs: record prototype results`.

---

### Task 2: Settings

**Files:** Create `src/model.rs`, `src/store.rs` (tests in the same files).

**Interfaces — Produces:**

```rust
// model.rs: all derive Debug, Clone, PartialEq, Serialize, Deserialize
pub struct Settings {               // also Default (version = 1, rest empty/false)
    pub version: u32,
    pub fences: Vec<Fence>,
    pub replace_desktop_icons: bool,
    pub icons_hidden_by_us: bool,
    pub classic_menu_keys_added: Vec<String>,
}
pub struct Fence { pub id: u64, pub title: String, pub placement: Placement, pub rolled_up: bool, pub kind: FenceKind }
pub enum FenceKind { Shortcuts { items: Vec<ItemRef> }, Portal { root: String } }
pub struct ItemRef { pub target: String, pub label: String } // target: path or shell parsing name
pub struct Placement { pub monitor: String, pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
impl Settings { pub fn next_id(&self) -> u64; }   // highest id + 1, starting at 1
impl FenceKind { pub fn add_item(&mut self, item: ItemRef) -> bool; } // false: duplicate target (ignoring case) or a portal

// store.rs
pub enum Loaded { Ok(Settings), Fresh, Recovered { backup: PathBuf } }
pub fn settings_dir() -> PathBuf;
pub fn load(dir: &Path) -> std::io::Result<Loaded>;
pub fn save(dir: &Path, s: &Settings) -> std::io::Result<()>;
```

`Placement` is in 96-DPI units, relative to the monitor's work area. Every `Settings` field uses `#[serde(default)]`.

- [ ] **Step 1: Write the failing tests**

  ```rust
  #[test] fn round_trips_greek_and_long_paths() {
      let d = tempfile::tempdir().unwrap();
      let mut s = Settings::default();
      s.fences.push(shortcut_fence("Δουλειά", &format!(r"C:\{}\Τιμολόγιο.pdf", "α".repeat(300))));
      save(d.path(), &s).unwrap();
      assert!(matches!(load(d.path()).unwrap(), Loaded::Ok(got) if got == s));
  }
  #[test] fn missing_file_is_fresh()          // empty dir -> Loaded::Fresh
  #[test] fn damaged_file_is_kept() {
      let d = tempfile::tempdir().unwrap();
      std::fs::write(d.path().join("settings.json"), "{ broken").unwrap();
      let Loaded::Recovered { backup } = load(d.path()).unwrap() else { panic!() };
      assert_eq!(std::fs::read_to_string(backup).unwrap(), "{ broken");
      assert!(!d.path().join("settings.json").exists());
  }
  #[test] fn second_backup_does_not_replace_first()  // two damaged loads -> two different backup paths, both exist
  #[test] fn save_leaves_no_temp_file()       // after save, the dir holds only settings.json
  #[test] fn duplicate_item_is_ignored()      // add C:\A.txt, then c:\a.TXT -> true, false; one item
  #[test] fn next_id_follows_highest()        // ids 1 and 7 -> 8; none -> 1
  ```

- [ ] **Step 2:** Run `cargo test`. Expected: fails to compile, types missing.
- [ ] **Step 3: Implement both files.** Save writes `settings.json.tmp`, flushes with `sync_all`, then `fs::rename` over the original. Backups are named `settings.damaged-<n>.json`.
- [ ] **Step 4:** Run `cargo test`. Expected: all pass.
- [ ] **Step 5:** Commit: `feat: add settings model and storage`.

---

### Task 3: Layout and monitor placement

**Files:** Create `src/layout.rs`.

**Interfaces — Consumes:** `Placement`. **Produces:**

```rust
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }           // pixels
pub struct Monitor { pub id: String, pub work: Rect, pub dpi: u32, pub primary: bool }
pub const TITLE_H: i32 = 28; pub const CELL_W: i32 = 88; pub const CELL_H: i32 = 92; pub const ICON: i32 = 48;
pub const MIN_W: i32 = 120; pub const MIN_H: i32 = 120;                       // all 96-DPI units
pub fn scale(v: i32, dpi: u32) -> i32;                                        // rounded
pub fn resolve(p: &Placement, monitors: &[Monitor]) -> Rect;
pub fn capture(r: Rect, monitors: &[Monitor]) -> Placement;                   // monitor with most overlap
pub struct Grid { pub width: i32, pub height: i32, pub count: usize, pub scroll: i32, pub dpi: u32 } // body, without title
impl Grid {
    pub fn cell(&self, index: usize) -> Rect;                                 // relative to body, after scroll
    pub fn hit(&self, x: i32, y: i32) -> Option<usize>;
    pub fn insert_index(&self, x: i32, y: i32) -> usize;                      // for reordering
    pub fn max_scroll(&self) -> i32;
    pub fn visible(&self) -> std::ops::Range<usize>;
}
```

- [ ] **Step 1: Write the failing tests**

  ```rust
  #[test] fn round_trips_on_left_monitor_at_125_percent() {
      let ms = [mon("A", 0, 0, 1920, 1040, 96, true), mon("B", -1536, -100, 1536, 824, 120, false)];
      let p = Placement { monitor: "B".into(), x: 40, y: 80, w: 320, h: 220 };
      let r = resolve(&p, &ms);
      assert_eq!(r, Rect { x: -1486, y: 0, w: 400, h: 275 });
      assert_eq!(capture(r, &ms), p);
  }
  #[test] fn unplugged_monitor_falls_back_to_primary()   // monitor "GONE" -> rect inside the primary; p unchanged
  #[test] fn fence_is_pulled_back_on_screen()            // x=5000 -> r.x + r.w <= work.x + work.w
  #[test] fn oversized_fence_keeps_title_on_screen()     // h=5000 -> r.y == work.y
  #[test] fn grid_wraps_and_hits()                       // width 264, 4 items: cell(3) == (0,92,88,92); hit(10,100)==Some(3); hit(200,100)==None
  #[test] fn grid_narrower_than_one_cell_has_one_column() // width 50 -> cell(1).y == 92
  #[test] fn scrolling_limits_and_visible_range()        // width 88, height 92, 10 items: max_scroll 828; at scroll 92 visible 1..2
  ```

- [ ] **Step 2:** Run `cargo test layout`. Expected: fails to compile.
- [ ] **Step 3: Implement `src/layout.rs`.**
- [ ] **Step 4:** Run `cargo test`. Expected: all pass.
- [ ] **Step 5:** Commit: `feat: add fence layout and monitor placement`.

---

### Task 4: Fence windows and tray icon

**Files:** Create `src/win/{mod,app,desktop,fence_window,paint,tray}.rs`. Modify `src/main.rs`, `src/lib.rs`. Delete `examples/spike.rs`.

**Interfaces — Consumes:** Tasks 2 and 3; the attachment method from `docs/spike-results.md` (method B: owned by the desktop, plus the order check on foreground changes with its series of re-checks; never force the order in `WM_WINDOWPOSCHANGING`). **Produces:**

```rust
pub struct App;                                               // owns Settings, fences, tray; one per UI thread
pub fn run() -> windows::core::Result<()>;                    // app.rs
impl App { pub fn save_soon(&mut self); pub fn fence_mut(&mut self, id: u64) -> Option<&mut Fence>; }
pub struct Desktop { pub host: HWND, pub view: HWND, pub list: HWND }
pub fn find_desktop() -> Option<Desktop>;                     // desktop.rs
pub fn attach(fence: HWND, d: &Desktop);
pub fn monitors() -> Vec<Monitor>;                            // id = EnumDisplayDevicesW device interface name
pub enum ItemState { Normal, Missing, Loading }
pub struct ItemView { pub label: String, pub icon: Option<HBITMAP>, pub state: ItemState }
pub struct FenceView<'a> { pub title: &'a str, pub back: bool, pub items: &'a [ItemView], pub grid: Grid, pub message: Option<&'a str> }
pub fn paint_fence(dc: HDC, size: Rect, view: &FenceView);    // paint.rs
```

- [ ] **Step 1: App start-up.** Named mutex `Local\Paddock`: a second launch exits silently. Set per-monitor-v2 DPI awareness and `windows_subsystem = "windows"`. If settings were recovered, show one tray notification naming the backup file.
- [ ] **Step 2: Fence window.** Drag by title, resize by edges (never below `MIN_W` x `MIN_H`), double-click title or the arrow to roll up, scroll with the wheel. The title menu has Rename (inline edit box; Enter saves, Escape cancels, empty is ignored), Roll up/Unroll and Delete fence. Delete asks: "Delete this fence? Your files are not affected."
- [ ] **Step 3: Drawing.** Double-buffered GDI; background `#202020`, title `#2D2D2D`, text `#F0F0F0`, Segoe UI 9 pt, whole-window alpha 230, rounded corners from DWM. Labels take two lines with an ellipsis. Missing items are drawn at half strength.
- [ ] **Step 4: Tray menu.** New fence, New portal, Hide/show, Classic right-click menu, Replace desktop icons, Start with Windows, Exit. Entries whose task is not done yet are greyed out. A new fence is 320x220, titled "New fence", on the monitor with the cursor.
- [ ] **Step 5: System events.** On `WM_DISPLAYCHANGE` and `WM_DPICHANGED`, resolve every fence again without changing its stored placement; only a user's move or resize updates it. On `TaskbarCreated`, find the desktop again, re-attach and re-add the tray icon. `save_soon` waits 500 ms; Exit and `WM_ENDSESSION` save at once.
- [ ] **Step 6: Check by hand.** Create, move, resize, rename, roll up and delete a fence; restart the app and confirm the layout; repeat the first three checks of Task 1 Step 5. Run `cargo test`. Expected: all pass.
- [ ] **Step 7:** Commit: `feat: add fence windows and tray icon`.

---

### Task 5: Shortcut fences

**Files:** Create `src/win/worker.rs`, `src/win/drop_target.rs`. Modify `src/win/fence_window.rs`, `src/win/app.rs`.

**Interfaces — Consumes:** `FenceKind::add_item`, `Grid`, `ItemView`. **Produces:**

```rust
pub enum IconSource { Item, ExtensionOnly }
pub fn icon_source(attributes: u32) -> IconSource;            // worker.rs, unit tested
pub enum Job { Icon { fence: u64, key: String, px: i32 }, CheckMissing { fence: u64, targets: Vec<String> } }
pub enum Done { Icon { fence: u64, key: String, bitmap: Option<HBITMAP> }, Missing { fence: u64, targets: Vec<String> } }
pub struct Worker; impl Worker { pub fn start(notify: HWND) -> Self; pub fn send(&self, job: Job); }
pub fn register_drop(hwnd: HWND, on_drop: Box<dyn Fn(Vec<ItemRef>)>) -> windows::core::Result<()>;
pub fn open_item(target: &str, owner: HWND);                  // ShellExecuteExW, default verb
```

- [ ] **Step 1: Write the failing test**

  ```rust
  #[test] fn cloud_only_files_use_extension_icon() {
      for a in [0x0040_0000, 0x0004_0000, 0x1000] { // recall on data access, recall on open, offline
          assert!(matches!(icon_source(a | 0x20), IconSource::ExtensionOnly));
      }
      assert!(matches!(icon_source(0x20), IconSource::Item));
  }
  ```

- [ ] **Step 2:** Run `cargo test icon`. Expected: fails to compile.
- [ ] **Step 3: Worker.** One COM STA thread with a queue. `Item` uses `IShellItemImageFactory::GetImage` with `SIIGBF_ICONONLY`; `ExtensionOnly` uses `SHGetFileInfoW` with `SHGFI_USEFILEATTRIBUTES`. Load only icons for `Grid::visible()`, cache at most 128, and free bitmaps with `DeleteObject`.
- [ ] **Step 4: Dropping.** Read items with `SHCreateShellItemArrayFromDataObject`, storing `SIGDN_DESKTOPABSOLUTEPARSING` as target and `SIGDN_NORMALDISPLAY` as label, so Store apps work too. The drop effect is always `DROPEFFECT_LINK`; if the source does not allow it, use `DROPEFFECT_COPY`. Never return `DROPEFFECT_MOVE`.
- [ ] **Step 5: Using items.** Double-click opens. Dragging inside the fence reorders through `insert_index`; dragging outside does nothing. Check for missing originals at start-up and after a failed open. Shell parsing names that are not file paths are never marked missing.
- [ ] **Step 6: Check by hand.** Add an `.exe`, a `.lnk`, a PDF, a folder, a Store app and a Greek-named file; confirm the originals have not moved. Rename one original and restart: the item is dimmed. Drop a cloud-only OneDrive file: it stays cloud-only in Explorer. Run `cargo test`. Expected: all pass.
- [ ] **Step 7:** Commit: `feat: add shortcut fences`.

---

### Task 6: Right-click menu on items

**Files:** Create `src/win/item_menu.rs`. Modify `src/main.rs`, `src/win/fence_window.rs`.

**Interfaces — Produces:**

```rust
pub enum MenuMode { Shortcut, Portal }
pub fn is_blocked(mode: MenuMode, verb: &str) -> bool;        // unit tested
pub enum MenuResult { Done, Rename, RemoveFromFence, Failed }
impl MenuResult { pub fn code(self) -> u32; pub fn from_code(c: u32) -> Self; } // 0, 10, 11, anything else
pub fn helper_main(mode: MenuMode, x: i32, y: i32, target: &str) -> MenuResult; // runs in the helper process
pub fn show(owner: HWND, mode: MenuMode, x: i32, y: i32, target: &str, done: Box<dyn FnOnce(MenuResult)>);
```

- [ ] **Step 1: Write the failing tests**

  ```rust
  #[test] fn shortcut_menu_protects_the_original() {
      for v in ["delete", "Delete", "rename", "cut"] { assert!(is_blocked(MenuMode::Shortcut, v)); }
      for v in ["open", "copy", "properties"] { assert!(!is_blocked(MenuMode::Shortcut, v)); }
  }
  #[test] fn portal_menu_blocks_nothing()                     // delete, rename, cut -> false
  #[test] fn result_codes_round_trip()                        // Done, Rename, RemoveFromFence; code 3 -> Failed
  ```

- [ ] **Step 2:** Run `cargo test menu`. Expected: fails to compile.
- [ ] **Step 3: Helper.** `paddock.exe --item-menu <shortcut|portal> <x> <y> <target>` builds the shell's `IContextMenu` with `CMF_CANRENAME`, removes blocked verbs found through `GetCommandString(GCS_VERBW)`, and forwards menu messages to `IContextMenu2/3` so submenus draw. Shortcut mode starts with "Remove from fence". It bypasses the single-instance check.
- [ ] **Step 4: Main process.** Start the helper, call `AllowSetForegroundWindow` for it, and wait with `RegisterWaitForSingleObject` so the interface never blocks. `Rename` opens the inline edit box and renames with `IFileOperation`, so Undo and conflicts behave as in Explorer. A missing original shows only "Remove from fence", without a helper.
- [ ] **Step 5: Check by hand.** Shortcut fence: no Delete, Rename or Cut; Open, Properties and submenus work. Kill the helper while its menu is open: the main app carries on. Run `cargo test`. Expected: all pass.
- [ ] **Step 6:** Commit: `feat: add right-click menu for items`.

---

### Task 7: Portal fences

**Files:** Create `src/portal.rs`, `src/win/watcher.rs`. Modify `src/win/worker.rs`, `src/win/fence_window.rs`, `src/win/tray.rs`.

**Interfaces — Consumes:** `Worker`, `item_menu::show` with `MenuMode::Portal`. **Produces:**

```rust
pub struct Entry { pub name: String, pub is_dir: bool, pub attributes: u32 }
pub fn sort_entries(v: &mut Vec<Entry>);                      // drops hidden and system; folders first; numbers in order
pub struct PortalNav { /* root, current, generation */ }
impl PortalNav {
    pub fn new(root: PathBuf) -> Self;
    pub fn current(&self) -> &Path;
    pub fn enter(&mut self, name: &str) -> u64;               // returns the new generation
    pub fn back(&mut self) -> Option<u64>;                    // None at the root
    pub fn refresh(&mut self) -> u64;
    pub fn accepts(&self, generation: u64) -> bool;           // only the newest
}
// worker.rs additions
Job::List { fence: u64, generation: u64, dir: PathBuf }
Done::Listed { fence: u64, generation: u64, result: Result<Vec<Entry>, String> }
pub struct Watcher; impl Watcher { pub fn start(dir: &Path, fence: u64, notify: HWND) -> std::io::Result<Self>; } // stops on drop
```

- [ ] **Step 1: Write the failing tests**

  ```rust
  #[test] fn late_listing_is_ignored() {
      let mut n = PortalNav::new(r"D:\Τιμολόγια".into());
      let a = n.enter("2025"); n.back(); let b = n.enter("2026");
      assert!(!n.accepts(a)); assert!(n.accepts(b));
      assert_eq!(n.current(), Path::new(r"D:\Τιμολόγια\2026"));
  }
  #[test] fn back_stops_at_the_root()                         // new(root).back() == None, current unchanged
  #[test] fn sorts_folders_then_natural_order()               // file10, file2, dir "b", hidden "x" -> b, file2, file10
  ```

- [ ] **Step 2:** Run `cargo test portal`. Expected: fails to compile.
- [ ] **Step 3: Navigation and listing.** Natural order uses `StrCmpLogicalW`. Listings use `\\?\` paths so long names work. Give listings their own worker thread, so a slow network folder cannot hold up icons elsewhere.
- [ ] **Step 4: Watching.** `ReadDirectoryChangesW` on the current folder only, overlapped, combined over 200 ms before refreshing. On buffer overflow, list again. On failure, show "Folder unavailable" and retry every 30 seconds.
- [ ] **Step 5: Interface.** "New portal" opens the Windows folder picker; the title defaults to the folder name. Inside a subfolder, show a Back button and the subfolder's name. While loading, keep the previous items and show "Loading..." after 300 ms. Dropping files on a portal is refused.
- [ ] **Step 6: Check by hand.** Add, rename and delete files in Explorer: the portal follows. Browse `C:\Windows\System32`: scrolling stays smooth. Unplug a USB folder and reconnect it. In a portal, Rename and Delete act on the real test file, and Delete goes to the Recycle Bin. Run `cargo test`. Expected: all pass.
- [ ] **Step 7:** Commit: `feat: add portal fences`.

---

### Task 8: Double-click hide and Replace desktop icons

**Files:** Create `src/desktop_state.rs`. Modify `src/win/desktop.rs`, `src/win/app.rs`, `src/win/tray.rs`.

**Interfaces — Produces:**

```rust
pub struct ClickDetector;
impl ClickDetector {
    pub fn new(max_ms: u32, max_dx: i32, max_dy: i32) -> Self;
    pub fn on_down(&mut self, t_ms: u32, x: i32, y: i32, on_empty_desktop: bool) -> bool; // true: double-click
}
pub struct DesktopState { pub icons_were_visible: bool, pub replace: bool, pub hidden: bool }
impl DesktopState {
    pub fn startup(icons_visible_now: bool, hidden_by_us: bool, replace: bool) -> Self;
    pub fn icons_visible(&self) -> bool;                      // were_visible && !replace && !hidden
    pub fn fences_visible(&self) -> bool;                     // !hidden
}
// desktop.rs
pub fn icons_visible(d: &Desktop) -> bool;
pub fn set_icons_visible(d: &Desktop, show: bool);            // reads state first; sends 0x7402 only if different
pub fn is_empty_desktop(x: i32, y: i32) -> bool;
```

- [ ] **Step 1: Write the failing tests**

  ```rust
  #[test] fn detects_one_double_click() {
      let mut c = ClickDetector::new(500, 4, 4);
      assert!(!c.on_down(1000, 10, 10, true)); assert!(c.on_down(1200, 11, 10, true));
      assert!(!c.on_down(1300, 11, 10, true)); // a third click starts again
  }
  #[test] fn rejects_slow_far_or_icon_clicks()                // 600 ms apart; 20 px apart; first or second on an icon
  #[test] fn survives_clock_wraparound()                      // u32::MAX - 50, then 100 -> true
  #[test] fn killed_while_hidden_restores_icons() {
      let s = DesktopState::startup(false, true, false);
      assert!(s.icons_visible() && s.fences_visible());
  }
  #[test] fn respects_icons_the_user_had_hidden()             // startup(false,false,false): icons_visible() false, and still false after hide and show
  #[test] fn replace_keeps_fences_and_hides_icons()           // replace true: icons false, fences true; hidden: both false
  ```

- [ ] **Step 2:** Run `cargo test desktop_state`. Expected: fails to compile.
- [ ] **Step 3: Implement the state and connect it.** Take limits from `GetDoubleClickTime` and `SM_CXDOUBLECLK`/`SM_CYDOUBLECLK`. Save `icons_hidden_by_us = true` to disk *before* hiding, and clear it only after icons are visible again.
- [ ] **Step 4: Restore paths.** Exit, `WM_ENDSESSION` and a panic guard around the message loop all restore the icons to `icons_were_visible`. After an Explorer restart, apply the wanted state again. Creating a fence while hidden shows everything first.
- [ ] **Step 5: Check by hand.** Double-click empty desktop on each monitor. Exit while hidden: icons return. End the process in Task Manager while hidden, relaunch: icons return. Repeat with Replace desktop icons on. Run `cargo test`. Expected: all pass.
- [ ] **Step 6:** Commit: `feat: add double-click hide and icon replacement`.

---

### Task 9: Classic right-click menu and Start with Windows

**Files:** Create `src/classic_menu.rs`, `src/win/registry.rs`. Modify `src/win/tray.rs`.

**Interfaces — Produces:**

```rust
pub const KEYS: [&str; 2] = ["{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}", "{51668040-5e31-4023-bbe3-149163bd80f1}"];
pub trait ClsidStore {                                        // under HKCU\Software\Classes\CLSID
    fn exists(&self, clsid: &str) -> bool;                    // its InprocServer32 subkey
    fn add(&mut self, clsid: &str) -> std::io::Result<()>;    // InprocServer32 with an empty default value
    fn remove(&mut self, clsid: &str) -> std::io::Result<()>; // InprocServer32, then the parent only if empty
}
pub fn is_on(s: &dyn ClsidStore) -> bool;                     // both keys exist
pub fn turn_on(s: &mut dyn ClsidStore, added: &mut Vec<String>) -> std::io::Result<()>;
pub fn turn_off(s: &mut dyn ClsidStore, added: &mut Vec<String>) -> std::io::Result<()>;
// registry.rs
pub struct HkcuClsids;                                        // implements ClsidStore
pub fn autostart() -> bool; pub fn set_autostart(on: bool) -> std::io::Result<()>;
pub fn restart_explorer() -> windows::core::Result<()>;       // Restart Manager
```

- [ ] **Step 1: Write the failing tests, using an in-memory `ClsidStore`**

  ```rust
  #[test] fn on_then_off_leaves_nothing()                     // empty store -> on: both exist, added == KEYS -> off: none exist, added empty
  #[test] fn keeps_a_key_the_user_already_had()               // KEYS[0] present -> on, off -> KEYS[0] still exists, KEYS[1] gone
  #[test] fn turning_on_twice_records_once()                  // added.len() == 2
  #[test] fn failed_second_add_undoes_the_first()             // add fails for KEYS[1] -> Err, KEYS[0] gone, added empty
  ```

- [ ] **Step 2:** Run `cargo test classic`. Expected: fails to compile.
- [ ] **Step 3: Implement both files.** Autostart is the value `Paddock` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, holding the quoted path of the executable.
- [ ] **Step 4: Tray switches.** After a change, ask: "Windows Explorer must restart to apply this. Open folder windows will close. Restart now?" with Yes and Later. If the switch is turned off but the user's own key remains, say so instead of showing it as off.
- [ ] **Step 5: Check by hand, with the user's approval for the restart.** On: desktop and file menus are classic. Off: the Windows 11 menu is back. Start with Windows: sign out and in, and one copy is running. Run `cargo test`. Expected: all pass.
- [ ] **Step 6:** Commit: `feat: add classic menu and autostart switches`.

---

### Task 10: Final measurement and guide

**Files:** Create `docs/release-check.md`. Modify `README.md`.

- [ ] **Step 1:** Run `cargo clippy --release -- -D warnings`, `cargo test` and `cargo build --release`. Expected: no warnings, all pass.
- [ ] **Step 2: Measure** three shortcut fences and two portals, ten items each, after 10 minutes idle. Record private memory, CPU, handle and GDI object counts and file size. Then open 50 item menus and browse 50 folders: the counts must return to within 10% of the start. Fix the cause if memory is over 10 MB.
- [ ] **Step 3: Three monitors.** Unplug one and reconnect it, change one monitor's scaling, and sleep and wake the PC. Every fence returns to its place.
- [ ] **Step 4: README.** What it does, how to build it, where settings live, how to undo the classic menu by hand, and the known limit that a Windows update may break it.
- [ ] **Step 5:** Commit: `docs: add guide and release checks`.
