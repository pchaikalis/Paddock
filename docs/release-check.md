# Checks before a release

Automatic: `cargo test`, `cargo clippy --release --all-targets -- -D warnings`.

By hand. Start `paddock.exe` from Explorer, not from a sandboxed shell: registry changes made
there may land in a private copy.

1. Create, move, resize, rename, roll up and delete a fence. Restart the app: same layout.
2. Drop a program, a `.lnk`, a PDF, a folder, a Start menu app and a Greek-named file. The
   originals have not moved. Rename one original and restart: its item is dimmed.
3. Drop a cloud-only OneDrive file: Explorer still shows it as cloud-only.
4. Item menu in a shortcut fence: no Delete, Rename or Cut. Properties opens and stays open.
5. Portal: add, rename and delete files in Explorer and see the portal follow. Browse
   `C:\Windows\System32`. Unplug a USB drive it shows, and reconnect it.
6. Win+D several times, with windows open: fences stay visible on the desktop and behind windows.
7. Double-click the empty desktop on every monitor. Exit while hidden: the icons return. End the
   process in Task Manager while hidden and start it again: the icons return. Repeat with
   Replace desktop icons on.
8. Restart Explorer: fences and tray icon return.
9. Classic menu on: desktop and file menus are classic. Off: the Windows 11 menu is back.
10. Start with Windows: sign out and in. One copy is running.
11. Unplug and reconnect a monitor, change one monitor's scaling, sleep and wake: every fence
    returns to its place.

12. Settings window: every switch works and survives a restart. Tab, Space and Esc work. It is
    sharp after moving it to a monitor with different scaling. Switch Windows between light, dark and
    high contrast while it is open: it follows. Narrator reads each switch and slider with its name.
13. Auto hide and auto collapse, on shortcut fences and portals: dims, opens and closes. Stays
    open under its menu, an item menu, a rename box, a drag and a file dragged from Explorer.
14. "New fence" and "New portal" from the desktop menu, with Paddock running and closed.
15. Classic menu on, answer Yes, then exit Paddock at once: the taskbar comes back.
    Afterwards only the new Explorer runs, and the taskbar and Start menu respond to clicks.
16. Drag a file, a folder and a shortcut from the desktop to a fence: each leaves the desktop. Remove
    one, delete the fence, turn the setting off, exit: each time they return. Repeat with a file open
    in a program, with a new file of the same name on the desktop, and after ending Paddock by force.
17. Customize a fence and a portal: colors, title alignment, opacity, radius, Use for all fences, Reset, Esc. Restart: same
    look. Delete the fence while its window is open. Repeat on a monitor with different scaling.
18. Drop a fence and a portal at the bottom of every monitor: the title stays at the bottom edge, rolled up
    and open, by hand and with auto collapse. Resize it from the top, reorder items, rename it, drag it away.
    Repeat with a taskbar that hides itself.
19. Drag a shortcut from the shared desktop to a fence: its icon leaves the desktop, the file stays. Refresh
    the desktop, add and delete a file, restart Explorer: it stays hidden. Remove it, delete the fence, turn
    the setting off, exit: each time it returns to its spot. End Paddock by force, press F5: it returns.
20. Ctrl + wheel over a shortcut fence and a portal, also at the bottom of the screen: icons grow and shrink, the first
    visible items stay in view, and the size survives a restart. The wheel alone still scrolls. Repeat with a touchpad.
21. Taskbar, for each layout: open and close programs until Windows shows its button for more programs. Start, the
    tray arrow, the clock, a button's menu and previews open. Repeat on every monitor, with other scaling, with Widgets
    on, with the taskbar at another edge and with one that hides itself. Restart Explorer. Turn it off, exit, end
    Paddock by force and start it again, uninstall: each time the taskbar is normal. Change the alignment in Windows
    while Classic is on, then exit: it stays.
