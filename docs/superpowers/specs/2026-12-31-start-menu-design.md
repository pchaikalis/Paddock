# Start menu themes

Settings get a page **Start menu**. The first thing on it are the themes the taskbar has: Plain, Outline, Floating, Frosted.
[Dark and Liquid](2027-01-02-dark-and-liquid-themes-design.md) came later.

## Why

The taskbar can have a theme since `feat/taskbar-themes`, and Start opens right above it with none. Both should be able to
look the same. More settings for Start can follow on the same page later.

## What the user gets

```
Start menu
  Customize the Start menu                     [ on ]
  Returns to normal when you close Paddock

  [ Plain ]  [ Outline ]  [ Floating ]  [ Frosted ]

  Opacity            ----o---   80 %       (only with Frosted)

  Opacity fades the text and icons too.
```

- The page is below Taskbar. The switch is off by default, the theme then Plain.
- The theme is its own choice, not tied to the taskbar's, and does not need "Customize the taskbar".
- **Outline:** a line of 2 px in the accent color around the panel, right outside its edge.
- **Floating:** a soft shadow around it and a thin light edge.
- **Frosted:** the panel lets through what is behind it, blurred. Opacity 60 to 90 %, 80 at first.
- The theme stays around the search results, which take the same place.
- The drawing appears in about 120 ms when the panel has stopped sliding, and is gone at once when it closes. Without
  animations it appears at once.

## Not part of it

- Layouts, sizes, other corners, hiding "Recommended": Windows gives no way to do so from outside.
- "Fade when not in use": Start closes when it is not in use.
- Notification center, quick settings and other panels.
- Anything that runs inside Windows' own programs.

## What was tried

31 December 2026, Windows 11 build 26300, main monitor at 100 %, Start in the middle.

- Start is the window "Start" of `StartMenuExperienceHost`. It fills the screen and is empty outside the panel. The window
  "Search" of `SearchHost` is around the panel with 12 px on each side, and is in front while Start is open. The panel's
  corners have a radius of 8.
- Both are in a layer above all normal windows. A window of ours shows only outside the panel. A test line of 3 px right
  outside the edge fitted, and Start stayed open and in front.
- Opening: `EVENT_OBJECT_UNCLOAKED` (0x8018) for both, the panel slides for about 200 ms, then
  `EVENT_OBJECT_LOCATIONCHANGE` for "Start". Closing: `EVENT_OBJECT_CLOAKED` (0x8017) for "Search" at the beginning of the
  slide, for "Start" at its end. While typing in the search, "Start" is cloaked and "Search" stays with the same size.
- `WS_EX_LAYERED` with 70 % on both windows is accepted and stays when Start is opened again. A blurred window below hides
  what is behind well. Text and icons fade as well: at 70 % small text was faint, so 80 is the start value and 60 the lowest.
- Afterwards style and look of both windows were as before.

Added the same day, before building:

- **The panel can be narrower than "Search".** On the monitor with 125 % it is 803 px wide while "Search" is 1000. As soon as the
  user types, "Start" is cloaked and the panel fills "Search" less 12 on each side. So while "Start" is there, left and right
  come from Start's own search box (UI Automation, `SearchBoxToggleButton`, 33 inside the panel); top and bottom always come
  from "Search". The user chose this on 31 December. The answer takes 1 to 17 ms, and follows the panel while it slides.
- Opened on another monitor, "Search" is moved and sized up to 45 ms after it is uncloaked, "Start" before.
- Win + S: "Search" alone, same margins. "Show all": the panel stays as it is. Quick presses: the last notice of "Search" tells the state;
  "Start" can stay uncloaked between two of them.
- Buttons at the left, a taskbar that hides itself, transparency off: the same rules fit. Light mode: Start was not seen, to be checked at the end.

Added on 2 January 2027, measured at 100 %, for **a Start with a phone linked**:

