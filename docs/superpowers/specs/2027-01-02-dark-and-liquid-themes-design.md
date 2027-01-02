# Dark and Liquid

2 January 2027. Built, and corrected where it turned out differently. Follows [taskbar themes](2026-12-31-taskbar-themes-design.md),
[Start menu themes](2026-12-31-start-menu-design.md) and [animations](2026-12-31-animations-design.md).

Two more themes for the taskbar and the Start menu. **Dark** is darker than Windows' own dark mode. **Liquid** looks like a
piece of glass and moves like a liquid.

## Why

The user asked for these two, and for animations of its own for Liquid. Paddock must stay as light as it is.

**Decided by the user on 2 January 2027, from mockups:**

| Question | Choice |
|---|---|
| How dark | A slider, 20 to 60 %, at first 30 % |
| Dark while Windows is in light mode | Paddock switches Windows to dark mode and puts it back afterwards |
| How Liquid moves | Lively: it swings a little past its goal |
| Liquid's light | It runs once around Start when that opens. No light under the mouse |

**Not goals:** real refraction, a dark look for other windows, menus or quick settings, own colors, moving icons, sounds,
settings for speed, anything that moves while the user does nothing.

**Would make it a failure:** text that cannot be read, an icon that is cut while Liquid swings, Windows left in dark mode
after Paddock is gone, or processor time at rest.

## What the web says

