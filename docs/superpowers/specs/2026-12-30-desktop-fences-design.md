# Desktop fences app: short design

Date: 2026-12-30. Status: awaiting approval. Working name: **Paddock** (placeholder).

Items marked *(my call)* were not requested; they are proposals to correct.

## What it is for

A lightweight Windows 11 app, in the style of Stardock Fences, that keeps the
desktop organised and gives quick access to programs, files and folders.

You asked for:

1. Fences that hold shortcuts to programs or files.
2. Portal fences that show the contents of a folder located elsewhere.
3. The old (pre-Windows 11) right-click menu.
4. Double-click on the desktop to make the icons disappear.
5. A lightweight app: a few MB of memory.

## What you would see

```
 +- Work -------------- ^ +     +- Portal: Invoices ---- ^ +
 | [Excel] [Teams] [SSMS] |     | < Invoices > 2026        |
 | [Report.docx]          |     | [Jan] [Feb] [Mar.pdf]    |
 +------------------------+     +--------------------------+
```

**Tray icon** *(my call)*: New fence, New portal, Hide/show, Classic right-click
menu (on/off), Replace desktop icons (on/off), Start with Windows (on/off), Exit.

**All fences** *(my call)*: drag by the title, resize by the edges, rename, roll
up to just the title, delete. They sit on the desktop, behind normal windows.
Deleting a fence never deletes files.

**Shortcut fence**
- Drop a program, file, folder or shortcut on it to add it.
- It stores a link only. Originals are never moved, renamed or deleted.
- Double-click opens an item. Drag to reorder. "Remove from fence" removes the link.
- If the original is gone, the item is dimmed and can be removed.

**Portal fence**
- Pick a folder. Its contents appear and update when the folder changes.
- Double-clicking a subfolder opens it inside the fence, with a Back button.
  Files open in their usual program.
- If the folder is unavailable, the fence says so and retries.
- Version 1 has no drag-and-drop *into* a portal, because that would move or copy
  real files *(my call)*.

**Right-clicking an item** shows the normal Windows menu for that file. In a portal
these are real files, so Delete and Rename there act on the real file. In a
shortcut fence, Delete and Rename are left out so they cannot hit the original.

**Double-click on empty desktop** hides the desktop icons and the fences.
Double-clicking again restores both. Double-clicking an icon still opens it.
Exiting the app restores the icons to how they were.

**Replace desktop icons** *(my call, off by default)*: because fences store links,
an icon added to a fence would otherwise also remain on the desktop. This switch
hides the normal desktop icons permanently and leaves only the fences, without
moving any file. Double-click then hides and shows the fences.

**Classic right-click menu**
- The switch applies the two-key registry fix for the current user. No admin rights.
- It asks before restarting Explorer, which closes open folder windows.
- Turning it off removes only the keys the app itself added.
- The app cannot guarantee this survives future Windows updates.

## Not in version 1

Tabs, themes, automatic sorting rules, cloud sync, an installer, auto-update.
The app makes no network connections and collects no statistics.

## Success and failure

- **Target:** under 10 MB private memory when idle with five fences, aiming for
  2 to 5 MB, and about 0% CPU when idle.
- **It has failed if** it moves or deletes a file unasked, leaves the desktop icons
  hidden after exit, or makes the mouse or Explorer feel slower.

## Constraints found on this PC

- Windows 11 26H2, build 26300.10251: affected by the right-click menu change.
- Three monitors. Positions are stored per monitor; if one is unplugged its
  fences move to the primary monitor and return when it is reconnected.
- The Desktop is inside a company OneDrive folder. The app must not trigger
  downloads of cloud-only files just to draw their icons.
- Rust, the C++ build tools and the Windows SDK are not installed. Building needs
  Rust plus Visual Studio's "Desktop development with C++" workload (several GB).
- An unsigned program may be blocked by company policy or show a SmartScreen warning.

## Approaches

| Approach | For | Against |
|---|---|---|
| **Rust + Windows APIs (chosen by you)** | Few MB, one .exe, memory safety | We draw the interface ourselves |
| C# + WPF | Quickest to build and change | About 75 MB in a comparable app |
| C++ + Windows APIs | Equally light | Memory bugs are easier to introduce |

## How it gets made (my calls)

- One Rust executable using Microsoft's `windows` crate. No browser engine and no
  UI framework.
- Each fence is its own borderless window. Start with plain GDI drawing; a
  GPU-backed renderer can use up the memory budget on its own.
- Double-click detection uses Raw Input, not a global mouse hook, so it cannot
  delay the mouse. Accessibility APIs tell an icon from empty desktop.
- Icons are toggled through Explorer's own command, after reading the current
  state, because the command is a toggle. The app re-attaches if Explorer restarts.
- Folder changes arrive as notifications, not polling.
- File menus load other programs' extensions, so they run in a short-lived helper
  process. A bad extension cannot then crash or bloat the main app.
- Settings are one JSON file in the user's AppData folder, written safely so a
  crash cannot corrupt it.

## Build order

1. **Prototype the risks:** a fence that stays on the desktop layer (including
   Win+D and an Explorer restart), double-click hide, and the menu fix. Measure
   memory. If any fails, come back to you before continuing.
2. Fence windows, saved layout and tray icon.
3. Shortcut fences.
4. Portal fences.
5. Hide/show, Replace desktop icons and the classic menu switch.
6. Check on all three monitors and measure against the memory target.

Logic such as layout, settings and navigation gets automated tests. Desktop
behaviour is checked by hand on this PC.