22. Animations: open and close fences by pointing, the arrow and the title, also at the bottom of a screen and on a
    monitor with other scaling. Leave one half open, drop a file on one that opens, press the title of one that closes.
    Hide and show everything twice quickly. Scroll. With Dock and Clear, open and close programs: no icon is cut. End
    Paddock while the taskbar moves: it is normal. With the setting off, and with "Animation effects" off in Windows,
    everything goes at once.
23. Folders, for Glass and Mica: open and new windows get the look. Switch between windows, minimize, use tabs, and move
    one to a monitor with other scaling: it stays. Turn it off, exit, end Paddock by force and start it again, uninstall:
    each time the windows are normal. In light mode and high contrast nothing is changed. Tidy: No changes nothing, Yes
    gives every folder the view, Put back returns each one, also after ending Paddock in the middle. A view changed by
    hand in between stays. File dialogs and the desktop keep theirs. Tighter rows: open windows follow at once, both ways, and
    the switch shows what is chosen in Explorer's View menu when the settings are opened again.
24. Taskbar themes, each with each layout, on every monitor: the line fits, and clicks go through. Start, the tray, the
    clock and jump lists open. A full screen program covers it, and it returns. Open and close programs: the line follows.
    Repeat in light mode, with a taskbar that hides itself, and after restarting Explorer. "Transparency effects" off
    while Frosted is on: Plain shows, the note says why, and Frosted returns. Fade: rest the mouse on the taskbar, leave
    it, open Start, let a program ask for attention. Turn it off, exit, end Paddock by force and start it again: each
    time the taskbar is normal.
25. Start menu themes, on every monitor: the theme fits the panel and the search results, appears when the panel stands and
    goes before it closes. Type at once after opening, press the Windows key several times quickly, open with Windows + S,
    close with Esc and with a click elsewhere. Repeat in light mode. "Transparency effects" off while Frosted is on: Plain
    shows and the note says why. End StartMenuExperienceHost and SearchHost: the theme works with the new ones. Turn it off,
    exit, end Paddock by force and start it again, each time with Start open: Start is normal.
26. Dark and Liquid. Note the Windows mode under Settings > Personalization > Colors first, and undo each change in Windows.
    - Both with Classic, Clear and Dock and with Start, on every monitor, at 100 % and 125 %, in light and dark mode: the edge
      fits. Both with Fade, with the taskbar at another edge and with one that hides itself.
    - Liquid, filmed in Dock and Clear: open and close a program, and three within half a second. No icon and no line under it is cut.
      Put a program in full screen while it swings: nothing of it stays.
    - Start: type, close it and go back from the results while Liquid's light runs. The light runs once each time Start opens. With a
      phone linked, open and close its panel while Start is open: the theme is around both panels.
    - Dark with Windows in light mode: Windows gets dark, apps keep their mode. Choose another theme, turn the page off, exit:
      each time Windows is light again. End Paddock by force, start it and exit: light. End it by force with Dark on the
      taskbar, start it and choose Plain: light. Choose light in Windows while Dark is on, and restart Paddock: it stays light, Plain
      shows and the note says why. Press Dark again: dark. Uninstall with Dark on, in Windows Sandbox: light.
    - "Transparency effects" off and on while Liquid is on: only its edge, and back. "Animation effects" off in Windows, and
      animations off in Paddock: shapes change at once, and the light does not run. High contrast on and off with Dark: no theme meanwhile.
    - Settings, in light and dark: both pages with both themes, with the mouse, Tab and the arrow keys. No text is cut and no slider
      keeps a piece of its old knob.
    - Exit, and end Paddock by force and start it again, while the taskbar moves and while Start is open: both are normal after exit.

## Publish a release

1. Set the version in `Cargo.toml`, write `docs\releases\<version>.md` with the line `SHA-256 OF THE PUBLISHED INSTALLER`
   where the checksum belongs, do the checks above, and merge into `main`.
2. Tag that commit on `main` and push the tag: `git tag v<version>`, then `git push origin v<version>`.
3. GitHub refuses a tag that is not the version or not on `main`. Otherwise it tests, builds, records the origin and saves a
   draft. Follow it under Actions.
