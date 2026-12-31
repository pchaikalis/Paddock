# Folder window styles

Approved on 2026-12-31. Glass, Mica and Tidy view were chosen by the user from five researched styles.

## Why

Paddock tidies the desktop and the taskbar. The windows folders open in are the next thing always in view. The user picks a look for them, and can make all folders open in the same view. It must stay lightweight.

**Goals:** a Folders category in the settings; two looks, Glass and Mica; one action that gives all folders the same view, and one that puts the earlier views back.

**Not goals:** own colors, folder icons, hiding or moving parts of File Explorer, file dialogs, other programs' windows, sorting and grouping.

**Would make it a failure:** text that cannot be read, a changed window left behind after Paddock is gone, or a saved folder view that is lost.

## What was tried

Windows 11, build 26300, dark mode, on a folder window opened for the test. From another program, without loading code into Explorer.

| Tried | Result |
|---|---|
| Glass: backdrop 3 (`DWMWA_SYSTEMBACKDROP_TYPE`) and the frame extended over the window | Works. The blurred desktop shows through |
| Backdrop 2 (Mica) the same way | Works, but is a flat gray |
| Backdrop 4 (Mica Alt) the same way | Works, with a visible tint of the wallpaper. Explorer's title bar already uses it |
| Toolbar, column headers and the strip by the scroll bar | Stay dark with all of them. Explorer paints them itself |
| Opening another folder in the window, resizing it | The look stays |
| Undoing by setting the frame to 0 | Wrong: the title bar turns black |
| Undoing with the message `WM_DWMCOMPOSITIONCHANGED` | Exact: no point of the picture differs from before |
| A theme message to the window | Disturbs the look, so it has to be applied again |
| Changing the saved view of one folder (`Shell\Bags`: `LogicalViewMode`, `Mode`, `IconSize`) | Works the next time the folder opens, without restarting Explorer |
| Putting the three values back | Works, exact |

The account it was tried on has 323 saved views: 188 of ordinary folders, 108 of file dialogs, the rest of search results, archives and the like. 103 of the 188 are OneDrive folders, which Windows lists under types of their own (`StorageProviderGeneric` and so on). That is why Tidy view must be able to put them back.

**Tried later:** light mode, "Transparency effects" off, high contrast, windows that are not active, several monitors, compact rows (`UseCompactMode`), memory and processor use. The results are in `docs/release-check.md`.

## Approaches

1. **Set the looks from outside and edit the saved views in place. Proposed.** Small, and nothing runs inside Explorer. Cost: three strips stay dark.
2. **Load code into Explorer**, as Windhawk and ExplorerBlurMica do. Could color the strips too. Costs: a fault takes Explorer down, and Windows updates break it. Ruled out for the taskbar for the same reasons.
3. **For Tidy view: delete all saved views and set new defaults**, as WinSetView does. Also covers folders never opened before. Costs: restarts Explorer, and undoing brings back everything or nothing.

## Settings

A fifth category, **Folders**, between Taskbar and Fences:

```
 General   | Folders
 Desktop   | Style folder windows                        [on]
 Taskbar   |   Returns to normal when you close Paddock
 Folders < |   (o) Glass    ( ) Mica
 Fences    |
           | Tidy view
           |   Open folders as   (o) Details  ( ) List
           |                     ( ) Tiles    ( ) Large icons
           |   [ Tidy all folders ]   [ Put back ]
```

- The look is off by default, and starts with Glass. It applies at once to open windows.
- Tidy view does nothing until its button is pressed. It asks first, saying how many folders will change.
- "Put back" is shown only when there is something to put back.
- Same drawing, keyboard and screen reader support as the other pages.

## Behavior of the looks

- They apply to File Explorer windows only (class `CabinetWClass`).
- Mica is backdrop 4, not 2.
- A new window gets the look before it can be seen. Explorer removes it whenever a window comes to the front or leaves it, is minimized, or comes to a monitor with other scaling. Paddock sets it again within some hundredths of a second.
- When Windows' colors or theme change, the look is applied again.
- The look is only for dark mode, and the page says so. In light mode names and dates cannot be read with it.
- In high contrast nothing is changed.
- If Windows refuses, the window stays as it is and the page says that this version is not supported.

**Undoing:** the backdrop returns to its earlier value and the window gets `WM_DWMCOMPOSITIONCHANGED`. This happens when it is turned off, at exit, at sign-out, on a crash that can be caught, and when Paddock is removed. After being ended by force, the look stays on windows that are open, until they are closed or Paddock starts again.

## Behavior of Tidy view

- It changes the three values of saved views of ordinary folders: general, documents, pictures, music, videos and downloads, also in OneDrive. The desktop itself, file dialogs, This PC, search results and the like are left alone.
- Column widths, sorting, grouping and window positions stay.
- Before anything is changed, the earlier values are written to a file beside the settings. If that fails, nothing is changed.
- Pressing it again with another view keeps the first earlier values, so "Put back" always returns to the user's own.
- After a view the user has changed since, pressing it again counts that one as their own.
- This PC and Network have the type of an ordinary folder. They are recognized by their entry in `BagMRU`, which is only a name.
- If Paddock ends while it writes one folder's three values, "Put back" still knows the mix as its own.
- "Put back" returns only values that are still the ones Paddock set. A view the user has changed since stays theirs.
- It stays after Paddock closes, since these are Windows' own settings. The uninstaller puts it back.
- **Limit:** folders without a saved view keep opening as Windows decides (mostly Details, pictures as large icons) until the button is pressed again after they were opened once. Folders open at that moment may save their old view when they close; the page says to close them first.
- **Tighter rows:** Windows' "Compact view" works: rows of 21 instead of 28 pixels. Added afterwards as a switch: it changes Windows' own setting, stays at exit, and is undone on uninstall only if Paddock turned it on (`rows_before`).

## Lightness

- New windows are noticed through the notice about the front window that Paddock already receives. No new thread. For three seconds after a switch a timer sets the look again a few times. While a folder window is in front, Paddock also hears when it moves. Nothing at rest.
- Windows draws the blur. The aim is no measurable growth of Paddock's private memory, 0.1 MB at most, and no processor use at rest.
- Tidy view works away from the interface, only while its button is being served.

## Left to the builder

Rules (which views change, what to put back, when to apply) go in `src/folders.rs` with unit tests, the Windows part in `src/win/folders.rs`.

## Done when

- Unit tests cover which saved views are touched, what is put back, a second press, a user's change in between, and a file that cannot be written.
- By hand: both looks with open and new windows, tabs, several monitors, turning off, exit, ending by force and starting again; the points under "Not tried yet", with the user's consent where a Windows setting changes.
- Tidy view and "Put back" are first tried on test folders only. On the user's own folders only with their consent.
- Memory and processor use are measured and in `docs/release-check.md`.
