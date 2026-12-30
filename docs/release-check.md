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
