# Paddock

Lightweight desktop fences for Windows 11. One small program, a few MB of memory, no
background service, no network connections.

- **Shortcut fences** hold links to programs, files, folders and Start menu apps. Drop them in.
  The originals are never moved.
- **Portal fences** show a folder that lives somewhere else and follow its changes.
- **Double-click the empty desktop** to hide the icons and fences, and again to bring them back.
- **Classic right-click menu** switches back to the menu from before Windows 11.
- **Replace desktop icons** hides the normal icons, so only the fences are left.

## Use

Start `paddock.exe`. Everything is in the menu of its tray icon.

- Move a fence by its title, resize it by its edges, double-click the title to roll it up.
- Right-click the title to rename or delete the fence. Deleting it does not touch your files.
- In a shortcut fence, drag items to reorder them. The item menu leaves out Delete, Rename and
  Cut, because they would act on the original. Entries added by other programs are not filtered.
- In a portal the files are real: Delete and Rename in the item menu act on them.

## Build

Needs [Rust](https://rustup.rs) and Visual Studio's "Desktop development with C++" workload.

```
cargo test
cargo build --release
```

The program is `target\release\paddock.exe`. It is not signed, so Windows may warn about it.

## Settings

Kept in `%APPDATA%\Paddock\settings.json`. A damaged file is kept as `settings.damaged-1.json`
and the app starts empty. Set `PADDOCK_HOME` to use another folder.

## If something goes wrong

**The desktop icons stay hidden.** Start Paddock again: it restores them. Or right-click the
desktop and choose View > Show desktop icons.

**Undo the classic menu by hand.** Delete these two keys and restart Explorer:

```
reg delete "HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}" /f
reg delete "HKCU\Software\Classes\CLSID\{51668040-5e31-4023-bbe3-149163bd80f1}" /f
```

## Known limits

- The classic menu relies on undocumented registry keys. A Windows update may break it.
- You cannot drop files into a portal.
- While a portal shows a USB drive, Windows may say the drive is in use when you eject it.
- Some network folders do not report changes. Those portals refresh every 30 seconds.
