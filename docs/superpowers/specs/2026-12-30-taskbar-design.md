# Taskbar layouts

Approved on 2026-12-30. The three layouts were chosen on 2026-12-30 from a clickable drawing and then tried on a real taskbar.

## Why

Paddock tidies the desktop; the taskbar is the other part of it that is always in view. The user picks one of three popular looks and adjusts it. It must stay lightweight.

**Goals:** a Taskbar category in the settings; three layouts; adjustments that show at once; everything goes back to normal when it is turned off, when Paddock closes and when it is removed.

**Not goals:** replacing the taskbar, new buttons or widgets, own colors, other Start menus, themes.

**Would make it a failure:** a taskbar that cannot be used, icons that are cut off, or a changed taskbar left behind after Paddock is gone.

## What was tried

Windows 11 26H2, build 26300.10251, main monitor at 100 %, from another program and without loading code into Explorer.

| Tried | Result |
|---|---|
| Cutting the taskbar to rounded shapes (`SetWindowRgn`), with button positions from UI Automation | Works. Stayed in place for the 2 seconds it was watched |
| The same, with one shape per button | Works |
| Left alignment (`TaskbarAl` and the `TraySettings` message) | Works at once, without restarting Explorer |
| Opacity of the whole taskbar (layered window) | Works, and fades the icons with the bar |
| See-through background (`SetWindowCompositionAttribute`) | No effect. So own colors are out as well |
| Undoing all of it | Works. Windows gives each taskbar a region the size of its window, and that has to be put back, not removed |

A second trial, on all three monitors (100 % and 125 %):

| Tried | Result |
|---|---|
| Start, a button's menu, the tray arrow and the clock, in Dock and Clear | All open whole. A click beside a shape reaches the desktop |
| Opening and closing a program | Explorer sends a notice at once. The buttons then slide for up to 0.8 s |
| Notices caused by Paddock | Setting a shape causes some too, so an unchanged result must not set it again |
| The first question to UI Automation | Can come back empty, so an empty answer is asked again before it counts |
| Private memory for UI Automation | 1.5 to 1.7 MB |

So the shape is read again until the buttons are still. A change only in the tray sends no notice that was seen; for that, the taskbar is also read every 15 seconds.

A taskbar at another edge works the same way. One that hides itself leaves a strip of 2 pixels on the screen, which a
shape would cut away. So while any part of the taskbar is off the screen, all that is on it stays visible.

After Explorer restarts, the new taskbar can stay empty for 10 seconds and longer. So a taskbar that is new, or whose
buttons cannot be read, is read again every second, for up to a minute.

## Approaches

1. **Shape the real taskbar from outside. Chosen.** Small, nothing runs inside Explorer, and Start, tray and notifications stay Windows' own. Costs: no own colors, and shapes have hard edges without smoothing.
2. **Load code into Explorer**, as Windhawk and TranslucentTB do. Allows real transparency and colors. Costs: a fault takes Explorer down, Windows updates break it, and antivirus programs dislike it.
3. **Draw an own taskbar.** Total freedom. Costs: tray, notifications, jump lists and previews all have to be rebuilt, and memory use is many times higher.

## The layouts

| | Classic | Clear | Dock |
|---|---|---|---|
| Look | Full width, buttons at the left | No bar: each button is its own small tile | A rounded bar around the buttons, another around tray and clock |
| Buttons | At the left | Where Windows has them | Where Windows has them |
| Opacity, 40 to 100 % | Yes | Yes | Yes |
| Corners, 0 to 20 | No | Yes | Yes |
| Space around the buttons, 0 to 12 | No | No | Yes |
| Width: fits the buttons, or full | No | No | Yes |

- Standard values: opacity 100 %, corners 8 (Clear) and 14 (Dock), space 6, fits the buttons.
- Each layout keeps its own values.
- The opacity is for the whole taskbar, icons too. The settings say so.
- The color stays the one from Windows. The settings say where to change it.
- Dock at full width is one rounded bar, set in a little from the edges of the screen.

## Settings

A fourth category, **Taskbar**, between Desktop and Fences:

```
 General   | Taskbar
 Desktop   | Customize the taskbar                       [on]
 Taskbar < | ( ) Classic    ( ) Clear    (o) Dock
 Fences    | Opacity          -----------o  100 %
           | Corners          -------o----  14
           | Space            ----o-------  6
           | Full width                                  [off]
```

- Off by default. Turning it on starts with Dock.
- The layouts are radio buttons, each with a small drawing. Only the adjustments of the chosen layout show.
- Changes apply at once and are saved, like all others. Same drawing, keyboard and screen reader support as the other pages.

## Behavior

- It applies to the taskbars on all monitors, with each one's scaling, and at whichever edge they are.
- When buttons appear, go or move, the shape follows within 200 ms. If it grows, it grows first: no button may stay cut off.
- Explorer restarts, a monitor or the scaling changes: it is applied again.
- If the buttons cannot be read, or none are found, that taskbar gets its normal shape and the settings say that this version of Windows is not supported. Never guess a shape.
- What is cut away belongs to the desktop or window behind it, clicks too.
- The room Windows keeps free for the taskbar does not change.

## Undoing

- **The alignment** is the user's setting. Its earlier value, or that there was none, is saved before it is changed. It returns when Classic is left. If the user has meanwhile changed it in Windows, theirs stays.
- **Shape and opacity** are never saved by Windows. They return to a region the size of the window and to the earlier window style.
- All of it is undone when it is turned off, at exit, at sign-out, on a crash that can be caught, and when Paddock is removed.
- After being ended by force, the shape stays until Paddock starts again or Explorer restarts. The next start, or the uninstaller, undoes it from what was saved.

## Lightness

- With the feature off, nothing of it is loaded.
- Follow changes through Windows' notices about Explorer (`SetWinEventHook`), gathered for a moment, not by asking all the time.
- UI Automation is read away from the interface. Paddock's private memory may grow by 2 MB at most, and idle processor use stays close to zero. If UI Automation costs more, it moves to a short-lived helper process, as icons already do.

## Left to the builder

The rules (shapes from button positions, what to undo) go in `src/taskbar.rs` with unit tests, the Windows part in `src/win/taskbar.rs`. What is under "Not tried yet" is checked at the end, with the user's consent.

## Done when

- Unit tests cover shapes for one, many and no buttons, joined and separate parts, scaling, and every way of undoing the alignment.
- By hand, for each layout: open and close programs, Start, tray, clock and jump lists; all monitors; restart Explorer; turn off, exit, end by force and start again, uninstall.
- Memory and processor use are measured and in `docs/release-check.md`.