| Source | What it gives | Used here |
|---|---|---|
| [Apple, "Meet Liquid Glass"](https://developer.apple.com/videos/play/wwdc2025/219/) | Its glass is recognized by bending light at the edge, by highlights from a light source, and by a gel-like movement. Larger pieces look thicker. With reduced motion the elastic part is off, with reduced transparency it is frostier | Bright edge with a light from one side, swinging, both switched off by Windows' settings |
| [kube.io, refraction with CSS and SVG](https://kube.io/blog/liquid-glass-css-svg) | The bending happens only in a rim. The highlight is a rim light whose strength depends on the angle between edge and light | The arithmetic of the edge |
| [Nielsen Norman Group on Liquid Glass](https://www.nngroup.com/articles/liquid-glass/) | See-through controls over busy pictures are hard to read, and controls that always move distract | Blur wherever Windows allows it, movement only after something has happened |
| [Microsoft, color in Windows](https://learn.microsoft.com/windows/apps/design/signature-experiences/color) and [layering](https://learn.microsoft.com/windows/apps/design/signature-experiences/layering) | Darker means further back. Surfaces get an outline of 1 | Dark's fine line |
| [Microsoft, best practices](https://learn.microsoft.com/windows/apps/get-started/best-practices#user-experience-ux) | Windows 11 avoids pure black and white | Starts at 30 %, not at black |
| [Microsoft, acrylic](https://learn.microsoft.com/windows/apps/design/style/acrylic) | Blur costs graphics power, and is off without "Transparency effects" and in battery saver | Liquid also has a look without blur |
| [Microsoft, motion](https://learn.microsoft.com/windows/apps/design/signature-experiences/motion#usage) and [animations](https://learn.microsoft.com/windows/win32/uxguide/vis-animations#guidelines) | 167 to 333 ms, fast at first. The older guide advises against overshooting | Liquid is at its goal after 150 ms; only the swing comes after that, and only outward |
| [gHacks on TranslucentTB](https://www.ghacks.net/2023/06/05/how-to-fix-translucenttb-not-working/), read only as a search result | Tools that change the taskbar itself can stop working after an update of Windows | Paddock goes on drawing beside the taskbar |

## What is possible

| Wish | With Paddock's windows |
|---|---|
| Blur, bright edge, light that moves, a shape that swings | Yes |
| Round ends on blurred glass | **Yes, new.** Windows rounds a blurred window by 8 at most and ignores regions. But a blur window that is a little smaller fits into a rounder shape. What stays free is a ring of up to 4, which looks like the clear edge of glass |
| A dark background with icons as bright as before | No. Paddock can lay black over the taskbar, or black behind a see-through Start. Both darken icons and text by the same amount. Only code inside Explorer could tell them apart |
| Bending what is behind | No. It needs the pixels behind: constant screen capture, or a graphics device that stays in memory. The first design ruled that out |
| Icons or the Start panel that wobble | No. Windows draws them |

## What was tried

2 January 2027, Windows 11 build 26300, with test windows only. The real taskbar and Start were not touched.

| Tried | Result |
|---|---|
| Blur with a round region, in both ways Windows has | The blur ignores it |
| A taskbar stand-in with corners of 14 and 22 at 70 %, and a blur window smaller by 0.293 x (corner - 8) below it | Fits. Nothing of the blur shows outside |
| Redrawing the glass edge 60 times, without any saving | 0.7 ms each for 1920x48, 1.4 ms for 3840x72, 3.7 ms for a Start panel of 838x870. Showing it: 0.1 to 0.2 ms |
| Processor time for these 60 steps | 31 to 94 ms at 1920 to 2560 wide, 125 ms at 3840, 234 ms for the panel. Windows counts in steps of 16 ms |
| Memory for one picture, while it is there | 0.35 MB, 1.1 MB, 2.8 MB |

Contrast of white text on Dark, calculated for a taskbar of #202020: 16.3 without it, 8.6 at 30 %, 5.6 at 45 %, 3.4 at 60 %.
So at 60 % small text is below the usual 4.5.

**On the real desktop**, 2 January 2027, two monitors at 100 %. Everything was undone and compared with before:

| Tried | Result |
|---|---|
| Switching Windows' mode from dark to light and back by program | The taskbar follows within half a second after the call, which itself takes 230 to 430 ms. The mode of apps stays as it is |
| Black behind a real Start at 70 % | Start opens and has the keyboard. The picture is 70 % of the solid one, so nothing behind shows through. Windows' ready-made black window (`SS_BLACKRECT`) is gray: paint it |
| The underline, measured on both taskbars | Its last row is 42 of 48. A part that is thinner by 2 ends after row 43, so 2 is right in Dock. A drop in Clear ends 2 earlier, so it gets thinner by 1. Not checked at 125 % |

## Approaches

1. **More in the picture that is there, and the blur that is there. Chosen.** Dark and Liquid are new ways to paint the same
   click-through window. No new window types and no new dependency. Costs: no real refraction, and Dark darkens icons.
2. **A graphics device with Windows' composition effects.** Smoother. But Windows' ready effects have no custom shaders,
   memory would grow several times over, and all drawing would be new.
3. **Windows' magnifier with a color matrix over the taskbar.** In theory darkens only the background. It has to copy the
   taskbar all the time, which ends "close to zero when idle".

## Dark

A layer of black and a fine line: white at 16 %, 1 wide, inside the edge.

| | Look |
|---|---|
| Dock, Clear | Black over each part, with its corners. Parts that lie over each other while they move melt together, as with Liquid |
| Classic | Black over all of it, the line only on the side facing the screen |
| Start and search results | Black fills the place of the panel, and Start becomes see-through by the same percentage. The line is right outside the panel, over black |

- **Darkness**, 20 to 60 %, at first 30 %, one value for the taskbar and one for Start. In Dark it takes the place of the
  Opacity slider: the taskbar is solid then. Corners and space are those of the layout.
- The accent color is not used. Windows' own accents on buttons stay, darker.
- It needs no blur, so "Transparency effects" make no difference.
- No animation of its own. On Start it appears in 120 ms as the others do. The black is there first and then Start gets
  see-through, so the wallpaper never shows through. Where the search results will be wider than the panel, the search window stays solid
  until the black is as wide. There they can be brighter for a moment.

### Windows' dark mode

"Choose your default Windows mode" in Windows has one value for taskbar, Start and notifications together. Apps have another one, which Paddock leaves alone.

- When Dark is in use on the taskbar or Start and Windows is light, Paddock saves the earlier value, switches to dark and tells
  Windows. In use means: its page is switched on and Dark is chosen.
- It goes back when Dark is used nowhere any more, when Paddock closes or crashes, and when it is removed. After ending by force it
  goes back at the next start if Dark is no longer used, otherwise when that one closes.
- **The user has the last word.** If they choose light in Windows while Dark is on, it stays light and Paddock forgets the
  earlier value. Dark is then shown as Plain and the page says why, also after a restart, until they choose Dark again or
  switch the page off and on.
- In high contrast nothing is switched, either way, until it is over. Only removing Paddock gives the earlier mode back there too: no
  later start could do it.
- If it cannot be saved or switched, Dark is shown as Plain with the same note.

## Liquid

| | Dark mode | Light mode |
|---|---|---|
| Glass | Blur below, the taskbar at 70 % | The same |
| Light from the upper left | White on edges that face it, up to 88 %, and about half of that at the lower right | The same |
| Edge | Inside 8 it fades into the glass. Where no light falls it is darker by up to 16 % | By up to 10 % |
| Sheen | 5 % white at the top, nothing at the bottom | The same |

- **Dock:** corners 0 to 20, at first 20, so the ends are round. **Classic:** the edge only on the side facing the screen.
- **Clear:** every button is a drop, with the same edge but no blur, because that would need a window for each. Same opacity and corners.
  Drops that lie over each other while they move melt together: the one in which a pixel lies deepest decides its color. Where two
  overlap by less than 16, a faint edge can show between them.
- **Start and search results:** blur below and Start at 80 %, as with Frosted. The bright edge is 2 wide, right outside the
  panel, whose corners stay at 8 because Windows sets them.
- Its own opacity (taskbar 40 to 90 %, at first 70) and corners are kept apart from the layout's, as with Frosted. Start
  uses the same opacity for Frosted and Liquid.
- The accent color is not used. Glass takes its color from what is behind.
- **No blur** ("Transparency effects" off, or Windows refuses): glass edge and movement stay, the taskbar has the layout's
  own opacity and corners, Start stays solid, and the page says why. It is not replaced by Plain.
- **High contrast:** no theme, for both Dark and Liquid.

### How it moves

| What happens | Movement | Time |
|---|---|---|
| A program opens or closes: a part gets longer | Its end moves as today and is there after 150 ms. Then it swings out by a tenth of the way, 6 at most, and comes back | 400 ms |
| A part gets shorter | It flows in slowly and does not swing | 320 ms |
| A part gets longer by 16 or more | It gets thinner by up to 2 on both sides, 1 in Clear, and returns, as if its volume stayed the same | 200 ms |
| A new drop in Clear, or one that goes | Grows from its middle and swings, or shrinks to it | As above |
| Start opens | When the panel stands, the edge appears in 120 ms and its light runs once around | 520 ms |
| Start closes | Gone at once, as today | |
| Nothing | Nothing moves | |

- **No icon is cut.** An end that moves outward is never behind where it is today. The swing only goes outward, never into
  the next part or past the taskbar. The rules of "No button is cut" from the animations stay as they are.
- Programs that open shortly after each other share one movement. If Windows tells of a button late, the edge jumps there in one step,
  as with the other themes, so that the icon is not cut.
- Interrupted: a new goal goes on from where it is. Typing in Start does not start the light again; it runs once each time Start opens.
- **Animations off in Paddock or Windows, or a remote session:** Liquid keeps its look and stands still. Shapes change at once, as today.
- Dark, Outline, Floating and Frosted move as today.

## Settings

Six themes in one row, each 70 wide with 8 between, same height as now. Labels and accessible names as for the others.

```
 Theme    [Plain][Outline][Floating][Frosted][Dark][Liquid]
 Darkness       --o---------   30 %      (Dark, in place of Opacity)
 Opacity        -----o------   70 %      (Liquid: 40 to 90)
 Corners        -----------o   20
```

- Start shows Darkness with Dark, and Opacity with Frosted and with Liquid while it has blur.
- Notes, one line each, tell: that Dark darkens icons and turns on Windows' dark mode, that Dark needs dark mode, that Clear
  has no blur, and that without "Transparency effects" Liquid shows only its edge.

**Going back to 1.1.1 or older:** those versions do not know "Dark" and "Liquid", take the settings file for damaged, keep it as
`settings.damaged-1.json` and start empty. The release notes say: choose another theme first. From now on an unknown theme
is read as Plain, so this does not happen again.

## Lightness

- Nothing new runs or is loaded while another theme is chosen. No new thread, no dependency.
- At rest no processor time. Liquid's pictures are freed after the last step.
- One swing of the taskbar: at most 50 ms of processor time for each monitor up to 3840 wide. The light around Start: at most
  60 ms, by leaving out the middle of the panel.
- Private memory at rest at most 0.2 MB more than Frosted, and 1 MB more than Plain as decided for the themes. While the light runs around Start, 3 MB more for half a second.
- More than that is reported to the user before anything is merged.
- **Start with a phone linked** is looked at 5 times a second while it is open, see [Start menu themes](2026-12-31-start-menu-design.md).

**Measured** on 2 January 2027: at rest 0.03 MB more than Frosted and 0.34 MB more than Plain. Opening Start with Liquid takes 45 ms.
One program that opens or closes takes 127 ms with Liquid on two taskbars together, about 64 ms for each monitor. **So the limit of 50 ms is
missed.** 36 of the 64 ms are also needed with Plain, and Frosted takes about as much as Liquid. At rest it was not 0, but there was no
measurable difference between a theme and none: in 5 s, in two turns, 63 and 63 ms with Plain and 109 and 32 ms with Liquid, and 32 ms
with Frosted (one turn). All numbers are in `docs/release-check.md`.

## Undoing

As for the other themes: the windows are Paddock's own, Start's opacity carries a mark, and the taskbar's shape is given back on
every way out. New is only Windows' dark mode, which is saved before it is changed, as the alignment of the buttons is. Ended
by force and never started again, Windows stays dark. The README says how to change it by hand.

## Left to the builder

Names, and the exact strength of line, edge and sheen after a look at light and dark wallpaper. If the underline of a running
program is cut while a part gets thinner, 1 instead of 2. That was so in Clear.

## Done when

- Unit tests cover the painting, the swing (never behind, never inside its goal, never into a neighbour, exact at the end), the
  choice of sliders and notes, and every way in and out of dark mode.
- By hand, both themes with each layout and with Start, at 100 % and 125 %, in light and dark mode, without "Transparency
  effects", with animations off, and with a program in full screen.
- On film: no icon and no underline is cut in Dock and Clear.
- Windows is in light mode again after turning Dark off, exit, a crash, ending by force and starting again, and removing.
- Memory and processor time are measured and in `docs/release-check.md`; README and release notes name both themes and their limits.

Still open: 125 %, removing Paddock while Dark is on, and the other points under "Not checked" in `docs/release-check.md`.
