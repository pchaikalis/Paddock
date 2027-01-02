//! The settings window: categories at the left, a switch for each setting at the right. Gone from
//! memory when closed.

use super::ui::{self, Fonts, Kind, Look};
use super::{app, tray};
use crate::folders::{Fit, FolderLook, View};
use crate::layout::{Rect, scale};
use crate::model::{HIDE_PERCENT, HIDE_SECS};
use super::overlay::Blur;
use crate::start_menu;
use crate::taskbar::{self, Adjust, Layout, Theme};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetActiveWindow, GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

/// One setting the user has just changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    DoubleClick(bool),
    ClassicMenu(bool),
    DesktopMenu(bool),
    ReplaceIcons(bool),
    Autostart(bool),
    Animations(bool),
    AutoHide(bool),
    Seconds(u32),
    Percent(u32),
    AutoCollapse(bool),
    MoveItems(bool),
    Taskbar(bool),
    TaskbarLayout(Layout),
    TaskbarOpacity(u32),
    TaskbarDarkness(u32),
    TaskbarCorners(u32),
    TaskbarSpace(u32),
    TaskbarFull(bool),
    TaskbarTheme(Theme),
    TaskbarFade(bool),
    StartMenu(bool),
    StartTheme(Theme),
    StartOpacity(u32),
    StartDarkness(u32),
    Folders(bool),
    FolderLook(FolderLook),
    FolderView(View),
    TighterRows(bool),
    Tidy,
    PutBack,
}

/// What the window shows: always the real state, not what was asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Values {
    pub double_click: bool,
    pub classic_menu: bool,
    pub desktop_menu: bool,
    pub replace_icons: bool,
    pub autostart: bool,
    pub animations: bool,
    pub auto_hide: bool,
    pub seconds: u32,
    pub percent: u32,
    pub auto_collapse: bool,
    pub move_items: bool,
    pub taskbar: bool,
    pub layout: Layout,
    /// Those that count now, of the layout or of Frosted or Liquid.
    pub adjust: Adjust,
    pub taskbar_supported: bool,
    /// As chosen.
    pub theme: Theme,
    pub darkness: u32,
    /// Windows is in dark mode, which the Dark theme needs.
    pub dark_mode: bool,
    pub blur: Blur,
    pub fade: bool,
    pub start_on: bool,
    /// As chosen.
    pub start_theme: Theme,
    pub start_opacity: u32,
    pub start_darkness: u32,
    pub start_blur: Blur,
    pub folders: bool,
    pub folder_look: FolderLook,
    /// For "Tidy all folders".
    pub folder_view: View,
    pub tighter_rows: bool,
    pub folders_fit: Fit,
    /// There are earlier views to put back.
    pub tidied: bool,
    /// Folders are being changed right now.
    pub tidying: bool,
}

const CLASS: PCWSTR = w!("PaddockSettings");
/// Client size at 96 DPI.
const SIZE: (i32, i32) = (640, 556);

const SECONDS: i32 = 201;
const PERCENT: i32 = 202;
const OPACITY: i32 = 203;
const CORNERS: i32 = 204;
const SPACE: i32 = 205;
const DARKNESS: i32 = 207;
const TASKBAR_ON: i32 = 109;
const FULL: i32 = 110;
const FADE: i32 = 114;
const START_ON: i32 = 115;
const START_OPACITY: i32 = 206;
const START_DARKNESS: i32 = 208;
const FOLDERS_ON: i32 = 112;
const TIDY: i32 = 531;
const PUT_BACK: i32 = 532;
/// The slider ends here. A longer time that was saved before stays until it is moved.
const MOST_SECONDS: u32 = 60;

/// Control id, name, picture from the Windows icon font.
const PAGES: [(i32, &str, &str); 6] = [
    (401, "General", "\u{E713}"),
    (402, "Desktop", "\u{E7F4}"),
    (403, "Taskbar", "\u{E90E}"),
    (404, "Start menu", "\u{E71D}"),
    (405, "Folders", "\u{E8B7}"),
    (406, "Fences", "\u{F0E2}"),
];
const TASKBAR: usize = 2;
const START: usize = 3;
const FOLDERS: usize = 4;
const FENCES: usize = 5;

const LAYOUTS: [(i32, &str, Layout); 3] = [(501, "Classic", Layout::Classic), (502, "Clear", Layout::Clear), (503, "Dock", Layout::Dock)];

/// With the name for screen readers.
const THEMES: [(i32, &str, &str, Theme); 6] = [
    (504, "Plain", "Theme: Plain", Theme::Plain),
    (505, "Outline", "Theme: Outline", Theme::Outline),
    (506, "Floating", "Theme: Floating", Theme::Floating),
    (507, "Frosted", "Theme: Frosted", Theme::Frosted),
    (508, "Dark", "Theme: Dark", Theme::Dark),
    (509, "Liquid", "Theme: Liquid", Theme::Liquid),
];

const START_THEMES: [(i32, &str, &str, Theme); 6] = [
    (541, "Plain", "Start menu theme: Plain", Theme::Plain),
    (542, "Outline", "Start menu theme: Outline", Theme::Outline),
    (543, "Floating", "Start menu theme: Floating", Theme::Floating),
    (544, "Frosted", "Start menu theme: Frosted", Theme::Frosted),
    (545, "Dark", "Start menu theme: Dark", Theme::Dark),
    (546, "Liquid", "Start menu theme: Liquid", Theme::Liquid),
];

struct Row {
    id: i32,
    /// Index in `PAGES`.
    page: usize,
    /// Place on its page.
    slot: i32,
    name: &'static str,
    about: &'static str,
    change: fn(bool) -> Change,
    is_on: fn(&Values) -> bool,
}

const fn row(id: i32, page: usize, slot: i32, name: &'static str, about: &'static str, change: fn(bool) -> Change, is_on: fn(&Values) -> bool) -> Row {
    Row { id, page, slot, name, about, change, is_on }
}

const ROWS: [Row; 15] = [
    row(105, 0, 0, "Start with Windows", "Start Paddock when you sign in", Change::Autostart, |v| v.autostart),
    row(111, 0, 1, "Animations", "Move and fade fences and the taskbar smoothly", Change::Animations, |v| v.animations),
    row(101, 1, 0, "Hide with a double-click", "Double-click the empty desktop to hide icons and fences", Change::DoubleClick, |v| v.double_click),
    row(104, 1, 1, "Replace desktop icons", "Hide the normal icons and keep only the fences", Change::ReplaceIcons, |v| v.replace_icons),
    row(102, 1, 2, "Classic right-click menu", "The full menu from before Windows 11, everywhere", Change::ClassicMenu, |v| v.classic_menu),
    row(103, 1, 3, "Paddock in the desktop menu", "Adds \u{201C}New fence\u{201D} and \u{201C}New portal\u{201D}", Change::DesktopMenu, |v| v.desktop_menu),
    row(TASKBAR_ON, TASKBAR, 0, "Customize the taskbar", "Returns to normal when you close Paddock", Change::Taskbar, |v| v.taskbar),
    row(FULL, TASKBAR, 5, "Full width", "One bar from edge to edge", Change::TaskbarFull, |v| v.adjust.full),
    row(FADE, TASKBAR, 6, "Fade when not in use", "Stands back until you need it", Change::TaskbarFade, |v| v.fade),
    row(START_ON, START, 0, "Customize the Start menu", "Returns to normal when you close Paddock", Change::StartMenu, |v| v.start_on),
    row(FOLDERS_ON, FOLDERS, 0, "Style folder windows", "Returns to normal when you close Paddock", Change::Folders, |v| v.folders),
    row(113, FOLDERS, 5, "Tighter rows", "Fits more files in a window. This stays when you close Paddock", Change::TighterRows, |v| v.tighter_rows),
    row(108, FENCES, 0, "Move desktop items into fences", "They return to the desktop when you close Paddock", Change::MoveItems, |v| v.move_items),
    row(107, FENCES, 1, "Auto collapse", "Show only the title until you point at a fence", Change::AutoCollapse, |v| v.auto_collapse),
    row(106, FENCES, 2, "Auto hide", "Dim fences while the mouse is elsewhere", Change::AutoHide, |v| v.auto_hide),
];