4. Download the installer from the draft, run `gh attestation verify` on it as in the README, and install it in Windows
   Sandbox.
5. Publish the draft by hand.

If a run fails, nothing is published. A run also stops when the version has a draft or a release already:
delete the draft before running it again.

The Rust version is fixed in `rust-toolchain.toml`. To move to a new one, change it there and run all checks.

## Results, 30 December 2026

Windows 11 26H2 build 26300.10251, three monitors (one at 125%), simulated input.

| Check | Result |
|---|---|
| 1, 4, 6 | Pass |
| 2 | Pass for files, a folder and a Start menu app; a missing file is dimmed |
| 5 | Pass for changes in the folder. USB drive and scrolling System32 not checked |
| 7 | Pass, on all three monitors |
| 8 | Passed with the prototype; not repeated with the finished app |
| 9 | Passed with the same keys set by hand; the switch itself only tested on a scratch key |
| 3, 10, 11 | Not checked |
| Icons cannot be restored at exit (no Explorer) | Pass: the user is told and the next start tries again |
| Portal on a path over 260 characters | Pass: lists and follows changes |

Measured with three shortcut fences and two portals, 50 items:

| | Result |
|---|---|
| Private memory | 3.3 MB; 3.2 MB after 10 idle minutes |
| CPU | 0.0017% of one core over 30 s; 0.17% over 10 minutes while the PC was in use |
| After 50 folder changes and 50 menu helpers | 3.3 MB; handles, GDI and USER objects unchanged |
| Program size | 600 KB |

### Settings window, auto hide and auto collapse

| Check | Result |
|---|---|
| 12 | Pass, except: different scaling was not checked |
| 13 | Pass. The fence also closes while a Properties window opened from it stays open |
| 14 | Pass for the commands themselves; the entries were not yet clicked in Explorer |
| 15 | Pass, on and off again, about 2 s each: the old Explorer ended, the taskbar answered, and icons kept their spots. Ending an Explorer that stays behind was tested only with a stand-in program |

Measured with five fences, both features on: 2.9 MB private memory; 16 ms of CPU in 20 idle
seconds. Memory was level after 50 openings of a fence. Each
opening of the settings window adds about 13 KB, slowing down over 60 openings. Handles, GDI and USER
objects did not build up in either.

### Desktop items in fences

| Check | Result |
|---|---|
| 16 | Pass with text files dragged from a real desktop held by OneDrive. The file left within 50 ms, its icon within about 1 s. Folders were only tested by unit tests; shortcuts, sign-out and other devices were not checked |

Repeated after the review for lost files, with the same limits, and with a shortcut. Also passed: a copy
saved next to an item returns at exit, and items return when the settings lost their record. A desktop
on another drive, two PCs sharing a desktop and similar Greek names were only tested by unit tests.

### Customize, and fences at the bottom

| Check | Result |
|---|---|
| 17 | Pass, except: a monitor with different scaling was not checked |
| 18 | Pass on two monitors, one at 125%. The third was in use. A taskbar that hides itself was not checked |

Paddock now makes the transparency itself. Measured: 2.8 to 3.6 MB private memory, no CPU in 10 idle
seconds, about 9 ms to redraw a fence of 1300 x 800. Such a redraw briefly needs two pictures of the fence:
the highest memory use was 10.8 MB. GDI and USER objects did not build up over 13 openings of the window.

### Shortcuts on the shared desktop

| Check | Result |
|---|---|
| 19 | Pass with one shortcut, except: restarting Explorer was not checked |

Also passed: the one-time question about items already in fences, and exit while all icons are hidden.
Measured with one hidden icon: 3.2 MB private memory (2.7 MB without), no CPU in 8 idle seconds.

### Settings and Customize in the new look

| Check | Result |
|---|---|
| 12 | Pass, except: different scaling, Narrator itself and switching the theme while the window is open were not checked. Autostart, classic menu, desktop menu and replacing icons were not switched this time |
| 17 | Pass with title alignment, except: a monitor with different scaling was not checked |

