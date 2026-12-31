# Taskbar themes

Approved on 2026-12-31. Outline, Floating, Frosted and Quiet were chosen on 2026-12-31 from six drawings, and then tried on a real taskbar.

## Why

A layout sets the shape of the taskbar. The user also wants to choose its style. It must stay lightweight, and it goes into version 1.1.0.

**Goals:** three themes and a fading taskbar, chosen on the Taskbar page; they work with the layouts that exist; everything goes back to normal when they are turned off, when Paddock closes and when it is removed.

**Not goals:** own colors, glow, other Start menus, own themes made by the user.

**Would make it a failure:** a line or shadow over a film or game in full screen, a taskbar that takes no clicks, a drawing left behind or in the wrong place, or a noticeably heavier Paddock.

## What was tried

Windows 11, build 26300, main monitor at 100 %, Dock, from another program and without code in Explorer. Everything was undone, and shape and opacity were the same afterwards.

| Tried | Result |
|---|---|
| Outline: a see-through window over the taskbar, owned by it | Works. Smooth edges, also over the hard cut ones. Clicks reach the taskbar, and Start opens |
| Floating: the same, with a drawn shadow and a fine light edge | Works |
| Frosted: a window with Windows' blur right below the taskbar, which is made see-through | Works. Sharp stripes behind it cannot be made out any more |
| Frosted, cut to shape by a region | No: the blur ignores the region. So each part needs a window of its own |
| Quiet: fading the taskbar to 35 % | Works |
| A program in full screen | The taskbar gives up its place on top, **but the line stayed over the program**. Moved right above the taskbar again, it is hidden as it should be |
| Noticing that in time | Windows' notice about a new foreground window comes when the taskbar has already changed, both on opening and on closing |
| A button that comes or goes | The shape changes at once, so a drawing that does not follow it is in the wrong place |

A second trial, before building:

| Tried | Result |
|---|---|
| Outline without an owner | No: after the first click on the taskbar it is behind it, and cannot be brought forward |
| Outline owned by the taskbar | Right with Start, clock and tray open and closed again |
| Moving both beside the taskbar at every notice | No: an owned window can end up behind its owner that way. So the line moves only when the taskbar has gained or lost its place on top, and the blur only when it is not right below |
| Full screen with that rule, before and after using Start and the tray | Line and blur are gone within 150 ms and return, exactly as the taskbar does without Paddock's windows |
| A program asks for attention (`HSHELL_FLASH`) | The notice comes, with the program's window |
| Outline and Frosted at 125 % on another monitor | Fit to the pixel |

## Approaches

1. **Own windows above and below the real taskbar. Chosen.** Nothing runs inside Explorer, and if Paddock is ended by force, they disappear with it. Costs: they have to follow the shape and the taskbar's place in the window order.
2. **Load code into Explorer.** Real colors and transparency. Rejected for the layouts already: a fault takes Explorer down.
3. **Only presets of opacity, corners and space.** Costs nothing, but allows neither a line, a shadow nor blur.

## The themes

| | Look | Layouts |
|---|---|---|
| **Plain** | As today. The standard | All |
| **Outline** | A line of 2 in the accent color around each part | All. Classic: one line along the inner edge |
| **Floating** | A soft shadow, about 14 wide, and a fine light edge | All. Classic: the shadow falls to the inside of the screen |
| **Frosted** | What is behind the taskbar shows through blurred, with a fine light edge | Classic and Dock |

- The theme is one choice for all layouts, and adjustments stay as they are.
- Frosted has its own opacity, 40 to 90 %, at first 70 %, because at 100 % nothing would show through. Icons fade with it, as with the opacity today.
- Frosted has corners of 0, 4 or 8, because Windows rounds a blurred window only like that. The corners set for Dock are kept and return with another theme.
- Frosted is not offered in Clear: it would need a window for every single button. The settings say so. If Clear is chosen while Frosted is on, Plain is shown.
- The accent color, light and dark follow Windows at once.

## Quiet is a switch

**Fade when not in use** can be combined with every theme, Plain too. Off by default.

- One second after the last use, the taskbar and its drawing fade to 35 % within 300 ms.
- They return within 150 ms when the mouse comes to the taskbar, when it has the keyboard, and when Start or one of its menus is open.
- They also return for 5 seconds when a program asks for attention.
- Each monitor's taskbar fades by itself.
- With animations off in Paddock or Windows, it changes without a fade.

## Settings

```
 Taskbar   | Customize the taskbar                       [on]
           | ( ) Classic    ( ) Clear    (o) Dock
           | Theme
           | (o) Plain ( ) Outline ( ) Floating ( ) Frosted
           | Opacity          -----------o  100 %
           | Corners          -------o----  14
           | Space            ----o-------  6
           | Full width                                  [off]
           | Fade when not in use                        [off]
```

The themes are radio buttons with small drawings, like the layouts, with the same keyboard and screen reader support. Changes apply at once.

## Behavior

- The drawing follows the shape in the same step, also while it moves. Shape and drawing never come from different readings.
- It is on every monitor, with each one's scaling, at every edge, and never reaches onto the next monitor.
- It takes no clicks and no keyboard, and is not in Alt+Tab.
- With every notice about a new foreground window, the drawing is put right beside its taskbar again. So a program in full screen covers both.
- While a taskbar is hidden or sliding, or its shape is not known, there is no drawing.
- High contrast: no theme and no fading. Transparency effects off in Windows: Frosted is shown as Plain.
- If Windows refuses the blur, Frosted is shown as Plain, and the settings say so. Blur uses a function that Microsoft does not document (`SetWindowCompositionAttribute`), only on Paddock's own window.
- Explorer restarts: the drawings are made again with the new taskbar.

## Undoing

The windows are Paddock's own, so nothing of them can stay. Opacity is returned as it is today, on every way out.

## Lightness

- Plain without fading: nothing new is loaded.
- A drawing is made only when shape, color or scaling changes, not regularly.
- Fading needs the mouse's place. Paddock gets its movements already, for the double-click on the desktop. No timer runs while nothing changes.
- Private memory may grow by 1 MB at most with three monitors, and idle processor use stays close to zero. More than that is reported before anything is merged.

## Left to the builder

Rules (which drawing for which layout, corners, when to fade) go in `src/taskbar.rs` with unit tests, the windows in a new `src/win/taskbar_theme.rs`. Strength of the shadow and the light edge are judged by eye, on light and dark wallpaper.

**Not tried yet, so checked first:** the notice when a program asks for attention, the drawing while buttons slide, 125 % scaling, and blur in light mode. If one does not work, that is reported and not worked around in silence.

## Done when

- Unit tests cover drawings for each layout and edge, corners in Frosted, and each reason to fade or return.
- By hand, for each theme: open and close programs, Start, tray, a full-screen program, all monitors, turn off, exit, end by force.
- Memory and processor use are measured and in `docs/release-check.md`; README and the notes for 1.1.0 name the themes and their limits.