/// They are on a card below the rows of their page.
struct Slider {
    id: i32,
    page: usize,
    name: &'static str,
    /// For screen readers.
    spoken: &'static str,
    range: (u32, u32),
    /// For Page up and Page down.
    step: isize,
    value: fn(&Values) -> u32,
    text: fn(&Values) -> String,
    change: fn(u32) -> Change,
}

const SLIDERS: [Slider; 8] = [
    Slider {
        id: SECONDS, page: FENCES, name: "Dim after", spoken: "Auto hide: dim after, in seconds", range: (HIDE_SECS.0, MOST_SECONDS), step: 5,
        value: |v| v.seconds.min(MOST_SECONDS), text: |v| format!("{} s", v.seconds), change: Change::Seconds,
    },
    Slider {
        id: PERCENT, page: FENCES, name: "Dim to", spoken: "Auto hide: dim to, in percent", range: HIDE_PERCENT, step: 10,
        value: |v| v.percent, text: |v| format!("{} %", v.percent), change: Change::Percent,
    },
    Slider {
        id: DARKNESS, page: TASKBAR, name: "Darkness", spoken: "Taskbar: darkness, in percent", range: taskbar::DARKNESS, step: 10,
        value: |v| v.darkness, text: |v| format!("{} %", v.darkness), change: Change::TaskbarDarkness,
    },
    Slider {
        id: OPACITY, page: TASKBAR, name: "Opacity", spoken: "Taskbar: opacity, in percent", range: taskbar::OPACITY, step: 10,
        value: |v| v.adjust.opacity, text: |v| format!("{} %", v.adjust.opacity), change: Change::TaskbarOpacity,
    },
    Slider {
        id: CORNERS, page: TASKBAR, name: "Corners", spoken: "Taskbar: roundness of the corners", range: sizes(taskbar::CORNERS), step: 4,
        value: |v| v.adjust.corners as u32, text: |v| v.adjust.corners.to_string(), change: Change::TaskbarCorners,
    },
    Slider {
        id: SPACE, page: TASKBAR, name: "Space around the buttons", spoken: "Taskbar: space around the buttons", range: sizes(taskbar::SPACE), step: 2,
        value: |v| v.adjust.space as u32, text: |v| v.adjust.space.to_string(), change: Change::TaskbarSpace,
    },
    Slider {
        id: START_DARKNESS, page: START, name: "Darkness", spoken: "Start menu: darkness, in percent", range: taskbar::DARKNESS, step: 10,
        value: |v| v.start_darkness, text: |v| format!("{} %", v.start_darkness), change: Change::StartDarkness,
    },
    Slider {
        id: START_OPACITY, page: START, name: "Opacity", spoken: "Start menu: opacity, in percent", range: start_menu::OPACITY, step: 10,
        value: |v| v.start_opacity, text: |v| format!("{} %", v.start_opacity), change: Change::StartOpacity,
    },
];

const fn sizes((min, max): (i32, i32)) -> (u32, u32) {
    (min as u32, max as u32)
}

/// Those a taskbar layout has a use for.
fn sliders_of(l: Layout) -> &'static [i32] {
    match l {
        Layout::Classic => &[OPACITY],
        Layout::Clear => &[OPACITY, CORNERS],
        Layout::Dock => &[OPACITY, CORNERS, SPACE],
    }
}

/// The sliders to show on a page.
fn sliders_on(page: usize, v: &Values) -> impl Iterator<Item = &'static Slider> {
    let (dark, start_dark) = (v.theme == Theme::Dark, v.start_theme == Theme::Dark);
    let (layout, see_through) = (v.layout, start_see_through(v));
    SLIDERS.iter().filter(move |s| {
        s.page == page
            && match s.id {
                DARKNESS => dark,
                OPACITY if dark => false,
                START_DARKNESS => start_dark,
                START_OPACITY => see_through,
                _ => page != TASKBAR || sliders_of(layout).contains(&s.id),
            }
    })
}

/// Its place on the card, from the top. Darkness is where Opacity is otherwise.
fn slot_of(s: &Slider) -> usize {
    match s.id {
        DARKNESS | START_DARKNESS => 0,
        id => SLIDERS.iter().take_while(|o| o.id != id).filter(|o| o.page == s.page && ![DARKNESS, START_DARKNESS].contains(&o.id)).count(),
    }
}

/// The switch that the sliders of a page need.
fn sliders_work(page: usize, v: &Values) -> bool {
    match page {
        TASKBAR => v.taskbar,
        START => v.start_on,
        _ => v.auto_hide,
    }
}

/// Start has an opacity to choose.
fn start_see_through(v: &Values) -> bool {
    matches!(v.start_theme, Theme::Frosted | Theme::Liquid) && v.start_blur == Blur::Yes
}

/// Frosted shows, and not Plain in its place.
fn frosted(v: &Values) -> bool {
    v.theme == Theme::Frosted && v.blur == Blur::Yes && v.layout != Layout::Clear
}

/// Liquid has its own opacity and corners. Without blur it has those of the layout.
fn liquid(v: &Values) -> bool {
    v.theme == Theme::Liquid && v.blur == Blur::Yes
}

/// What a slider goes through now, and what one step of it is worth.
fn range_of(s: &Slider, v: &Values) -> ((u32, u32), u32) {
    match s.id {
        OPACITY if frosted(v) || liquid(v) => (taskbar::FROST_OPACITY, 1),
        // Only those that Windows knows for a blurred window.
        CORNERS if frosted(v) => ((0, taskbar::FROST_CORNERS.1 as u32 / 4), 4),
        _ => (s.range, 1),
    }
}

/// Why Frosted, though chosen, does not show.
fn no_blur(b: Blur) -> Option<&'static str> {
    match b {
        Blur::Yes => None,
        Blur::Refused => Some("This version of Windows does not allow Frosted, so Plain is shown."),
        Blur::Off => Some("Frosted needs Transparency effects: Settings > Personalization > Colors."),
    }
}

/// What Dark and Liquid need or cannot do, on both pages.
fn theme_note(theme: Theme, blur: Blur, dark_mode: bool) -> Option<&'static str> {
    match (theme, blur) {
        (Theme::Dark, _) if !dark_mode => Some("Dark needs Windows' dark mode. Press Dark again to turn it on."),
        (Theme::Dark, _) => Some("Darkness reaches the icons and text too. Windows is in dark mode meanwhile."),
        (Theme::Liquid, Blur::Off) => Some("Without Transparency effects in Windows, Liquid shows only its edge."),
        (Theme::Liquid, Blur::Refused) => Some("This version of Windows does not allow blur, so Liquid shows only its edge."),
        _ => None,
    }
}

fn start_note(v: &Values) -> &'static str {
    if v.start_on && let Some(note) = theme_note(v.start_theme, v.start_blur, v.dark_mode) {
        return note;
    }
    if v.start_on && v.start_theme == Theme::Liquid {
        return "Opacity fades the text and icons too.";
    }
    if v.start_on && v.start_theme == Theme::Frosted {
        return no_blur(v.start_blur).unwrap_or("Opacity fades the text and icons too.");
    }
    "Windows sets the color, in Personalization."
}