Light and high contrast were looked at in a test build that pretends them. Windows' accessibility
interface gives the right name, kind and state for every control that was asked. Memory 3.7 MB with 12
openings of the settings window, and GDI and USER objects did not build up.

### Taskbar layouts

Tried with a separate copy of the program that has no access to desktop items.

| Check | Result |
|---|---|
| 21, layouts | Pass on three monitors, one at 125 %. With 42 more programs open, the button for more programs is inside the Dock |
| 21, clicks | Pass with a prototype of the same shapes: Start, tray arrow, clock and a button's menu. Previews were not looked at |
| 21, undoing | Pass after exit, after ending it by force and starting again, also with the layout turned off meanwhile, and after a crash. An alignment chosen meanwhile stays |
| 21, hiding itself | Pass on the main monitor after a fix: pointing at any place along the edge brings it up, and the layout returns once it is in place |
| 21, other edges | Pass for Dock and Clear at the left, top and right on all three monitors, changed while Windows was running. Together with hiding itself: unit test only |
| 21, scaling | Pass: one monitor from 100 % to the next step and back, with Dock and Clear running |
| 21, restarting Explorer | Pass after a fix. Dock and Clear return on all three monitors within about a second of Explorer showing its buttons, which took 3 to 11 seconds. Classic keeps the buttons at the left (checked before the fix, which does not touch it) |
| Not checked | Widgets (unit test only), the uninstaller (unit test for the alignment only), a hanging Explorer |

Measured side by side over 10 minutes while the PC was in use and 42 programs were opened: 3.35 MB private memory with Dock
and 1.98 MB with it off, without fences. 1.6 s of processor time with Dock (0.3 % of one core), 0.05 s without. No
processor time in 8 idle seconds. Handles did not build up. The settings page was looked at in light, dark and
a pretended high contrast, at 100 % and 125 %. Tab and the arrow keys reach everything. Narrator was not used.

### Animations, 31 December 2026

Tried with a separate copy of the program that has no access to desktop items. Steps were timed on the screen.

| Check | Result |
|---|---|
| 22, opening and closing | Pass at 100 % and 125 %, also at the bottom: 145 to 180 ms, no step later than 25 ms, the same for 900x600. Turning round, dropping a file and pressing the title in the middle work |
| 22, fades | Pass. After hiding and showing twice quickly all fences are whole and take the mouse |
| 22, scrolling | Pass: 60 steps per second, none later than 25 ms. The end is the same with and without animations |
| 22, taskbar | Pass on film after fixes, for Dock and Clear on all three monitors, one at 125 %: no icon is cut |
| 22, hiding itself | Pass on the main monitor after two fixes. While hidden: no processor time in 5 s, 172 ms before the fix. One that came up while Windows did not answer stayed a 16 pixel strip. Now it is whole until the buttons are known |
| 22, other edges | Pass on film at the left and right after a fix, and at the top. Normal after exit |
| 22, scaling | Pass: one monitor from 100 % to the next step and back, with programs opened meanwhile |
| 22, switched off in Windows | Pass, switched while Paddock was running: one step instead of 10, and smooth again afterwards |
| 22, undoing | Pass in the middle of a movement: layout switched off, closed, ended by force and started again, and a crash |
| 22, setting off | Pass: one step |
| Not checked | A remote session, buttons with labels, a taskbar at the side that also hides itself (Windows did not accept that setting from the test) |

Private memory with three fences: 3.22 MB with animations and 3.20 MB without, at most 4.1 and 4.3 MB seen while all three
open. At rest 16 ms of processor time in 26 s with animations and 0 without; in
one run of 50 s, while the PC was in use, 156 ms. Handles, drawing objects and threads did not grow
over 150 openings.

### Folders, 31 December 2026

Tried with a separate copy of the program, folder windows opened for the test, and made-up views in a registry key of its own.

