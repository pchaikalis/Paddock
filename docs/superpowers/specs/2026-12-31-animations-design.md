# Animations: design

2026-12-31. Follows [desktop fences](2026-12-30-desktop-fences-design.md) and [taskbar layouts](2026-12-30-taskbar-design.md).

## Why

Everything in Paddock jumps straight to its end state. Most of it happens many times a day: with "Auto collapse" on, each fence opens and closes whenever the mouse passes. Short movements make it calmer and show where things come from and go to. Paddock must stay as light as it is.

## What the user sees

| Animation | From and to | Time |
|---|---|---|
| Opening and closing a fence | The items slide out from under the title bar, and back. By pointing at it (Auto collapse), the arrow, or the menu. A fence at the bottom of the screen opens upwards and its title stays where it is | 180 ms |
| Dimming and waking (Auto hide) | The opacity changes gradually | 200 ms to dim, 150 ms to wake |
| Hiding and showing all fences | They fade out and in. With a double-click on the desktop or from the tray menu | 150 ms |
| Scrolling | The items glide to where the wheel sends them | 120 ms |
| Dock and Clear | The shape grows, shrinks and moves with the buttons when a program opens or closes | 150 ms |

All start fast and end slowly (cubic ease-out).

**Interrupted:** a movement that gets a new goal goes on from where it is. Leaving a fence that is still opening closes it from there. Turning the wheel again adds to the goal.

**Setting:** General > **Animations**, "Move and fade fences and the taskbar smoothly". On by default, also for existing users. Paddock does not animate either while "Animation effects" is off in Windows, or in a remote desktop session. Everything then works as today.

## Not included

- Changing the taskbar layout or its settings, turning it on or off: at once, as today.
- Desktop icons when hiding: they belong to Explorer and disappear at once while the fences fade.
- Highlight under the mouse, icon size with Ctrl + wheel, items moving aside while dragging.
- Moving, bouncing or enlarging taskbar icons: Windows draws them.
- Settings for speed or style.

## Limits

- No new dependencies. Nothing runs inside Explorer.
- At rest there is no extra processor use, timer or picture.
- The logic never waits for a picture: settings, saving and the open or closed state change at once. Only what is on the screen follows.

## What was tried

Windows 11 26H2, three monitors, on this PC.

| Tried | Result |
|---|---|
| Drawing a whole fence | 3.6 ms (320×240), 7 ms (480×360), 19 ms (900×600), 21 ms (the same at 125 %) |
| Showing a finished picture with another height and opacity | 0.5 to 2.1 ms |
| Changing only the opacity | 0.1 ms or less |
| How Windows moves the buttons when a program opens or closes | The first ones slide about half a button, in about 250 ms. When one opens, the end of the row jumps out at once |
| Reading the buttons meanwhile | Usually 17 ms for one taskbar, up to 105 ms. So the reading thread alone cannot also move the shape smoothly |
| Setting a new shape | 1 to 3 ms |
| Moving three taskbars from a second thread while the first reads | 60 steps per second. 4 of 94 steps came late, the worst by about 50 ms |

## Approaches

1. **Animate what is there now. Chosen.** One picture of the fence is shown with changing height and opacity, by the same Windows call as today. Small, and the memory is needed only while something moves. Cost: scrolling very large fences runs at 30 to 50 steps per second instead of 60.
2. **DirectComposition (graphics card).** The smoothest, also for large fences. Costs: a graphics device that stays in memory, which the first design ruled out, and rewriting all drawing.
3. **`AnimateWindow` and the like.** Windows' own animations do not work with windows that have per-pixel transparency, as fences do.

## How

### Movement rules: `src/motion.rs`, without Windows calls

A value on its way: from, to, start, duration. It answers its value at a time, whether it has arrived, and can take a new goal. The caller passes the time in, so tests need no clock.

### Steps

Steps come from a small thread that exists only while a fence moves. It waits for the screen's next frame (`DwmFlush`) and posts a message to the main window, but not while the previous one is still unhandled. Fences are drawn on the main thread, as today. A late step skips ahead, so a movement never takes longer than planned. If waiting for a frame fails, it waits 16 ms, and if Windows does not wait at all, 8 ms. The clock starts with the first step, so a slow start does not skip half the way.

### Fences

- **Open and close:** the open fence is drawn once. Each step shows part of that picture, title included, and rounds the corners at the moving edge. The last step is an ordinary redraw, and the picture is freed.
- **A change meanwhile** (an icon arrives, a folder changes, the highlight moves): the picture is drawn again, and the movement goes on.
- **Fades** change only the opacity, without drawing. A fence can open and wake at the same time.
- **Hiding:** a fence that fades out counts as hidden from the start. It ignores the mouse and is really hidden at the end.
- **Scrolling** redraws the fence at each step. A click hits what is on the screen. Wheel steps smaller than one notch, as touchpads send, apply at once: they are smooth already.
- **Place:** whoever asks for a fence's place or size while it moves gets the end state, except for finding what is under the mouse.
- Windows reports a changed setting when the desktop icons are hidden. As long as the monitors are the same, moving fences are left alone.
- **At once, ending any movement:** dragging or resizing the fence, a change of monitors or scaling, Explorer restarting, Paddock starting or closing, uninstalling.

### Taskbar

- A second thread moves the shapes. It exists while Clear or Dock is on and animations are on, and sleeps while nothing moves. The first one only reads and passes on the goal; the second is then the only one that sets shapes.
- Dock: bars are paired in order if their number is the same, otherwise by overlap. Clear: tiles belong to a button, recognized by its UI Automation id and its count among equal ids. A new shape grows from its middle, one that is gone shrinks to its middle.
- **No button is cut that was there before.** Measured: Windows reports the final places up to 350 ms before the buttons slide, or late and only in part. So while they slide, each button counts from its old place to its new one, neighbours are joined, and an end that moves outward reaches half a button further at once, at the left or right of the screen a whole one, because there Windows moves them that far. As soon as one taskbar tells that its buttons move, the others loosen their shapes the same way, before they are read. The place of a button that is gone stays as well, because of several with equal ids another one may still be sliding away from it. The shapes shrink to the buttons once the reports have been quiet for 500 ms. In Clear the tiles are therefore one for about a second. A movement that is noticed late starts up to 50 ms ahead.
- A taskbar that has just come up and whose buttons cannot be read yet is shown whole.
- Not certain: if Windows answers very late, an icon at the end can still be cut for a moment.
- A taskbar that hides itself, a new one after Explorer restarts, and one whose buttons cannot be read: at once, as today.
- **Undoing comes first:** switching off, closing, a crash and uninstalling stop the movement before the taskbar is given back, so that no late step can cut it again.

## Done when

- All five movements look right on the three monitors, at 100 % and 125 %, and at each edge for the taskbar.
- Fences up to 480×360 move with 60 steps per second, with at most one in twenty late. For 900×600 the same holds for opening and fading.
- Two seconds after the last movement, processor use is as before, and private memory is at most 0.3 MB more than without animations. While fences move, it stays under 10 MB with the fences of this PC.
- Interrupting any movement leaves no fence half open, half faded or unreachable.
- With the setting off, or animation effects off in Windows, everything behaves as in the version before.
- The taskbar is normal after switching off, closing, ending by force and starting again, and a crash, each in the middle of a movement.
- The movement rules, pairing of shapes and the "no button is cut" rule have unit tests. Results are in `docs/release-check.md`.
