# Shortcuts on the shared desktop leave it too

Approved on 2026-12-30. Many programs put their shortcut on the desktop that all accounts share. An ordinary account cannot move files there, so such a shortcut stayed on the desktop when it was dropped in a fence. Paddock now hides only its icon.

| Way | Effect | Limits |
|---|---|---|
| **Tell Explorer the icon is gone, each time it comes back (chosen)** | No file is touched, no administrator rights | The icon can show for up to about 0.06 s when the desktop changes |
| Move the file to the own desktop once | Then it moves like other items | Administrator approval for each. Gone for every account. An update may put it back |

## Rules

- **What:** a file directly on the shared desktop that is in a shortcut fence. Folders there stay visible: showing one again can push other icons.
- **When:** while "Move desktop items into fences" is on. The icon returns when the item is removed, its fence is deleted, the setting is turned off or Paddock closes.
- **Its spot** is saved before it is hidden, and the icon goes back there. After a clean exit the saved spot is forgotten, because the user may move the icon meanwhile.
- **Items already in fences:** the first start asks once whether items that still show on the desktop, own or shared, should show only in the fences.
- **Explorer:** a thread listens for changes of the desktop's icon list and does nothing in between. It sends a notice only for icons that are really there. If one keeps coming back, it slows down and then stops until the next change.
- **Explorer restarts:** the thread connects again.
- **Paddock crashes:** no file changed. The icon returns when the desktop is refreshed.
