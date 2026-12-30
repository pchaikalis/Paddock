# Settings window, desktop menu entries, auto hide and icons in fences

Status: parts 1 and 3 approved on 2026-12-30. Part 2: the first method failed in a test; both ways to hide single icons were then rejected after more tests; a new choice is open (see below).

## Why

Version 1 keeps its switches in the tray menu and never touches the desktop icons one by one. The user wants to choose which features run, create fences from the desktop itself, have fences step back when not in use, and see an item in its fence only, not on the desktop as well.

## Goals

- One window to turn each feature on or off. Changes apply at once.
- "New fence" and "New portal" in the desktop's right-click menu, classic and Windows 11.
- Fences and portals that dim, collapse, or both, when the mouse is elsewhere.
- An item dragged from the desktop to a fence no longer shows on the desktop. It returns when removed from the fence, when the fence is deleted, and when Paddock closes.

## Limits that stay

All limits of the [first design](2026-12-30-desktop-fences-design.md) hold: under 10 MB, about 0% CPU when idle, no administrator rights for the app, no network, no global mouse hook, no UI framework. Files are never moved, renamed or deleted unasked. Nothing stays hidden after Paddock exits.

## Part 1: settings window, auto hide and collapse, classic menu entries

### Settings window

Opened from the tray menu, which shrinks to New fence, New portal, Hide or Show, Settings, Exit. An ordinary Windows window with standard controls. Opening it twice brings the first one forward.

| Setting | Default |
|---|---|
| Double-click the desktop to hide icons and fences | on |
| Classic right-click menu (asks before restarting Explorer) | as now |
| "New fence" and "New portal" in the desktop menu | on |
| Replace all desktop icons | off |
| Start with Windows | off |
| Auto hide: dim after 1 to 600 seconds, to 10 to 90 % | off; 5 seconds, 30 % |
| Auto collapse | off |

"Hide desktop icons that are in a fence" joins the window with part 2.

With double-click off, Hide in the tray menu still works.

### Auto hide

A fence dims to the chosen share of its normal opacity once the mouse has been away for the chosen time. Pointing at it, or dragging something over it, restores it at once.

### Auto collapse

The request said "collapse when the mouse is over it". It was read as the usual behaviour, and approved: a fence shows only its title bar, opens when pointed at, and closes shortly after the mouse leaves.

- Opens after 150 ms, so crossing the screen does not flash every fence. Closes 400 ms after leaving.
- Stays open while it is dragged, resized, renamed, shows a menu, or something is dragged over it.
- The roll-up arrow is hidden while this is on. Each fence's own rolled-up state is kept and returns when the setting is turned off.
- An open fence is drawn above the other fences, never above other apps.

Both settings apply to all fences and portals. No timer runs while nothing is due to change.

### Classic menu entries

Two per-user entries under `Software\Classes\DesktopBackground\Shell`, shown in the classic menu and under "Show more options". They run `paddock.exe --new-fence` or `--new-portal`. A running Paddock does the work; otherwise Paddock starts and then does it. Turning the setting off removes exactly these two entries. They are refreshed at start, in case the program was moved.

## Part 2: icons in fences

**Approved method: move the icon out of view. Tested on 2026-12-30, and it does not work.** Explorer accepted a position far off screen but put the icon at the edge of the visible desktop instead. A desktop refresh then rearranged other icons too. Details are in [the test results](../../spike-results.md).

| Way | Effect | Limits |
|---|---|---|
| Mark the item hidden and system (**rejected on 2026-12-30:** many programs can then not save the file) | Explorer hides it unless "Hide protected operating system files" is off. The file stays where it is | Tested with one empty file: works, if Explorer is also told. Items on the shared desktop need administrator rights. Changes the file's attributes. A crash leaves items hidden until the next start. OneDrive's reaction is unknown |
| Mark it hidden only | As above | Still shown, faded, where "show hidden files" is on |
| Move the file to a Paddock folder | Works for every own item | Leaves a synced desktop on every device; a crash leaves files elsewhere |
| Tell Explorer the item is gone, without marks | Hides any item, changes no file | **Rejected on 2026-12-30:** icons lose their spots, and Explorer hung during the tests. The hangs were later traced to a leftover Explorer process, most likely not to this method |
| Hide all icons and show the rest in fences | Exists already as "Replace all desktop icons" | All or nothing |

Whatever is chosen: Paddock records an item before hiding it, restores only what it recorded, and restores it to the attributes it had before. 

What the test on 2026-12-30 showed:

- Setting the marks is not enough: Explorer missed the change and kept the icon. Paddock must also send Explorer the notice for a deleted item, and the notice for a new item when it shows the item again.
- With both, the icon went away, stayed away when Explorer re-read the desktop, and came back. No other icon moved.
- Without the marks the notice alone hides the icon only until the next re-read. That could serve items on the shared desktop, but they would keep coming back.
- Not tested: whether an item returns to its old spot when that spot is not the first free one, and what OneDrive does on other devices.

### Chosen on 2026-12-30: move files into fences

Built. The user confirmed this choice after the retest below.

- **What moves:** a file, folder or shortcut that lies directly on the user's own desktop and is dropped on a shortcut fence. Items from elsewhere stay links, as now. So do items on the shared desktop, which would need administrator rights, and these keep showing on the desktop.
- **Where to:** `Paddock items (name of this PC)`, a folder next to the desktop folder. The name keeps PCs apart that share a desktop through OneDrive. It is on the same drive, so a move is an instant rename. Where OneDrive holds the desktop, it keeps holding the files.
- **Back to the desktop:** when the item is removed from the fence, the fence is deleted, the setting is turned off, or Paddock closes. Nothing is ever overwritten: if the name is taken, the item returns as `name (2)`.
- **Safety:** the settings record every move before it happens. The next start compares the record with the disk and finishes or undoes what a crash left half done. Files are only renamed on the same drive, never copied and deleted.
- **Nothing stays behind:** whatever is in that folder without a record goes to the desktop at the next start or exit.
- **Only the right file:** names are compared as the file system does, and the creation time tells a file from a newer one with its name.
- **Never moved:** Paddock's own program and settings, and folders around them.
- **Files in use:** if a file cannot be moved, it stays where it is, and the user is told which, why and where.
- **Setting:** "Move desktop items into fences". Items already in fences move only after the user agrees.

Known drawbacks: the path of a file changes while it is in a fence, so recent-file lists and links to it break until it returns. Each start and exit moves the files, which OneDrive syncs. Icons return to the first free spot, not their old one.

### Retest on 2026-12-30: hiding without moving files works

On a healthy Explorer, hiding with notices passed: no freeze, no other icon moved, and hidden icons returned to their exact spots. Details are in `docs/spike-results.md`. The user chose moving files before this result was known, was asked again, and **chose moving files**. Hiding stays a tested alternative.

- **Drawback:** an icon flashes for up to about 60 ms when its file is saved or something else changes on the desktop.
- **After a crash of Paddock:** nothing is moved or marked. Hidden icons come back when the desktop is refreshed.
- **To prove before release:** folders and shortcuts, items on the shared desktop, and Explorer restarting while items are hidden.

## Part 3: Windows 11 menu entries

Microsoft shows an app in the new menu only if it has package identity and an `IExplorerCommand` handler. This needs a small extra DLL and a signed identity package that points at `paddock.exe`.

- The package is signed with a certificate made on this PC. The PC must trust it; that may need administrator approval once. Ask the user before making or trusting it.
- Other people must make their own certificate, or the project needs a paid signing service. The README will say so.
- The setting in part 1 covers both menus once this is installed.

## Order

Three pull requests, in the order above. Part 1 does not depend on the other two.