| Check | Result |
|---|---|
| 23, windows | Pass for Glass: open and new windows, minimized and back, a second tab, three monitors, one at 125 %. On a switch the inside is dark for 25 to 65 ms as a rule. Explorer's Home page stays dark. Mica: an open window, and normal after exit |
| 23, undoing | Pass after exit, and after ending by force and starting with it off: no point of the picture differs from before |
| 23, rare cases | Pass with a copy made to do so: a window that refuses the look does not stop it for the others, and a message while Paddock closes does not bring it back |
| 23, the page | Pass at 100 % and 125 %, with the keyboard, in the colors of high contrast, and in names for screen readers |
| 23, Tidy | Pass with 200 made-up folders: No, Yes, again, Put back, ended half-way, a damaged record. The entry of a file dialog stays |
| 23, colors | Pass, switched in Windows while Paddock was running: in light mode and high contrast the windows are normal, and have the look again afterwards. The choice on the page follows |
| 23, light mode | Tried by hand: names and dates cannot be read in Glass or Mica. So the looks stay limited to dark mode |
| 23, "Transparency effects" off | Readable. Glass and Mica are a flat gray |
| 23, a window that is not active | The same flat gray for Glass, readable |
| Compact view (`UseCompactMode`) | Works in new and open windows: rows of 21 instead of 28 pixels. Now "Tighter rows" |
| 23, Tighter rows | The page and the value pass with a registry key of its own: on, exit, start, off, a value of 0 before, and one the user had set. |
| 23, Tighter rows with a real folder window | Pass from the page: an open window went from rows of 28 to 21 pixels and back at once, and a new one was normal again |
| 23, a real folder | Pass with one: it opened in the new view, and in its own again after Put back |
| 23, uninstall | Pass in Windows Sandbox, see "Installer" |
| Not checked | Tidy on all folders of a real account |

Switching high contrast on and off by program on a PC whose theme names missing files loses the wallpaper, the classic colors
and the accent color. Note them first, or use a PC for testing.

Private memory with no fences: 1.96 MB with Glass and 1.98 MB without. In 60 s of rest: no processor time in either. Opening and closing
ten folder windows: 625 ms with Glass, 31 ms without. Handles and drawing objects did not grow.

### Taskbar themes, 31 December 2026

| Check | Result |
|---|---|
| 24, themes | Pass for Outline, Floating and Frosted with Classic, Clear (Frosted: Plain) and Dock, at 100 % and 125 % |
| 24, full screen | Failed at first for a program that was in front already (F11, a video in a browser): the line stayed over it. Pass after a fix on all three monitors, Outline and Frosted: nothing of them left after 60 ms, and back afterwards. Tested with a window made to do so, not with a browser |
| 24, quick settings, attention | Quick settings was not known as a part of the taskbar on 26300. Pass after a fix. A program that asks for attention: all taskbars are back, and fade again |
| 24, hides itself | Pass with Outline, and with Frosted and fading: nothing stays while it is hidden, and no processor time in 4 s |
| 24, Explorer restarted | Pass: shape, line and fading are back on all monitors within 6 s |
| 24, ended by force while faded | Pass: it stays faded until the next start, and is normal after exit |
| 24, light mode, transparency | Pass, both switched while Paddock was running and undone |
| 24, fade | Pass after a fix: the last movement of the mouse was not noticed. Full after about 0.2 s, only on the monitor in use |
| 24, undoing | Pass: shape, style and opacity of all three taskbars were as before after exit |
| 24, Start, tray, clock | Pass with test windows before the build; Start also with the finished app |
| Not checked | Another edge, high contrast, a real game |

Private memory without fences in Dock: 3.3 MB with Plain, 3.6 to 3.75 MB with a theme. At rest no processor time in 5 s. While
the mouse moves for 4 s: 47 ms with Plain, 78 ms with Frosted and fading.

### Start menu themes, 31 December 2026