fn taskbar_note(v: &Values) -> &'static str {
    if v.taskbar && v.taskbar_supported && let Some(note) = theme_note(v.theme, v.blur, v.dark_mode) {
        return note;
    }
    let wanted = v.taskbar && v.theme == Theme::Frosted;
    match no_blur(v.blur) {
        _ if !v.taskbar_supported => "Paddock cannot read this taskbar, so it was left as it is.",
        Some(why) if wanted => why,
        _ if wanted && v.layout == Layout::Clear => "Frosted needs Classic or Dock, so Plain is shown.",
        _ if v.taskbar && v.theme == Theme::Liquid && v.layout == Layout::Clear => "In Clear, Liquid has no blur.",
        _ => "Opacity fades the icons too. Windows sets the color, in Personalization.",
    }
}

/// On the Folders page, below its switch: two groups of choices, then two plain buttons.
struct FolderButton {
    id: i32,
    name: &'static str,
    place: Rect,
    change: Change,
    /// Of a choice.
    is_on: fn(&Values) -> bool,
}

const fn choice(id: i32, name: &'static str, (x, w): (i32, i32), y: i32, change: Change, is_on: fn(&Values) -> bool) -> FolderButton {
    FolderButton { id, name, place: Rect { x: 164 + x, y, w, h: 36 }, change, is_on }
}

const LOOKS_Y: i32 = 120;
const VIEWS_Y: i32 = 242;
const TIDY_Y: i32 = 284;

const FOLDER_BUTTONS: [FolderButton; 8] = [
    choice(511, "Glass", (0, 148), LOOKS_Y, Change::FolderLook(FolderLook::Glass), |v| v.folder_look == FolderLook::Glass),
    choice(512, "Mica", (156, 148), LOOKS_Y, Change::FolderLook(FolderLook::Mica), |v| v.folder_look == FolderLook::Mica),
    choice(521, "Details", (0, 109), VIEWS_Y, Change::FolderView(View::Details), |v| v.folder_view == View::Details),
    choice(522, "List", (117, 109), VIEWS_Y, Change::FolderView(View::List), |v| v.folder_view == View::List),
    choice(523, "Tiles", (234, 109), VIEWS_Y, Change::FolderView(View::Tiles), |v| v.folder_view == View::Tiles),
    choice(524, "Large icons", (351, 109), VIEWS_Y, Change::FolderView(View::LargeIcons), |v| v.folder_view == View::LargeIcons),
    choice(TIDY, "Tidy all folders", (0, 148), TIDY_Y, Change::Tidy, |_| false),
    choice(PUT_BACK, "Put back", (156, 148), TIDY_Y, Change::PutBack, |_| false),
];

fn is_push(b: &FolderButton) -> bool {
    b.id == TIDY || b.id == PUT_BACK
}

fn shows(b: &FolderButton, v: &Values) -> bool {
    b.id != PUT_BACK || v.tidied
}

fn works(b: &FolderButton, v: &Values) -> bool {
    match b.change {
        Change::FolderLook(_) => v.folders && v.folders_fit == Fit::Yes,
        Change::Tidy | Change::PutBack => !v.tidying,
        _ => true,
    }
}

const fn folder_text(y: i32, h: i32) -> Rect {
    Rect { x: 164, y, w: 460, h }
}

const FOLDER_NOTE: Rect = folder_text(162, 18);
const TIDY_HEAD: Rect = folder_text(192, 24);
const TIDY_ABOUT: Rect = folder_text(216, 18);
const TIDY_NOTE: Rect = folder_text(328, 36);
const TIDY_NOTES: [&str; 2] = ["Close your folder windows first. Folders you have never opened", "are not included. Put back returns the views you had before."];

fn folder_note(f: Fit) -> &'static str {
    match f {
        Fit::Yes => "The toolbar and column headers keep Windows\u{2019} own color.",
        Fit::NeedsDark => "Glass and Mica need dark mode: Settings > Personalization > Colors.",
        Fit::NotSupported => "This version of Windows does not support it, so windows were left as they are.",
    }
}

const fn row_place(slot: i32) -> Rect {
    Rect { x: 164, y: 54 + slot * 64, w: 460, h: 58 }
}

/// The Taskbar page has more to show than others.
fn place_of(r: &Row) -> Rect {
    match r.id {
        FADE => Rect { y: 260, ..row_place(0) },
        FULL => Rect { y: 466, ..row_place(0) },
        _ => row_place(r.slot),
    }
}

fn layout_place(i: i32) -> Rect {
    let r = row_place(1);
    Rect { x: r.x + i * 156, y: r.y, w: 148, h: 72 }
}

fn theme_place(i: i32) -> Rect {
    Rect { x: row_place(0).x + i * 78, y: 196, w: 70, h: 58 }
}

fn page_place(i: usize) -> Rect {
    Rect { x: 8, y: 16 + i as i32 * 42, w: 140, h: 38 }
}

fn start_theme_place(i: i32) -> Rect {
    Rect { y: row_place(1).y, h: 92, ..theme_place(i) }
}

fn start_note_place(v: &Values) -> Rect {
    let above = if sliders_on(START, v).count() > 0 { slider_card(START, 1) } else { start_theme_place(0) };
    Rect { y: above.y + above.h + 6, h: 18, ..row_place(0) }
}

fn slider_card(page: usize, count: usize) -> Rect {
    let r = match page {
        TASKBAR => Rect { y: 324, ..row_place(0) },
        START => Rect { y: 216, ..row_place(0) },
        _ => row_place(3),
    };
    Rect { h: 58 + 39 * (count as i32 - 1), ..r }
}

/// Places of the name, the slider and the value.
fn slider_place(page: usize, i: usize) -> [Rect; 3] {
    let c = slider_card(page, 1);
    let (y, room) = (c.y + 14 + 39 * i as i32, if page == TASKBAR { 170 } else { 90 });
    let part = |x, w| Rect { x: c.x + x, y, w, h: 30 };
    [part(16, room), part(20 + room, 350 - room), part(380, 64)]
}

fn note_place(l: Layout) -> Rect {
    let above = if l == Layout::Dock { Rect { y: 466, ..row_place(0) } } else { slider_card(TASKBAR, sliders_of(l).len()) };
    Rect { y: above.y + above.h + 6, h: 18, ..above }
}

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
    /// Stays while Paddock runs.
    static PAGE: Cell<usize> = const { Cell::new(0) };
    /// The control that had the keyboard when the window was last in front.
    static FOCUS: Cell<i32> = const { Cell::new(0) };
    static SHOWN: Cell<Option<Values>> = const { Cell::new(None) };
}

/// Opens the window, or brings the open one forward.
pub fn open(v: &Values) {
    if WINDOW.get().is_invalid() && create().is_err() {
        return;
    }
    show(v);
    unsafe {
        let _ = ShowWindow(WINDOW.get(), SW_SHOWNORMAL);
        let _ = SetForegroundWindow(WINDOW.get());
    }
}