- A button (`ShowHideCompanion`) stands beside the search box, which is shorter by as much. So the panel, taken from the box, was 30 too
  narrow at the right. With the phone's panel open, Start's panel moves to the left, out of the place of "Search", and no theme showed.
- The child `TopLevelRoot` of Start is as wide as the panel less 1 on each side, with and without the phone's panel. The phone's panel is a
  group beside it (class `NamedContainerAutomationPeer`), also less 1 on each side, with the same top and bottom as Start's panel.
- Windows was not found to tell when the phone's panel opens or closes.

## Approaches

1. **Draw around it, and change Start's opacity only for Frosted, only while it is open.** Chosen. Outline and Floating never
   touch Start. A Start menu that is closed is always normal, so there is hardly anything to undo.
2. Outline and Floating only. The safest, but without one of the four themes that were asked for.
3. Code inside Start (as Windhawk or StartAllBack do). Could change colors, corners and layout. Breaks with updates of
   Windows, can crash Start, and is against Paddock's rule to run nothing inside Windows' programs.

## How

- `src/start_menu.rs`, pure and tested: settings, `panel_of(search, dpi)`, what to show in which state.
- `src/win/start_menu.rs`: one thread, only while the switch is on and a theme other than Plain is chosen. It waits for the
  notices above from these two programs, and has no timer while Start is closed.
- Left and right of the panel come from `TopLevelRoot`, and from the search box only if that is missing. An open panel of a phone is a
  second part, with its own line and blur. While Start is open and a phone is linked, both are looked for 5 times a second. If they have
  changed, the theme goes, Start is solid, and it comes back when they stand still, after about 0.3 s. This takes 60 to 190 ms of
  processor time in 5 s.
- The drawing (`taskbar_theme::paint`, `room`) and the blur window are shared with the taskbar's themes. What both need moves
  to a place of its own. The taskbar's behavior does not change.
- The panel's place is read every time it opens, and when "Start" comes or goes meanwhile. If "Search" is not there, has no size, is not on one monitor, or the panel
  would be larger than the monitor's work area, or Start does not tell where its search box is, nothing is drawn.
- Frosted: Start opens solid. When the panel stands, the blur appears below and the opacity goes down in the same steps. At the
  first notice of closing the opacity is 100 % again and the blur is gone.
- The programs of Start can end and start again. Then the windows are looked for again.
- Undo when the switch goes off, when Paddock closes, and after a crash: opacity 100 %, and the style bit gone if Paddock set
  it. Ended by force while Start is open: the opacity can stay until Paddock, or Start's own program, starts again.
- No themes in high contrast. Frosted needs "Transparency effects" and a Windows that allows the blur. Otherwise Plain
  is shown and the note on the page says why, as on the page Taskbar.
- Settings from older versions load, with the switch off.

## Still to check, first thing in the plan

Nothing is written before these are known. If one fails, the user is told and decides.

- Scaling of 125 %, and Start on the other monitors, also when it opens there after another one.
- Buttons at the left (Classic), the larger and smaller Start, "Show all". The panel for a phone beside it was missed here, and the
  themes did not fit it in 1.1.0 and 1.1.1. Added on 2 January 2027, see above. Not checked at 125 %.
- Search opened by itself (Win + S, the search box on the taskbar).
- A taskbar that hides itself, and one with a theme: the two drawings must not cover each other or the taskbar's buttons.
- Light mode, and "Transparency effects" off.

## Done when

- Each theme fits the panel to the pixel at 100 % and 125 %, on every monitor.
- Nothing is left on the screen 100 ms after Start begins to close, also when Win is pressed quickly several times.
- Start opens as fast as before, takes the keyboard, and every click goes to what it is meant for.
- At rest no processor time. At most 0.5 MB more memory than without it. More is told to the user before merging.
- After switching off, closing, a crash and a restart of Start's programs, both windows are as Windows made them.
- Older versions of Windows 11, where Start is built in another way: not tested here, and the documents say so.
