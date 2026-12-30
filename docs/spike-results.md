# Prototype results

Date: 2026-12-30. Windows 11 26H2, build 26300.10251. Code: `examples/spike.rs` (throwaway).

## Decision: method B, plus an order check

Each fence is owned by the window that contains `SHELLDLL_DefView` (`Progman` on this PC)
and placed directly above it once. When the active window changes, and again 150, 300, 600 and 1200 ms after the previous check,
the app checks that the fences are still directly above the desktop and puts them back if not.

| Method | Result |
|---|---|
| A: held at the bottom | Fails. Fences vanish on Win+D |
| B: owned by the desktop | Works with the order check |
| C: raised during Show Desktop | Shows the fences, but late, so they flicker. Not pursued |

Learned the hard way, so Task 4 must keep to it:

- Do not force the order in `WM_WINDOWPOSCHANGING`. `HWND_BOTTOM` puts a re-shown fence
  under the raised desktop, and any other forced position breaks Win+D.
- Without the order check, a second Win+D leaves fences above some normal windows.
- One re-check at 150 ms is too early: after an Explorer restart Windows reordered windows
  later than that and the fences stayed on top. Hence the series of re-checks.
- "Is the fence visible?" is not a sufficient test. Compare the real window order.

## Checks

| Check | Result |
|---|---|
| Fences stay behind normal windows, also after clicking the desktop | Pass |
| Win+D, repeated | Pass |
| Double-click empty desktop hides and shows icons and fences | Pass |
| Clicking an icon or a fence is not seen as empty desktop | Pass (one icon, one fence) |
| Private memory | Pass: 1.9 MB, measured after 40 s idle, not the planned 5 minutes |
| CPU idle | Pass: 0.000% |
| CPU with the mouse moving, 1,000 events a second | Pass: 0.32% of total (limit 1%) |
| Program size | 149 KB |
| Restart Explorer (three times) | Pass: the fences and double-click hiding recover without a relaunch |
| Classic right-click menu fix, two keys | Pass: classic menu on the desktop and on an icon. After removing the keys the Windows 11 menu returned |

Limits: input was simulated, all on the primary monitor. The five fences were empty;
icons will add memory.

## Moving a desktop icon out of view (2026-12-30)

Question: can Paddock hide one desktop icon by moving it off screen with `IFolderView::SelectAndPositionItems`?

**No.** Auto-arrange was off, three monitors, 12 icons.

| Target | Result of the call | Where the icon went | After a desktop refresh |
|---|---|---|---|
| -10000, -10000 | OK | 40, 2: visible, top left | 25, 2, and other icons had moved |
| 20000, 20000 | OK | 3764, 948: a spot already in use | Icons swapped places |

Explorer keeps every icon on a visible grid spot, and a refresh applies its own saved layout over ours. Item indexes also change after a refresh, so positions must be recorded by name, never by index.

One read-only run failed once with an empty error and did not fail again in 30 runs. Code that asks Explorer for its desktop view must allow for a retry.

## Hiding a desktop icon with file marks (2026-12-30)

Question: does an item leave the desktop when it is marked hidden and system, on a PC that shows hidden files but not protected system files?

**Yes, if Explorer is told.** One new, empty file on a desktop synced by OneDrive; deleted afterwards.

| Step | Icon |
|---|---|
| Marks set, no notice | Still there after 15 s |
| Marks set, `SHCNE_ATTRIBUTES` or `SHCNE_UPDATEITEM` sent | Still there |
| Marks set, `SHCNE_DELETE` sent | Gone |
| Then `SHCNE_UPDATEDIR` for the desktop | Still gone |
| Marks removed, `SHCNE_CREATE` sent | Back in the same place |
| No marks, `SHCNE_DELETE` sent | Gone, but back after `SHCNE_UPDATEDIR` |

The other 12 icons did not move in any step.

### File marks stop programs from saving

A file marked hidden, system or both cannot be saved by programs that replace the content the usual way (`CREATE_ALWAYS`): .NET, Node and `cmd` all got "access denied". Marks are therefore unsuitable for documents.

## Hiding a desktop icon with notices only (2026-12-30)

Question: can Paddock leave the file alone and only tell Explorer that the item is gone, each time it comes back?

**First test: it hides the icon, but looked unsafe. The retest below changes that.** Tested with new files and folders, deleted afterwards.

| Finding | Detail |
|---|---|
| Any change on the desktop brings the icon back | Accessibility events report it without polling. Telling Explorer again took the icon away in about 15 ms |
| A returning icon takes the first free spot | Two test files swapped places |
| A new folder pushed four other icons down | They were put back by hand with `LVM_SETITEMPOSITION` |
| Explorer hung and restarted twice during these tests | Logged as `AppHangB1`. The runs combined repeated notices, fast item counting and `LVM_SETITEMPOSITION`. Which one caused it is not known. A later look found a second possible cause, below |

After these tests the taskbar stayed frozen, also in a freshly started Explorer. The original Explorer process, which Paddock had closed through the Restart Manager hours earlier, was still running without a desktop or taskbar. Ending that process freed the taskbar at once, and the Start menu came back. So the leftover process caused the frozen taskbar, and probably the hangs above too; the icon tests are not shown to be at fault.

**Fault in Paddock, fixed in pull request 4:** `restart_explorer` could leave the old Explorer running. It now confirms that the old process has ended and that the new taskbar answers.

### Retest on a healthy Explorer (2026-12-30)

**Hiding with notices works.** Two empty test files, about 45 seconds, Explorer checked after every step. It stayed the same process and never took longer than 48 ms to answer. None of the 12 other icons moved.

| Step | Icon came back | Longest time visible |
|---|---|---|
| Nothing changes for 5 s | never | 0 ms |
| File saved in place | 2 times | 62 ms |
| File saved by replacing it, as Office does | 4 times | 51 ms |
| Desktop refreshed (F5) | 6 times | 32 ms |
| Another file appears | 2 times | 56 ms |
| Another file is deleted | 4 times | 27 ms |
| 25 saves, 0.7 s apart | 22 times | 61 ms |

Shown again, both icons went back to their exact earlier spots with `IFolderView::SelectAndPositionItems`, and stayed there after a refresh.

Rules the build must follow:

- On a desktop list event, read which hidden items are really there, and send a notice only for those. Sending one for every hidden item on every event kept triggering itself: about 30 notices per change, and icons visible for up to 2.3 s.
- Record an icon's spot before hiding it, and put it back there.
- `FindWindowSW` once returned no desktop view on a healthy Explorer. Retry it.

Not tested: folders and shortcuts with this rule (a new folder pushed other icons in the first test), items on the shared desktop, a full desktop, long running times, and Explorer restarting while items are hidden.

### The same on the shared desktop (2026-12-30)

**Works.** One real shortcut on the desktop of all accounts, which an ordinary account cannot change. It was
hidden through an idle time, a refresh, and a file that appeared, was saved and was deleted. The icon came
back for 62 ms at most, no other icon moved, and it returned to its exact spot. The file was not touched.

"Replace all desktop icons" uses Explorer's own command and showed none of these problems.
