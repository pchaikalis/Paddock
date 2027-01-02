# Paddock

Lightweight desktop fences for Windows 11: small panels on the desktop that keep your programs,
files and folders in order. Written in Rust with plain Windows calls. No background service, no
network connections, no administrator rights.

![Two fences with shortcuts and files, and one rolled up](docs/images/fences.png)

*Demo files on a plain background. Left: shortcut fences, one of them rolled up. Right: a portal
showing a folder.*

> Early version. What has and has not been tested is listed in
> [docs/release-check.md](docs/release-check.md).

## Features

- **Shortcut fences** hold links to programs, files, folders and Start menu apps. Drop them in.
- **Items leave the desktop** while they are in a shortcut fence, and return when you take them
  out or close Paddock. Items from anywhere else are only linked and never move.
- **Shortcuts on the desktop that all accounts share** leave it too. Paddock hides only their icon,
  so it needs no administrator rights and other accounts notice nothing.
- **Portal fences** show a folder that lives somewhere else and follow its changes.
- **Double-click the empty desktop** to hide the icons and fences, and again to bring them back.
- **Auto hide** dims fences while the mouse is elsewhere, after a time you choose.
- **Auto collapse** shows only a fence's title until you point at it.
- **Customize** each fence: colors, title alignment, background opacity and corner radius.
- **Fences at the bottom of the screen** keep their title at the bottom edge and open upwards.
- **New fence and New portal** in the desktop's own right-click menu.
- **Smooth movements** when fences open, close, fade and scroll, and when Dock and Clear follow the buttons. With Liquid they swing.
- **Taskbar layouts:** Classic, Clear or Dock, with your own opacity, corners and spacing.
- **Taskbar themes:** Plain, Outline, Floating, Frosted, Dark or Liquid, and a taskbar that fades while you do not use it.
- **Start menu themes:** the same six around the Start menu and its search results.
- **Folder windows** in Glass or Mica, and one button that gives all your folders the same view and can put it back.
- **Classic right-click menu** switches back to the menu from before Windows 11.
- **Replace desktop icons** hides the normal icons, so only the fences are left.

| | Measured with five fences |
|---|---|
| Memory | about 3 MB (private), 1.4 MB more with a taskbar layout, about 0.3 MB more with a theme for it and 0.5 MB once that has moved, and 1.5 MB more once Start was opened with a theme |
| Processor, idle | close to zero |
| Program size | about 1.4 MB, one file |

## Install