pub fn close() {
    let h = WINDOW.get();
    if !h.is_invalid() {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// The window, if the user is working in it. Only on the thread that made it.
pub fn active() -> Option<HWND> {
    Some(WINDOW.get()).filter(|h| !h.is_invalid() && *h == unsafe { GetActiveWindow() })
}

/// Tab, Space and Esc work through this. True if the message is dealt with.
pub fn is_dialog_message(msg: &MSG) -> bool {
    let h = WINDOW.get();
    !h.is_invalid() && unsafe { IsDialogMessageW(h, msg) }.as_bool()
}

/// Puts the real values into an open window.
pub fn show(v: &Values) {
    let h = WINDOW.get();
    if h.is_invalid() {
        return;
    }
    SHOWN.set(Some(*v));
    unsafe {
        for r in &ROWS {
            let _ = CheckDlgButton(h, r.id, if (r.is_on)(v) { BST_CHECKED } else { BST_UNCHECKED });
        }
        let _ = CheckRadioButton(h, LAYOUTS[0].0, LAYOUTS[2].0, LAYOUTS.iter().find(|l| l.2 == v.layout).unwrap_or(&LAYOUTS[2]).0);
        let enable = |id, on| {
            if let Ok(c) = GetDlgItem(Some(h), id) {
                let _ = EnableWindow(c, on);
            }
        };
        LAYOUTS.iter().for_each(|l| enable(l.0, v.taskbar));
        let theme = THEMES.iter().find(|t| t.3 == v.theme).unwrap_or(&THEMES[0]).0;
        let _ = CheckRadioButton(h, THEMES[0].0, THEMES[THEMES.len() - 1].0, theme);
        THEMES.iter().for_each(|t| enable(t.0, v.taskbar));
        let theme = START_THEMES.iter().find(|t| t.3 == v.start_theme).unwrap_or(&START_THEMES[0]).0;
        let _ = CheckRadioButton(h, START_THEMES[0].0, START_THEMES[START_THEMES.len() - 1].0, theme);
        START_THEMES.iter().for_each(|t| enable(t.0, v.start_on));
        enable(FULL, v.taskbar);
        enable(FADE, v.taskbar);
        for b in &FOLDER_BUTTONS {
            let _ = CheckDlgButton(h, b.id, if (b.is_on)(v) { BST_CHECKED } else { BST_UNCHECKED });
            // One that is about to go must not take the keyboard with it.
            if !(shows(b, v) && works(b, v)) && GetDlgItem(Some(h), b.id).is_ok_and(|c| c == GetFocus()) {
                let _ = GetDlgItem(Some(h), PAGES[FOLDERS].0).and_then(|c| SetFocus(Some(c)));
            }
            enable(b.id, works(b, v));
        }
        for s in &SLIDERS {
            enable(s.id, sliders_work(s.page, v));
            let (range, worth) = range_of(s, v);
            ui::set_range(h, s.id, range);
            ui::set_position(h, s.id, (s.value)(v) / worth);
        }
        arrange(h);
        // The numbers next to the sliders are drawn by the window.
        let _ = InvalidateRect(Some(h), None, false);
    }
}

fn go_to(h: HWND, page: usize) {
    PAGE.set(page);
    arrange(h);
    unsafe {
        let _ = CheckRadioButton(h, PAGES[0].0, PAGES[PAGES.len() - 1].0, PAGES[page].0);
        let _ = InvalidateRect(Some(h), None, false);
    }
}

/// Shows what belongs to the page and the taskbar layout, and hides the rest.
fn arrange(h: HWND) {
    let (page, layout) = (PAGE.get(), SHOWN.get().map_or(Layout::Dock, |v| v.layout));
    let show = |id, on| unsafe {
        if let Ok(c) = GetDlgItem(Some(h), id) {
            let _ = ShowWindow(c, if on { SW_SHOWNA } else { SW_HIDE });
        }
    };
    ROWS.iter().for_each(|r| show(r.id, r.page == page && (r.id != FULL || layout == Layout::Dock)));
    LAYOUTS.iter().for_each(|l| show(l.0, page == TASKBAR));
    THEMES.iter().for_each(|t| show(t.0, page == TASKBAR));
    START_THEMES.iter().for_each(|t| show(t.0, page == START));
    FOLDER_BUTTONS.iter().for_each(|b| show(b.id, page == FOLDERS && SHOWN.get().is_some_and(|v| shows(b, &v))));
    for s in &SLIDERS {
        let on = SHOWN.get().is_some_and(|v| sliders_on(page, &v).any(|o| o.id == s.id));
        if !on {
            leave(h, s.id, page);
        }
        show(s.id, on);
        show(s.id + ui::LABEL, on);
    }
}

/// A control that is about to go must not keep the keyboard: the page's category gets it. Also when
/// the window comes to the front again.
fn leave(h: HWND, id: i32, page: usize) {
    if FOCUS.get() == id {
        FOCUS.set(PAGES[page].0);
    }
    unsafe {
        if GetDlgItem(Some(h), id).is_ok_and(|c| c == GetFocus()) {
            let _ = GetDlgItem(Some(h), PAGES[page].0).and_then(|c| SetFocus(Some(c)));
        }
    }
}

fn create() -> Result<()> {
    unsafe {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES });
        let inst = GetModuleHandleW(None)?;
        let mut known = WNDCLASSW::default();
        if GetClassInfoW(Some(inst.into()), CLASS, &mut known).is_err() {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst.into(),
                lpszClassName: CLASS,
                hIcon: tray::make_icon(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // On the monitor in use first, because its scaling decides the size.
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let h = CreateWindowExW(
            WS_EX_CONTROLPARENT, CLASS, w!("Paddock settings"), style, p.x, p.y, 10, 10, None, None, Some(inst.into()), None,
        )?;
        WINDOW.set(h);
        FOCUS.set(PAGES[PAGE.get()].0);
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m);
        let dpi = GetDpiForWindow(h);
        let mut r = RECT { left: 0, top: 0, right: scale(SIZE.0, dpi), bottom: scale(SIZE.1, dpi) };
        let _ = AdjustWindowRectExForDpi(&mut r, style, false, WS_EX_CONTROLPARENT, dpi);
        let (cx, cy) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = centered(&m.rcWork, cx, cy);
        let _ = SetWindowPos(h, None, x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE);
        fill(h)
    }
}

/// If there is not enough room, the title bar stays in reach.
fn centered(work: &RECT, cx: i32, cy: i32) -> (i32, i32) {
    (((work.left + work.right - cx) / 2).max(work.left), ((work.top + work.bottom - cy) / 2).max(work.top))
}

/// Makes all controls for the window's scaling, replacing earlier ones.
fn fill(h: HWND) -> Result<()> {
    unsafe {
        while let Ok(c) = GetWindow(h, GW_CHILD) {
            DestroyWindow(c)?;
        }
        let dpi = GetDpiForWindow(h);
        let look = Look::now();
        LOOK.set(Some(look));
        FONTS.set(Some(Fonts::new(dpi)));
        let at = |r: Rect| scaled(r, dpi);
        // In the order of the Tab key. The arrow keys go through the categories.
        for (i, (id, name, _)) in PAGES.iter().enumerate() {
            let first = if i == 0 { WS_GROUP.0 | WS_TABSTOP.0 } else { 0 };
            ui::add(h, WC_BUTTONW, name, first | BS_AUTORADIOBUTTON as u32, at(page_place(i)), *id)?;
        }
        let switch = |r: &Row| ui::add(h, WC_BUTTONW, r.name, WS_GROUP.0 | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32, at(place_of(r)), r.id);
        for r in ROWS.iter().filter(|r| r.id != FULL && r.id != FADE) {
            switch(r)?;
        }
        for (i, (id, name, _)) in LAYOUTS.iter().enumerate() {
            let first = if i == 0 { WS_GROUP.0 | WS_TABSTOP.0 } else { 0 };
            ui::add(h, WC_BUTTONW, name, first | BS_AUTORADIOBUTTON as u32, at(layout_place(i as i32)), *id)?;
        }
        for (i, (id, _, spoken, _)) in THEMES.iter().enumerate() {
            let first = if i == 0 { WS_GROUP.0 | WS_TABSTOP.0 } else { 0 };
            ui::add(h, WC_BUTTONW, spoken, first | BS_AUTORADIOBUTTON as u32, at(theme_place(i as i32)), *id)?;
        }
        for (i, (id, _, spoken, _)) in START_THEMES.iter().enumerate() {
            let first = if i == 0 { WS_GROUP.0 | WS_TABSTOP.0 } else { 0 };
            ui::add(h, WC_BUTTONW, spoken, first | BS_AUTORADIOBUTTON as u32, at(start_theme_place(i as i32)), *id)?;
        }
        for r in ROWS.iter().filter(|r| r.id == FADE) {
            switch(r)?;
        }
        for b in &FOLDER_BUTTONS {
            // The arrow keys stay within a group.
            let first = if [511, 521].contains(&b.id) || is_push(b) { WS_GROUP.0 | WS_TABSTOP.0 } else { 0 };
            let kind = if is_push(b) { BS_PUSHBUTTON } else { BS_AUTORADIOBUTTON };
            ui::add(h, WC_BUTTONW, b.name, first | kind as u32, at(b.place), b.id)?;
        }
        for page in [TASKBAR, START, FENCES] {
            for s in SLIDERS.iter().filter(|s| s.page == page) {
                ui::slider(h, s.spoken, at(slider_place(page, slot_of(s))[1]), s.id, s.range, s.step)?;
            }
        }
        // Below the sliders.
        for r in ROWS.iter().filter(|r| r.id == FULL) {
            switch(r)?;
        }
        go_to(h, PAGE.get());
        ui::frame(h, &look);
    }
    Ok(())
}

fn scaled(r: Rect, dpi: u32) -> Rect {
    let s = |n| scale(n, dpi);
    Rect { x: s(r.x), y: s(r.y), w: s(r.w), h: s(r.h) }
}

/// The heading, and what belongs to the sliders.
fn paint(h: HWND) {
    let (Some(look), dpi, page) = (LOOK.get(), unsafe { GetDpiForWindow(h) }, PAGE.get()) else { return };
    FONTS.with_borrow(|f| {
        let Some(f) = f else { return };
        ui::paint_window(h, &look, |c| {
            c.text(f.head, PAGES[page].1, scaled(Rect { x: 164, y: 14, w: 460, h: 30 }, dpi), look.text, DT_LEFT);
            let Some(v) = SHOWN.get() else { return };
            let count = sliders_on(page, &v).count();
            if count > 0 {
                c.framed(scaled(slider_card(page, count), dpi), scale(6, dpi), scale(1, dpi), if look.card == look.back { look.line } else { look.card }, look.card);
            }
            let ink = if sliders_work(page, &v) { look.text } else { look.faint };
            for (i, s) in sliders_on(page, &v).enumerate() {
                let [name, _, value] = slider_place(page, i);
                c.text(f.body, s.name, scaled(name, dpi), ink, DT_LEFT);
                c.text(f.body, &(s.text)(&v), scaled(value, dpi), ink, DT_RIGHT);
            }
            if page == FOLDERS {
                c.text(f.small, folder_note(v.folders_fit), scaled(FOLDER_NOTE, dpi), look.faint, DT_LEFT);
                c.text(f.body, "Tidy view", scaled(TIDY_HEAD, dpi), look.text, DT_LEFT);
                c.text(f.small, "Opens all your folders the same way. This stays when you close Paddock.", scaled(TIDY_ABOUT, dpi), look.faint, DT_LEFT);
                for (i, line) in TIDY_NOTES.iter().enumerate() {
                    c.text(f.small, line, scaled(Rect { y: TIDY_NOTE.y + i as i32 * 18, h: 18, ..TIDY_NOTE }, dpi), look.faint, DT_LEFT);
                }
            }
            if page == START {
                c.text(f.small, start_note(&v), scaled(start_note_place(&v), dpi), look.faint, DT_LEFT);
            }
            if page == TASKBAR {
                c.text(f.small, taskbar_note(&v), scaled(note_place(v.layout), dpi), look.faint, DT_LEFT);
            }
        });
    });
}

/// A press on a theme changes something. On Dark again too, if Windows is light: it then gets dark.
fn chooses(chosen: Theme, pressed: Theme, v: &Values) -> bool {
    chosen != pressed || pressed == Theme::Dark && !v.dark_mode
}

/// A slider has moved, or was only touched.
fn slid(h: HWND, id: i32) {
    let (Some(v), Some(n)) = (SHOWN.get(), ui::position(h, id)) else { return };
    if let Some(s) = SLIDERS.iter().find(|s| s.id == id && (s.value)(&v) / range_of(s, &v).1 != n) {
        app::apply((s.change)(n * range_of(s, &v).1));
    }
}

fn draw(h: HWND, d: &NMCUSTOMDRAW) -> LRESULT {
    let id = d.hdr.idFrom as i32;
    let look = LOOK.get().unwrap_or_else(Look::now);
    let (under, kind) = if let Some(r) = ROWS.iter().find(|r| r.id == id) {
        (look.back, Kind::Switch(r.about))
    } else if let Some(p) = PAGES.iter().find(|p| p.0 == id) {
        (look.back, Kind::Category(p.2))
    } else if let Some(l) = LAYOUTS.iter().find(|l| l.0 == id) {
        (look.back, Kind::Layout(l.2))
    } else if let Some(t) = THEMES.iter().find(|t| t.0 == id) {
        (look.back, Kind::Theme(t.3, t.1, false))
    } else if let Some(t) = START_THEMES.iter().find(|t| t.0 == id) {
        (look.back, Kind::Theme(t.3, t.1, true))
    } else if let Some(b) = FOLDER_BUTTONS.iter().find(|b| b.id == id) {
        (look.back, if is_push(b) { Kind::Push } else { Kind::Choice(b.name) })
    } else {
        (look.card, Kind::Slider)
    };
    FONTS.with_borrow(|f| match f {
        Some(f) => ui::draw(d, &look, f, unsafe { GetDpiForWindow(h) }, under, kind),
        None => LRESULT(0),
    })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COMMAND => {
                let (id, code) = ((wp.0 & 0xFFFF) as i32, (wp.0 >> 16) as u32);
                if id == IDCANCEL.0 {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if code == BN_CLICKED {
                    if let Some(page) = PAGES.iter().position(|p| p.0 == id) {
                        go_to(h, page);
                    } else if let Some(r) = ROWS.iter().find(|r| r.id == id) {
                        app::apply((r.change)(IsDlgButtonChecked(h, id) == BST_CHECKED.0));
                    } else if let Some(l) = LAYOUTS.iter().find(|l| l.0 == id)
                        && SHOWN.get().is_some_and(|v| v.layout != l.2)
                    {
                        app::apply(Change::TaskbarLayout(l.2));
                    } else if let Some(t) = THEMES.iter().find(|t| t.0 == id)
                        && SHOWN.get().is_some_and(|v| chooses(v.theme, t.3, &v))
                    {
                        app::apply(Change::TaskbarTheme(t.3));
                    } else if let Some(t) = START_THEMES.iter().find(|t| t.0 == id)
                        && SHOWN.get().is_some_and(|v| chooses(v.start_theme, t.3, &v))
                    {
                        app::apply(Change::StartTheme(t.3));
                    } else if let Some(b) = FOLDER_BUTTONS.iter().find(|b| b.id == id)
                        && SHOWN.get().is_some_and(|v| !(b.is_on)(&v))
                    {
                        app::apply(b.change);
                    }
                }
                return LRESULT(0);
            }
            WM_HSCROLL => {
                let c = HWND(lp.0 as *mut _);
                ui::repaint(c);
                slid(h, GetDlgCtrlID(c));
                return LRESULT(0);
            }
            WM_NOTIFY if (*(lp.0 as *const NMHDR)).code == NM_CUSTOMDRAW => return draw(h, &*(lp.0 as *const NMCUSTOMDRAW)),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                paint(h);
                return LRESULT(0);
            }
            // Windows gives the keyboard to the window itself, where Space would do nothing.
            WM_ACTIVATE if wp.0 & 0xFFFF == WA_INACTIVE as usize => {
                let id = GetDlgCtrlID(GetFocus());
                if id > 0 {
                    FOCUS.set(id);
                }
            }
            WM_SETFOCUS => {
                if let Ok(c) = GetDlgItem(Some(h), FOCUS.get()) {
                    let _ = SetFocus(Some(c));
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                if let (Ok(()), Some(v)) = (fill(h), SHOWN.get()) {
                    show(&v);
                }
                return LRESULT(0);
            }
            // Another theme, accent color or contrast. The message goes on to Windows as well.
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
                let look = Look::now();
                if LOOK.replace(Some(look)) != Some(look) {
                    ui::frame(h, &look);
                }
            }
            WM_DESTROY => {
                WINDOW.set(HWND::default());
                SHOWN.take();
                FONTS.take();
            }
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_its_own_place_on_a_page_that_is_big_enough() {
        for (i, r) in ROWS.iter().enumerate() {
            assert!(!ROWS[..i].iter().any(|o| o.id == r.id || (o.page, o.slot) == (r.page, r.slot)), "{}", r.name);
            let p = place_of(r);
            assert!(p.x + p.w < SIZE.0 && p.y + p.h < SIZE.1);
        }
        let card = slider_card(FENCES, 2);
        assert!(ROWS.iter().filter(|r| r.page == FENCES).all(|r| bottom(row_place(r.slot)) < card.y) && bottom(card) < SIZE.1);
    }

    #[test]
    fn the_title_bar_stays_on_the_screen() {
        let work = RECT { left: 0, top: 48, right: 1920, bottom: 1080 };
        assert_eq!(centered(&work, 1000, 800), (460, 164));
        assert_eq!(centered(&work, 1296, 1040), (312, 48));
    }

    fn bottom(r: Rect) -> i32 {
        r.y + r.h
    }

    #[test]
    fn everything_on_the_taskbar_page_fits() {
        let place = |id| place_of(ROWS.iter().find(|r| r.id == id).unwrap());
        assert!(bottom(place(TASKBAR_ON)) < layout_place(0).y && bottom(layout_place(0)) < theme_place(0).y);
        assert!(bottom(theme_place(0)) < place(FADE).y && bottom(place(FADE)) < slider_card(TASKBAR, 1).y);
        assert!(theme_place(0).x == place(TASKBAR_ON).x && theme_place(5).x + theme_place(5).w == place(TASKBAR_ON).x + place(TASKBAR_ON).w);
        assert!((0..5).all(|i| theme_place(i).x + theme_place(i).w + 8 == theme_place(i + 1).x));
        assert!(layout_place(0).x == place(TASKBAR_ON).x && layout_place(2).x + layout_place(2).w == place(TASKBAR_ON).x + place(TASKBAR_ON).w);
        assert!(bottom(slider_card(TASKBAR, 3)) < place(FULL).y);
        for l in [Layout::Classic, Layout::Clear, Layout::Dock] {
            for theme in THEMES.map(|t| t.3) {
                let count = sliders_on(TASKBAR, &Values { layout: l, theme, ..off() }).count();
                let above = if l == Layout::Dock { place(FULL) } else { slider_card(TASKBAR, count) };
                assert!(bottom(above) < note_place(l).y && bottom(note_place(l)) < SIZE.1, "{l:?} {theme:?}");
            }
        }
    }

    #[test]
    fn everything_on_the_start_menu_page_fits() {
        let on = row_place(0);
        assert!(ROWS.iter().filter(|r| r.page == START).map(|r| (r.id, place_of(r))).eq([(START_ON, on)]));
        let themes: Vec<_> = (0..6).map(start_theme_place).collect();
        assert!(themes.windows(2).all(|p| p[0].x + p[0].w + 8 == p[1].x));
        assert!(bottom(on) < themes[0].y && themes[0].x == on.x && themes[5].x + themes[5].w == on.x + on.w);
        let card = slider_card(START, 1);
        assert!(bottom(themes[0]) < card.y);
        for start_theme in START_THEMES.map(|t| t.3) {
            let v = Values { start_theme, ..off() };
            let above = if sliders_on(START, &v).count() > 0 { card } else { themes[0] };
            let note = start_note_place(&v);
            assert!(bottom(above) < note.y && bottom(note) < SIZE.1);
        }
        // Six categories.
        assert!(bottom(page_place(PAGES.len() - 1)) < SIZE.1);
        assert!(PAGES.windows(2).all(|p| p[0].0 + 1 == p[1].0));
        assert_eq!([PAGES[TASKBAR].1, PAGES[START].1, PAGES[FOLDERS].1, PAGES[FENCES].1], ["Taskbar", "Start menu", "Folders", "Fences"]);
    }

    #[test]
    fn opacity_of_start_shows_only_with_frosted() {
        let ids = |v: &Values| sliders_on(START, v).map(|s| s.id).collect::<Vec<_>>();
        for start_theme in [Theme::Plain, Theme::Outline, Theme::Floating] {
            assert!(ids(&Values { start_theme, ..off() }).is_empty());
        }
        let v = Values { start_theme: Theme::Frosted, ..off() };
        assert_eq!(ids(&v), [START_OPACITY]);
        assert!(ids(&Values { start_blur: Blur::Off, ..v }).is_empty());
        // It has nothing to do with the taskbar's theme.
        assert!(ids(&Values { theme: Theme::Frosted, ..off() }).is_empty());
    }

    #[test]
    fn the_start_menu_note_says_why_frosted_does_not_show() {
        let v = Values { start_on: true, start_theme: Theme::Frosted, ..off() };
        let starts = |v: Values, s: &str| assert!(start_note(&v).starts_with(s), "{}", start_note(&v));
        starts(v, "Opacity fades the text");
        starts(Values { start_blur: Blur::Off, ..v }, "Frosted needs Transparency");
        starts(Values { start_blur: Blur::Refused, ..v }, "This version");
        starts(Values { start_theme: Theme::Outline, start_blur: Blur::Refused, ..v }, "Windows sets the color");
        starts(Values { start_on: false, start_blur: Blur::Off, ..v }, "Windows sets the color");
    }

    #[test]
    fn everything_on_the_folders_page_fits() {
        let on = row_place(ROWS.iter().find(|r| r.id == FOLDERS_ON).unwrap().slot);
        let tighter = row_place(ROWS.iter().find(|r| r.name == "Tighter rows").unwrap().slot);
        let buttons = |from: usize, to: usize| FOLDER_BUTTONS[from..to].iter().map(|b| b.place);
        // From top to bottom, with nothing over something else.
        let rows = [vec![on], buttons(0, 2).collect(), vec![FOLDER_NOTE], vec![TIDY_HEAD], vec![TIDY_ABOUT], buttons(2, 6).collect(), buttons(6, 8).collect(), vec![TIDY_NOTE], vec![tighter]];
        for (above, below) in rows.iter().zip(&rows[1..]) {
            assert!(above.iter().all(|a| below.iter().all(|b| bottom(*a) <= b.y)));
            // A card needs some air.
            assert!(!below.contains(&tighter) || bottom(above[0]) + 6 <= tighter.y);
        }
        for row in &rows {
            assert!(row.windows(2).all(|p| p[0].x + p[0].w < p[1].x));
            assert!(row.iter().all(|r| r.x >= on.x && r.x + r.w <= on.x + on.w && bottom(*r) < SIZE.1));
        }
    }

    #[test]
    fn put_back_shows_only_when_there_is_something() {
        let ids = |v: &Values| FOLDER_BUTTONS.iter().filter(|b| shows(b, v)).map(|b| b.id).collect::<Vec<_>>();
        let usable = |v: &Values| FOLDER_BUTTONS.iter().filter(|b| shows(b, v) && works(b, v)).map(|b| b.id).collect::<Vec<_>>();
        let v = off();
        assert_eq!(ids(&v), [511, 512, 521, 522, 523, 524, TIDY]);
        assert_eq!(usable(&v), [521, 522, 523, 524, TIDY]);
        let v = Values { folders: true, tidied: true, ..v };
        assert_eq!(usable(&v), [511, 512, 521, 522, 523, 524, TIDY, PUT_BACK]);
        let v = Values { tidying: true, ..v };
        assert_eq!(usable(&v), [511, 512, 521, 522, 523, 524]);
        assert_eq!(usable(&Values { folders_fit: Fit::NeedsDark, ..v }), [521, 522, 523, 524]);
    }

    #[test]
    fn one_look_and_one_view_are_chosen() {
        for look in [FolderLook::Glass, FolderLook::Mica] {
            for view in [View::Details, View::List, View::Tiles, View::LargeIcons] {
                let v = Values { folder_look: look, folder_view: view, ..off() };
                let chosen: Vec<_> = FOLDER_BUTTONS.iter().filter(|b| (b.is_on)(&v)).map(|b| b.change).collect();
                assert_eq!(chosen, [Change::FolderLook(look), Change::FolderView(view)]);
            }
        }
    }

    #[test]
    fn the_note_says_why_frosted_does_not_show() {
        let v = Values { taskbar: true, theme: Theme::Frosted, ..off() };
        let starts = |v: Values, s: &str| assert!(taskbar_note(&v).starts_with(s), "{}", taskbar_note(&v));
        starts(v, "Opacity fades");
        starts(Values { layout: Layout::Clear, ..v }, "Frosted needs Classic");
        starts(Values { blur: Blur::Off, ..v }, "Frosted needs Transparency");
        starts(Values { blur: Blur::Refused, ..v }, "This version");
        starts(Values { blur: Blur::Refused, theme: Theme::Outline, ..v }, "Opacity fades");
        starts(Values { taskbar_supported: false, ..v }, "Paddock cannot read");
    }

    #[test]
    fn frosted_has_its_own_ranges() {
        let ranges = |v: &Values| SLIDERS.iter().filter(|s| s.page == TASKBAR).map(|s| range_of(s, v)).collect::<Vec<_>>();
        let v = Values { theme: Theme::Frosted, ..off() };
        assert_eq!(ranges(&v), [((20, 60), 1), ((40, 90), 1), ((0, 2), 4), ((0, 12), 1)]);
        assert_eq!(ranges(&Values { layout: Layout::Clear, ..v }), [((20, 60), 1), ((40, 100), 1), ((0, 20), 1), ((0, 12), 1)]);
    }

    #[test]
    fn every_theme_can_be_chosen_once() {
        for t in [Theme::Plain, Theme::Outline, Theme::Floating, Theme::Frosted, Theme::Dark, Theme::Liquid] {
            assert_eq!(THEMES.iter().filter(|o| o.3 == t).count(), 1);
            assert_eq!(START_THEMES.iter().filter(|o| o.3 == t).count(), 1);
        }
        // The window checks one of them by the first and the last id.
        assert!([&THEMES, &START_THEMES].iter().all(|all| all.windows(2).all(|p| p[0].0 + 1 == p[1].0)));
        let mut ids: Vec<i32> = ROWS.iter().map(|r| r.id).chain(PAGES.iter().map(|p| p.0)).chain(LAYOUTS.iter().map(|l| l.0)).chain(THEMES.iter().chain(&START_THEMES).map(|t| t.0)).chain(FOLDER_BUTTONS.iter().map(|b| b.id)).chain(SLIDERS.iter().map(|s| s.id)).collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }

    #[test]
    fn only_the_adjustments_of_the_layout_show() {
        assert_eq!(sliders_of(Layout::Classic), [OPACITY]);
        assert_eq!(sliders_of(Layout::Clear), [OPACITY, CORNERS]);
        assert_eq!(sliders_of(Layout::Dock), [OPACITY, CORNERS, SPACE]);
    }

    #[test]
    fn a_slider_shows_and_changes_the_same_setting() {
        for s in &SLIDERS {
            let mut v = off();
            let n = s.range.0 + 1;
            match (s.change)(n) {
                Change::Seconds(n) => v.seconds = n,
                Change::Percent(n) => v.percent = n,
                Change::TaskbarOpacity(n) => v.adjust.opacity = n,
                Change::TaskbarCorners(n) => v.adjust.corners = n as i32,
                Change::TaskbarSpace(n) => v.adjust.space = n as i32,
                Change::StartOpacity(n) => v.start_opacity = n,
                Change::TaskbarDarkness(n) => v.darkness = n,
                Change::StartDarkness(n) => v.start_darkness = n,
                _ => unreachable!(),
            }
            assert_eq!((s.value)(&v), n, "{}", s.name);
            assert!((s.text)(&v).starts_with(&n.to_string()));
        }
    }

    #[test]
    fn the_sliders_follow_the_theme() {
        let ids = |page, v: &Values| sliders_on(page, v).map(|s| s.id).collect::<Vec<_>>();
        let ranges = |v: &Values| sliders_on(TASKBAR, v).map(|s| range_of(s, v)).collect::<Vec<_>>();
        // Dark, also while Windows is light.
        for dark_mode in [true, false] {
            let v = Values { theme: Theme::Dark, start_theme: Theme::Dark, dark_mode, ..off() };
            assert_eq!(ids(TASKBAR, &v), [DARKNESS, CORNERS, SPACE]);
            assert_eq!(ids(TASKBAR, &Values { layout: Layout::Clear, ..v }), [DARKNESS, CORNERS]);
            assert_eq!(ids(TASKBAR, &Values { layout: Layout::Classic, ..v }), [DARKNESS]);
            assert_eq!(ranges(&v), [((20, 60), 1), ((0, 20), 1), ((0, 12), 1)]);
            assert_eq!(ids(START, &v), [START_DARKNESS]);
        }
        // Liquid with blur.
        let v = Values { theme: Theme::Liquid, start_theme: Theme::Liquid, ..off() };
        assert_eq!((ids(TASKBAR, &v), ranges(&v)), (vec![OPACITY, CORNERS, SPACE], vec![((40, 90), 1), ((0, 20), 1), ((0, 12), 1)]));
        let clear = Values { layout: Layout::Clear, ..v };
        assert_eq!((ids(TASKBAR, &clear), ranges(&clear)), (vec![OPACITY, CORNERS], vec![((40, 90), 1), ((0, 20), 1)]));
        assert_eq!(ids(START, &v), [START_OPACITY]);
        // Without blur.
        for blur in [Blur::Off, Blur::Refused] {
            let v = Values { blur, start_blur: blur, ..v };
            let none = Values { theme: Theme::Plain, ..v };
            assert_eq!((ids(TASKBAR, &v), ranges(&v)), (ids(TASKBAR, &none), ranges(&none)));
            assert!(ids(START, &v).is_empty());
        }
    }

    #[test]
    fn every_slider_is_where_its_name_is_drawn() {
        for theme in THEMES.map(|t| t.3) {
            for layout in LAYOUTS.map(|l| l.2) {
                let v = Values { theme, start_theme: theme, layout, ..off() };
                for page in [TASKBAR, START, FENCES] {
                    assert!(sliders_on(page, &v).enumerate().all(|(i, s)| slot_of(s) == i), "{theme:?} {layout:?}");
                }
            }
        }
    }

    /// With a window that is never shown. Another program is in front, as when blur is switched off in Windows.
    #[test]
    fn a_slider_that_goes_does_not_keep_the_keyboard() {
        PAGE.set(TASKBAR);
        create().unwrap();
        show(&off());
        FOCUS.set(OPACITY);
        show(&Values { seconds: 9, ..off() });
        assert_eq!(FOCUS.get(), OPACITY);
        show(&Values { theme: Theme::Dark, ..off() });
        assert_eq!(FOCUS.get(), PAGES[TASKBAR].0);
        close();
    }

    #[test]
    fn the_notes_tell_about_dark_and_liquid() {
        const LIGHT: &str = "Dark needs Windows' dark mode. Press Dark again to turn it on.";
        const DARK: &str = "Darkness reaches the icons and text too. Windows is in dark mode meanwhile.";
        const OFF: &str = "Without Transparency effects in Windows, Liquid shows only its edge.";
        const REFUSED: &str = "This version of Windows does not allow blur, so Liquid shows only its edge.";
        let notes = |v: Values| [taskbar_note(&v), start_note(&v)];
        let dark = Values { taskbar: true, start_on: true, theme: Theme::Dark, start_theme: Theme::Dark, ..off() };
        assert_eq!(notes(Values { dark_mode: false, ..dark }), [LIGHT; 2]);
        assert_eq!(notes(dark), [DARK; 2]);
        let liquid = Values { theme: Theme::Liquid, start_theme: Theme::Liquid, ..dark };
        assert_eq!(notes(Values { blur: Blur::Off, start_blur: Blur::Off, ..liquid }), [OFF; 2]);
        assert_eq!(notes(Values { blur: Blur::Refused, start_blur: Blur::Refused, ..liquid }), [REFUSED; 2]);
        let clear = Values { layout: Layout::Clear, ..liquid };
        assert_eq!(taskbar_note(&clear), "In Clear, Liquid has no blur.");
        // Why there is none anywhere comes first.
        assert_eq!(taskbar_note(&Values { blur: Blur::Off, ..clear }), OFF);
        let usual = notes(Values { taskbar: true, start_on: true, ..off() });
        assert_eq!(notes(liquid), [usual[0], "Opacity fades the text and icons too."]);
        // Nothing of that while the page is switched off, or the taskbar cannot be read.
        for v in [Values { dark_mode: false, ..dark }, dark, Values { blur: Blur::Off, start_blur: Blur::Off, ..clear }, clear] {
            assert_eq!(notes(Values { taskbar: false, start_on: false, ..v }), usual);
            assert!(taskbar_note(&Values { taskbar_supported: false, ..v }).starts_with("Paddock cannot read"));
        }
    }

    #[test]
    fn dark_can_be_pressed_again_while_windows_is_light() {
        let light = Values { dark_mode: false, ..off() };
        assert!(chooses(Theme::Dark, Theme::Dark, &light) && !chooses(Theme::Dark, Theme::Dark, &off()));
        assert!(chooses(Theme::Plain, Theme::Dark, &off()) && chooses(Theme::Dark, Theme::Plain, &light));
        assert!(!chooses(Theme::Liquid, Theme::Liquid, &light));
    }

    #[test]
    fn no_text_of_the_themes_is_cut() {
        let themes = || THEMES.iter().map(|t| t.3);
        for dpi in [96, 120] {
            let fonts = Fonts::new(dpi);
            let fits = |font: HFONT, s: &str, room: Rect| {
                let text: Vec<u16> = s.encode_utf16().collect();
                let mut size = windows::Win32::Foundation::SIZE::default();
                unsafe {
                    let dc = CreateCompatibleDC(None);
                    let old = SelectObject(dc, font.into());
                    assert!(GetTextExtentPoint32W(dc, &text, &mut size).as_bool());
                    SelectObject(dc, old);
                    let _ = DeleteDC(dc);
                }
                assert!(size.cx > 0 && size.cx <= scaled(room, dpi).w, "{s}: {} of {} at {dpi}", size.cx, scaled(room, dpi).w);
            };
            // Not under the line around it.
            let inside = |r: Rect| Rect { w: r.w - 4, ..r };
            for i in 0..THEMES.len() {
                fits(fonts.body, THEMES[i].1, inside(theme_place(i as i32)));
                fits(fonts.body, START_THEMES[i].1, inside(start_theme_place(i as i32)));
            }
            for s in &SLIDERS {
                let [name, _, value] = slider_place(s.page, slot_of(s));
                fits(fonts.body, s.name, name);
                fits(fonts.body, "100 %", value);
            }
            for theme in themes() {
                for blur in [Blur::Yes, Blur::Off, Blur::Refused] {
                    for (layout, dark_mode) in LAYOUTS.map(|l| (l.2, true)).into_iter().chain([(Layout::Dock, false)]) {
                        let v = Values { taskbar: true, start_on: true, theme, start_theme: theme, blur, start_blur: blur, layout, dark_mode, ..off() };
                        fits(fonts.small, taskbar_note(&v), note_place(layout));
                        fits(fonts.small, start_note(&v), start_note_place(&v));
                    }
                }
            }
        }
    }

    fn off() -> Values {
        Values {
            double_click: false, classic_menu: false, desktop_menu: false, replace_icons: false, autostart: false, animations: false, auto_hide: false, seconds: 5, percent: 30,
            auto_collapse: false, move_items: false, taskbar: false, layout: Layout::Dock, adjust: Adjust::default(), taskbar_supported: true,
            theme: Theme::Plain, darkness: 30, dark_mode: true, blur: Blur::Yes, fade: false, start_on: false, start_theme: Theme::Plain, start_opacity: 80, start_darkness: 30, start_blur: Blur::Yes, folders: false, folder_look: FolderLook::Glass, folder_view: View::Details, tighter_rows: false, folders_fit: Fit::Yes, tidied: false, tidying: false,
        }
    }

    #[test]
    fn a_switch_shows_and_changes_the_same_setting() {
        for r in &ROWS {
            let mut v = off();
            match (r.change)(true) {
                Change::DoubleClick(on) => v.double_click = on,
                Change::ClassicMenu(on) => v.classic_menu = on,
                Change::TighterRows(on) => v.tighter_rows = on,
                Change::DesktopMenu(on) => v.desktop_menu = on,
                Change::ReplaceIcons(on) => v.replace_icons = on,
                Change::Autostart(on) => v.autostart = on,
                Change::Animations(on) => v.animations = on,
                Change::AutoHide(on) => v.auto_hide = on,
                Change::AutoCollapse(on) => v.auto_collapse = on,
                Change::MoveItems(on) => v.move_items = on,
                Change::Taskbar(on) => v.taskbar = on,
                Change::TaskbarFull(on) => v.adjust.full = on,
                Change::TaskbarFade(on) => v.fade = on,
                Change::StartMenu(on) => v.start_on = on,
                Change::Folders(on) => v.folders = on,
                _ => unreachable!(),
            }
            let on: Vec<i32> = ROWS.iter().filter(|o| (o.is_on)(&v)).map(|o| o.id).collect();
            assert_eq!(on, [r.id]);
        }
    }
}