| Check | Result |
|---|---|
| 25, opening and closing | Pass for Outline, Floating and Frosted on two monitors, at 100 % and 125 %. The line comes 120 to 150 ms after the panel stands |
| 25, searching | Pass: typing at once and after a while, the line goes around the results. Failed at first when Start went back from the results to its first page, or was closed by a click elsewhere: the line stayed. Pass after a fix. If Start moves to another monitor that way, about 0.1 s is left |
| 25, quick presses | Pass with six and seven presses that ended with Start closed: nothing stays |
| 25, light mode, transparency | Pass, both switched while Paddock was running and undone |
| 25, Start's programs ended | Pass: Frosted is back in the new ones |
| 25, undoing | Pass on switching to Plain, on exit, and after a forced end with a Frosted Start open: solid again at the next start |
| 25, the page | Pass at 100 % and 125 %, in light and dark |
| 25, again after the review, 2 January 2027 | Pass with Outline and Frosted on one monitor at 125 %: opening, typing at once, back from the results, seven presses (Start open at the end) and six (closed), Esc. Updated with the installer: fences and settings are the same |
| Not checked | Windows + S with the finished app, high contrast, exit while a Frosted Start is open (only a window test with the real Start), other versions of Windows 11 |

Private memory without fences: 1.98 MB without a theme; with one 2.0 MB until Start is opened, then 3.4 to 3.5 MB. The reason is
UI Automation, through which Paddock asks Start where its panel is; Windows does not give that memory back. The limit in the
design was 0.5 MB. At rest no processor time in 3 s. The time Start needs to open was not measured.

### Dark and Liquid, 2 January 2027

Windows 11 build 26300, two monitors, both at 100 %, 3440 and 2560 wide, 50 Hz. Tried with a separate copy of the program.

| Check | Result |
|---|---|
| 26, looks | Pass for both with Classic, Clear and Dock on both monitors, and for Liquid with Dock in light mode. In Clear with corners of 20 the ends of the line under the active program touch the round edge |
| 26, on film, Dock | Pass: no icon and no line is cut, the edge goes ahead and swings back |
| 26, on film, Clear | Failed at first: the edges of drops that lay over each other ran across the icons. Pass after a fix, they melt together |
| 26, three programs within 0.6 s | Pass. One step of 42 pixels when Windows tells of a button late |
| 26, full screen | Pass while Liquid swings, with a full screen window: nothing of it stays, and it is back afterwards |
| 26, Fade | Pass with both, looked at faded only |
| 26, transparency | Pass, switched off and on while running: Liquid keeps its edge with the layout's own look, and gets its blur back |
| 26, animations off | Pass, off in Windows before the start and while running, and off in Paddock: shapes change at once |
| 26, high contrast | Pass with Dark: no theme meanwhile, Dark is back afterwards, and Windows does not touch the mode |
| 26, dark mode | Pass: switched on, and light again after exit, after a forced end with a new start and exit, after a forced end with another theme chosen, and with Plain on the taskbar and Liquid on Start. Light chosen meanwhile stays, also after a restart, and Dark pressed again makes it dark. The mode of apps never changed. Closing takes about 0.25 s |
| 26, ended by force with Liquid | Pass: the taskbar keeps its shape until the next start, and is normal after exit |
| 26, settings pages | Pass in dark mode at 100 %, no text is cut. Failed at first: a slider whose range changed kept pieces of its old knob. Pass after a fix, also with the mouse and the arrow keys |
| 26, Start | Pass with both: the panel, the results of typing, and closing while the light runs, after which Start is solid. The light runs once, from 0.24 to 0.6 s after the key |
| 26, Start with a phone linked | Failed at first, in 1.1.1 too, with every theme: none while the phone's panel was open, and the right edge 30 pixels too far left while it was hidden. Pass after a fix: the theme is around both panels and follows when the phone's panel opens or closes. Start is solid meanwhile, and the theme is back after about 0.3 s |
| 26, the two tests with the real Start that are ignored by default | Pass with the phone's panel open and hidden |
| Undoing | Windows' settings and both taskbars were as before after each check, with one exception: since the check switched high contrast on and off, Windows remembers "High Contrast Black" as its contrast theme, where nothing was set before. High contrast itself is off |
| Not checked | 125 % with the two themes, and the phone's panel at 125 %; the uninstaller in Windows Sandbox with Dark; a taskbar that hides itself or is at another edge; the settings pages in light mode, and Tab through them; Dark on Start in light mode, and Liquid in light mode other than with Dock; going back from the search results while the light runs; turning a page off while Dark is on; ending by force while Start is open; a browser or game in full screen; other versions of Windows 11 |

