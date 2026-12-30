# Customize a fence, and fences at the bottom of the screen

Approved on 2026-12-30. The user wants to change how each fence looks, and wants a fence dragged to the bottom of the screen to collapse from the top instead of being hidden or jumping.

## Customize

"Customize..." in the menu of a fence or portal opens a small window for that one fence.

| Setting | Choices |
|---|---|
| Background, title bar and text colour | Windows' own colour picker |
| Background opacity | 20 to 100 %. Icons and text stay fully visible |
| Corner radius | 0 to 24 |

- Changes show at once and are saved. "Use for all fences" copies the look to every fence and asks first if that replaces another custom look. "Reset" goes back to the standard look.
- Auto hide dims the whole fence on top of the chosen opacity.
- The fence stays open and bright while its Customize window is open.

**Drawing.** Windows offers only a few fixed corner sizes, and one opacity for a whole window. So Paddock makes the transparency itself (`UpdateLayeredWindow`): the contents are drawn on black and on white, and the difference is their opacity. Considered instead: Windows' fixed corners (no free radius) and window regions (jagged edges).

**Colour picker.** It runs in a helper process, like the other dialogs.

## Fences at the bottom

- A fence or portal dropped with its lower edge within 16 units of the bottom of the work area, or below it, is attached there. Dropped anywhere else, it is normal again. Resizing never attaches a fence.
- Attached, the title bar is at the bottom edge and stays there. The items are above it. Rolling up, by hand or by itself, moves the top edge down to the title.
- Attaching does not roll a fence up. It works on every monitor and follows the taskbar.
- Considered instead: title on top while open. Rejected by the user, because it moves away from the mouse.