1. Download `Paddock-Setup-<version>.exe` from the
   [latest release](https://github.com/pchaikalis/Paddock/releases/latest).
2. Run it. It installs for your account only and needs no administrator rights.

It needs 64-bit Windows 11. The installer is not signed yet, so Windows may show "Windows protected your PC".
If you downloaded it from the page above, choose **More info**, then **Run anyway**. To check the file first,
compare its SHA-256 with the one in the release:

```
Get-FileHash Paddock-Setup-<version>.exe
```

To update, run the newer installer. Your fences and settings stay.

## Use

Start Paddock from the Start menu. Everything is in the menu of its tray icon and in the settings window.

![The tray menu](docs/images/tray-menu.png)

| Menu entry | What it does |
|---|---|
| New fence | Adds an empty shortcut fence |
| New portal... | Asks for a folder and shows it in a fence |
| Hide fences and icons | The same as double-clicking the empty desktop |
| Settings... | Opens the settings window |
| Exit | Closes Paddock and brings hidden icons back |

![The settings window](docs/images/settings.png)

The settings are in six categories. Changes apply at once. The window follows the light or dark theme
and the accent color of Windows.

| General | What it does |
|---|---|
| Start with Windows | Starts Paddock when you sign in |
| Animations | Moves and fades fences and the taskbar smoothly. On by default. Off as well while "Animation effects" is off in Windows, or in a remote desktop session |

| Desktop | What it does |
|---|---|
| Hide with a double-click | Off: double-clicking the desktop does nothing. Hide in the tray menu still works |
| Replace desktop icons | Hides the normal icons and keeps the fences |
| Classic right-click menu | Switches the menu for your user account. Asks before restarting Explorer |
| Paddock in the desktop menu | Adds "New fence" and "New portal" to the desktop's right-click menu. In the Windows 11 menu they are under "Show more options". On by default |

| Taskbar | What it does |
|---|---|
| Customize the taskbar | Off by default. The taskbar is normal again when you turn this off or close Paddock |
| Classic | Full width, with the buttons at the left |
| Clear | Only a small tile around each button. The desktop shows between them |
| Dock | A rounded bar around the buttons and one around the tray |
| Plain | No theme |
| Outline | A line in your accent color around each part |
| Floating | A soft shadow and a thin light edge |
| Frosted | What is behind the taskbar shows through blurred. Only in Classic and Dock, and it needs "Transparency effects" in Windows |
| Dark | Black over the taskbar, with a fine light line. It switches Windows to dark mode, and back when you no longer use Dark or close Paddock. Your apps keep their mode |
| Liquid | Blurred glass with a bright edge. Its parts swing a little when they get longer. In Clear, and without "Transparency effects" in Windows, there is no blur |
| Fade when not in use | The taskbar fades to a third. It is back when the mouse is on it, Start or another part of it is open, or a program asks for attention |
| Darkness | With Dark, in place of Opacity: 20 to 60 %. It darkens the icons as well |
| Opacity | 40 to 100 %, with Frosted and Liquid 40 to 90 %. It fades the icons as well |
| Corners | How round they are, in Clear and Dock. With Frosted 0, 4 or 8. Liquid has an opacity and corners of its own |
| Space around the buttons | In Dock |
| Full width | In Dock: one bar from edge to edge |

Paddock only cuts the shape of the Windows taskbar, on every monitor, and draws a theme in windows of its own that
let every click through. Nothing runs inside Explorer. The color
stays the one set in Windows, under Settings > Personalization > Colors. Only Dark changes it: it lays black over the taskbar and
turns on "Dark" for the Windows mode there. If you choose light in Windows meanwhile, it stays light and Plain is shown until you
press Dark again.

| Start menu | What it does |
|---|---|
| Customize the Start menu | Off by default. Start is normal again when you turn this off or close Paddock |
| Plain | No theme |
| Outline | A line in your accent color around the panel |
| Floating | A soft shadow and a thin light edge |
| Frosted | What is behind Start shows through blurred. It needs "Transparency effects" in Windows |
| Dark | Start gets darker, with a fine light line around it. It switches Windows to dark mode, as on the taskbar |
| Liquid | Blurred like Frosted, with a bright edge. Its light runs around the panel once when Start opens. Without "Transparency effects" only the edge shows |
| Darkness | With Dark, 20 to 60 %. It darkens the text and icons as well |
| Opacity | With Frosted and Liquid, 60 to 90 %. It fades the text and icons as well |

The theme appears when the panel has come to rest, on the monitor where Start opens, and goes before it closes. It is drawn
in windows of its own that let every click through. If a phone is linked and its panel is open beside Start, the theme is around both.
Nothing runs inside Start.

| Folders | What it does |
|---|---|
| Style folder windows | Off by default. Needs dark mode. Folder windows are normal again when you turn this off or close Paddock |
| Glass | The blurred desktop and windows behind show through |
| Mica | A quiet tint of your wallpaper |
| Details, List, Tiles, Large icons | The view for Tidy all folders |
| Tidy all folders | Gives every folder you have opened before this view. It says how many and asks first. This stays when you close Paddock |
| Put back | Returns the views you had before. It leaves alone what you changed since. Shown only when there is something to put back |
| Tighter rows | Less space between files, in every folder window. It is "Compact view" from File Explorer's View menu, and stays when you close Paddock |

Tidy changes only the kind of view and the icon size. Sorting, grouping, columns, the desktop, This PC and the windows
for opening and saving files stay as they are. Close your folder windows first: one that is open can save its old view again.

| Fences | What it does |
|---|---|
| Move desktop items into fences | An item dropped from your desktop is moved to the folder `Paddock items (name of this PC)`, next to your desktop folder. A file from the desktop that all accounts share stays where it is, and only its icon is hidden. Both return when you remove the item, delete the fence, turn this off or close Paddock. On by default |
| Auto collapse | Every fence opens when you point at it and closes when you leave. It stays open while its menu, a rename box or a drag is in use. Rolling up by double-click is off meanwhile |
| Auto hide | Dims every fence after 1 to 60 seconds, to 10 to 90 % of its normal strength |

- Move a fence by its title, resize it by its edges, double-click the title to roll it up.
- Drop a fence at the bottom edge of a screen to attach it there: the title stays at the bottom, the
  items are above it, and it rolls up downwards. Drag it away and it is a normal fence again.
- Hold Ctrl and turn the mouse wheel over a fence or portal to make its icons larger or smaller, from 24 to 96
  pixels. Each one keeps its own size.
- Right-click the title to rename, customize or delete the fence. When you delete it, its desktop items
  go back to the desktop; nothing else is touched.
- In a shortcut fence, drag items to reorder them. The item menu leaves out Delete, Rename and
  Cut, because they would act on the original. Entries added by other programs are not filtered.
- In a portal the files are real: Delete and Rename in the item menu act on them.

### Customize a fence

Right-click the title of a fence or portal and choose Customize...

![A portal and its Customize window](docs/images/customize.png)

Changes show at once and are saved. The alignment is for the title only. The opacity is only for the background: icons and text stay solid.
"Use for all fences" copies this look to the others, and "Reset" goes back to the standard look.

## Build

Needs [Rust](https://rustup.rs) and Visual Studio's "Desktop development with C++" workload.

```
cargo test
cargo build --release
```

The program is `target\release\paddock.exe`.

The installer needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) as well:

```
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

It makes `target\installer\Paddock-Setup-<version>.exe` and its checksum.

### Releases

A pushed version tag makes GitHub test and build Paddock and save a draft release; see
[the checks before a release](docs/release-check.md#publish-a-release). Releases after 1.1.0 carry a proof of where
they were built. With the [GitHub CLI](https://cli.github.com) you can check a download:

```
gh attestation verify Paddock-Setup-<version>.exe --repo pchaikalis/Paddock
```

Version 1.1.0 and older were built on a PC and have only a checksum.

## How it works

Fences are windows that belong to the desktop, so they stay visible with Win+D and behind normal
windows. Icons, item menus, opening and renaming run in short-lived helper processes of the same
program. That keeps Paddock small, and another program's faulty Explorer add-on cannot crash it.
Nothing of Paddock runs inside Explorer: it asks Windows for the background of a folder window from outside, and
Windows draws it. The views of folders are Windows' own settings for your account.

| Folder | Contents |
|---|---|
| `src/` | The rules, with unit tests: settings, layout, portals, items |
| `src/win/` | The Windows layer: windows, drawing, menus, dropping, registry |
| `installer/` | The installer and its icon |
| `docs/` | Design, build plan, experiment results and release checks |

## Settings

Kept in `%APPDATA%\Paddock\settings.json`. A damaged file is kept as `settings.damaged-1.json`
and the app starts empty. While folders are tidied, their earlier views are beside it in `views.json`. Set `PADDOCK_HOME` to use another folder.

## Remove Paddock

Uninstall it in Windows Settings > Apps > Installed apps. Paddock closes first, so desktop items leave the
fences and return to the desktop. If one cannot, you are told which, and nothing is removed.

This also removes "Start with Windows", the entries in the desktop's right-click menu and, if Paddock
turned it on, the classic menu (from the next sign-in). The taskbar and folder windows return to normal, Windows gets
its light mode back if Dark had changed it, and folders get their earlier views back. Tighter rows is turned off if Paddock turned it on. You are asked whether to delete your fences and
settings as well.

If you use `paddock.exe` without the installer, run `paddock.exe --uninstall` before you delete it. Add
`--forget` to delete the settings too.

## If something goes wrong

**Items are missing from the desktop.** If Paddock was ended by force, they are in
`Paddock items (name of this PC)`, next to your desktop folder. Start Paddock and choose Exit: they
go back. If one cannot, for example because it is open in a program, Paddock names it, the reason
and its folder. Close it and do the same again, or move it back yourself.

**A program's icon is missing from the desktop.** If Paddock was ended by force, click the empty desktop
and press F5. The shortcut itself never left.

**A copy you saved from a fence is on the desktop.** "Save as" suggests the folder the item is in.
Paddock moves such copies to the desktop when it starts or closes.

**The desktop icons stay hidden.** Start Paddock again: it restores them. Or right-click the
desktop and choose View > Show desktop icons.

**The taskbar keeps its shape, stays faded, or its buttons stay at the left.** This can happen if Paddock was ended by
force. Start Paddock again and choose Exit. Or restart Explorer, and choose the alignment in Windows Settings >
Personalization > Taskbar.

**The Start menu stays see-through.** This can happen if Paddock was ended by force. Start Paddock again: it puts that
right. Or sign out and in.

**Windows stays in dark mode.** This can happen if Paddock was ended by force. Start Paddock again and choose Exit, or
choose the mode in Windows Settings > Personalization > Colors.

**Folder windows keep their Glass or Mica.** This can happen if Paddock was ended by force. Close them and open them
again, or start Paddock and choose Exit.

**Undo the classic menu by hand.** Delete these two keys and restart Explorer:

```
reg delete "HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}" /f
reg delete "HKCU\Software\Classes\CLSID\{51668040-5e31-4023-bbe3-149163bd80f1}" /f
```

**Remove "New fence" and "New portal" by hand.**

```
reg delete "HKCU\Software\Classes\DesktopBackground\Shell\Paddock.NewFence" /f
reg delete "HKCU\Software\Classes\DesktopBackground\Shell\Paddock.NewPortal" /f
```

## Known limits

- While a desktop item is in a fence its path is different, so recent-file lists and links to it do
  not work until it returns. OneDrive syncs the move if it holds your desktop.
- Returning items take the first free spot on the desktop, not their old one.
- An icon that Paddock hides on the shared desktop can flash for a moment when something else on the
  desktop changes. Folders on the shared desktop stay visible.
- If your desktop folder moves to another drive while items are in fences, Paddock cannot bring them
  back by itself. It tells you where they are. Choose Exit before you move the desktop.
- `paddock.exe`, its settings and the folders around them are never moved into a fence.
- When everything is hidden, the desktop icons disappear at once while the fences fade.
- In Clear, the tiles join into one while the buttons slide, and separate about a second later. If Windows reports the
  buttons late, an icon at the end of the row can be cut for a moment.
- The edges of a taskbar layout are cut hard, without smoothing. Outline and Floating cover them.
- Frosted uses a function of Windows that Microsoft does not document. If a version of Windows refuses it, Plain is shown
  and the settings say so. In high contrast there are no themes and the taskbar does not fade.
- Dark darkens icons and text as much as the background. The darker, the harder small text is to read.
- Liquid does not bend what is behind it, as real glass would. In Clear it has no blur, and with round corners the ends of the line
  under the active program touch the edge.
- Frosted and Liquid make the text and icons of Start paler too. In high contrast there is no theme for Start.
- When a linked phone's panel opens or closes beside Start, the theme goes and is back after about 0.3 seconds. While Start is open
  with a phone linked, Paddock looks for that panel five times a second, which takes 1 to 4 % of one processor core.
- If you press the Windows key in the search results on a second monitor, the line stays there for about a tenth of a second.
- Themes for Start were tested with one version of Windows 11 (build 26300). If Paddock does not find the panel, Start
  stays as it is.
- When a program goes full screen, the line of a theme can stay for about a tenth of a second.
- In Clear, and in Dock without Full width, the empty parts of the taskbar belong to what is behind them. The
  "Show desktop" strip in the corner is cut away in Clear and with Full width.
- A taskbar layout follows a change of the tray icons within 15 seconds, other changes at once.
- If Paddock cannot read the taskbar of a Windows version, it leaves the taskbar as it is and says so in the settings.
- In Glass and Mica the toolbar, the column headers, the strip by the scroll bar and Explorer's Home page stay dark: Explorer
  paints them itself.
- Glass and Mica are a flat gray while "Transparency effects" is off in Windows, and Glass also in windows that are not active.
- A folder window can be dark for a few hundredths of a second when you switch to it or away from it, because Explorer
  removes the look each time.
- Tidy all folders does not reach folders you have never opened. Open them once and press it again.
- The classic menu relies on undocumented registry keys. A Windows update may break it.
- You cannot drop files into a portal.
- While a portal shows a USB drive, Windows may say the drive is in use when you eject it.
- With swapped mouse buttons, double-click hiding may react to the wrong button.
- While a portal is open, Windows refuses to rename the folders above it.
- Some network folders do not report changes. Those portals refresh every 30 seconds.

## License

[MIT](LICENSE)
