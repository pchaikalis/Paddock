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