Measured without fences, with Dock. The program is 1,389,056 bytes, about 1.4 MB. A movement is one program that opens or closes, and its
processor time is for both taskbars together:

| | Plain | Frosted | Dark | Liquid |
|---|---|---|---|---|
| Private memory at rest | 3.30 MB | 3.61 MB | 3.58 MB | 3.64 MB |
| Private memory after moving | 3.32 MB | 3.71 MB | 3.76 MB | 3.83 MB |
| Processor time of a movement | 72 ms | 129 ms | 107 ms | 127 ms |
| Processor time of opening Start | | 18 ms | 10 ms | 45 ms |

**The limit for a movement is missed:** Liquid takes about 64 ms for each monitor, and the design allows 50. 36 of them are also needed with
Plain, and Frosted takes about as much as Liquid.

At rest, in 5 s each, in two turns: 63 and 63 ms with Plain, 109 and 32 ms with Liquid, and 32 ms with Frosted (one turn). That is no
measurable difference between a theme and none. After Start was
opened: 3.3 to 3.5 MB. With a phone linked, 60 to 190 ms in 5 s while Start is open, and none in 4 s once it is closed.

### Installer

20. Install with an older Paddock running: it closes, its items return, the new one starts. Update with fences in use.
    Uninstall with an item open in a program: Cancel removes nothing, Retry goes on. Uninstall with and
    without deleting the settings. Autostart, menu entries and the classic menu are gone afterwards.

| Check | Result |
|---|---|
| 20 | Pass with the installer in silent mode, also after ending Paddock by force. The entries of another copy stay. Not checked: a PC without Rust and Visual Studio, removing autostart and menu entries on the real registry (unit tests only), clicking through the whole wizard |
| 20, uninstall in Windows Sandbox, 31 December 2026 | Pass, compared before and after: desktop files, taskbar, folder views, Compact view, menus, autostart, program files. In use were a fence with three items, Classic or Dock, Glass, Tidy, Tighter rows, the classic menu and autostart. Four times: keeping the settings, deleting them, after ending by force with a folder window open, and after changing things by hand, which stay |
| 20, update from the published 1.0.0 | Pass: fences, items and settings are the same |
| 20, the published 1.1.1 built by GitHub, in Windows Sandbox, 2 January 2027 | Pass in silent mode on a clean Windows without the Visual C++ runtime. New install, start and uninstall. Update from the published 1.1.0 while it runs with a file in a fence, Dock and Outline: it closes, the file returns and is in the fence again in 1.1.1, and the settings are the same. Uninstall while 1.1.1 runs: the file is on the desktop unchanged, the taskbar is normal, program and entries are gone, settings are kept. Checksum and `gh attestation verify` pass for the public download. Not checked: the wizard, the warning of Windows about an unsigned file, several monitors |
| 16, a desktop that is not in OneDrive | Failed at first: the icons of items in a fence stayed on the desktop. Explorer is now told that they are gone, not renamed. Pass afterwards |
| Not checked | An uninstall with several monitors, the icons again on a desktop held by OneDrive |
| Fences on top of each other, 31 December 2026 | Pass in a test copy: a new fence can be reached everywhere, a pressed one comes to the front, also after a restart |
| An icon of a program that is written later | Pass in a portal within 4 s, in a shortcut fence when the mouse comes to it. A file written 60 times costs no measurable processor time |
| Items that hang, crash or are slow | Pass with a copy made to do so: standard icon after 10 s, then 2 s each, a second try for slow ones. No helper stays after closing |
| Dark menus, box for renaming, spacing | Pass at 100 % and 125 %, dark mode. Not checked: light mode, high contrast |
| "Start with Windows" switched off in Task Manager | Unit tests only |
