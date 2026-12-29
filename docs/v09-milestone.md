# v0.9 — Everyday editing and reliability

This milestone polishes the existing editor rather than changing the workbook format.
It is an original implementation, not an assertion of Excel feature parity.

## Browser editing and accessibility

- Formula entry exposes an editable ARIA combobox with its existing suggestion list.
  The input retains focus; Arrow Up/Down changes the active option, Tab accepts
  the completion, Escape dismisses it without discarding the typed prefix, and
  Enter applies the value and returns focus to the active cell. Escape again
  cancels the edit. The visible active option and its accessible identity agree.
- Ctrl/Command+D fills down, Ctrl/Command+R fills right when the worksheet has
  focus. They use the existing atomic fill operation (relative references and
  formatting, one undo). They do not intercept typing in the formula bar.
  Native desktop already supports these shortcuts.
- Home jumps to the first visible column of the current row; Ctrl/Command+Home
  jumps to the beginning of the worksheet. Page Up/Down move approximately one
  viewport, Shift extends the selection, and Ctrl/Command+Page Up/Down switch
  adjacent worksheets without wrapping. These commands are scoped to worksheet
  focus; the browser may reserve some combinations on particular systems.
- Tests assert focus, real ARIA attributes and options, keyboard editing and
  undo/redo. Actual screen-reader speech and platform-specific browser shortcuts
  are not certified.

## Selection statistics

A selection of multiple cells shows total unique cells, nonblank count,
numeric count, error count when nonzero, and sum/average/min/max when applicable.
The shared Rust operation includes hidden/filtered cells by logical address;
overlapping rectangles count once. Text and booleans are not silently coerced
to numbers. An array anchor uses its displayed first value; spill children
count their own value. Blank cells are omitted from nonblank count. Overflow
makes sum and average unavailable, not zero. Bounds: at most 16 rectangles,
4,096 positions before deduplication, and a shared evaluation work budget.
A selection beyond the limit still works for supported editing, but statistics
are explicitly unavailable. No partial or inaccurate aggregate is shown after
a work-limit error. The browser debounces calculation by 120 ms; there is no
scan while a pointer continuously changes the selection. Native UI does not yet
show this status bar aggregate.

## Large workbooks and upgrades

The browser regression imports 8,192 sparse values and two corner/dependent
cells, navigates to the physical worksheet limits while retaining a bounded
visible DOM, switches worksheets and saves/reopens offline. The shared
release benchmark evaluates overlapping selected rectangles on a workbook with
8,192 sparse data cells and 2,048 cross-sheet formulas, using 32 deterministic
edits. It verifies exact aggregate counts, sums and averages and a stable digest.
No production dependencies were added, and workbook versions and all existing
coverage, mutation, audit and platform checks remain unchanged.

The real deployed v0.8→v0.9 upgrade check retains the service analysis workbook,
both stacked chart types, a cross-sheet formula and print settings, then edits
and recalculates the migrated workbook offline. See
`web/tools/verify-upgrade.mjs` for reproducing with trusted authenticated builds.
No downloadable release was published for this milestone.
