# Title alignment, and settings in a modern look

Approved on 2026-12-30 with a clickable drawing.

## Title alignment

"Title alignment" in the Customize window: left (standard), center or right. It moves the fence's title only; the names under icons stay centered. It belongs to the look, so "Use for all fences" and "Reset" include it. A centered title is centered in the whole title bar, unless it is too long for that.

## Windows

- **Settings** has three categories at the left: General, Desktop and Fences. Every setting is a row with a name, a short explanation and a toggle. A click anywhere in the row switches it.
- **Auto hide** has two sliders. The time goes from 1 to 60 seconds. A longer time that was saved earlier stays until the slider is moved.
- **Customize** looks the same.
- Both follow the light or dark theme and the accent color of Windows, also while they are open. An accent color that would hardly show is made lighter or darker. In high contrast they use Windows' own colors.
- Changes still apply at once.

**How:** the controls stay ordinary Windows check boxes, radio buttons, push buttons and sliders; Paddock only draws them (`NM_CUSTOMDRAW`). So the keyboard and screen readers work as before. Considered instead: WinUI (a large extra library, against the memory target) and completely own controls (no screen readers without much more code).
