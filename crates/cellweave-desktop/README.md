# Cellweave native desktop

An original, responsive spreadsheet editor using the shared deterministic Cellweave worksheet and portable workbook codec. The interface and text rendering use raw wgpu; no UI or game engine is required. The default workspace compiles the portable editor model/tests without a graphics context. Build the native executable explicitly:

```sh
cargo test --locked -p cellweave-desktop
cargo clippy --locked --release -p cellweave-desktop --all-targets --features native -- -D warnings
cargo build --locked --release -p cellweave-desktop --features native
target/release/cellweave
target/release/cellweave --blank
target/release/cellweave --open path/to/workbook.cellweave.json
target/release/cellweave --smoke-test
target/release/cellweave --render-smoke-test
```

On Windows, use `target\release\cellweave.exe` in PowerShell. Linux uses Wayland or X11; macOS uses Metal and Windows uses DX12 (all wgpu-supported backends), subject to the installed graphics drivers. The native release binary embeds an unmodified OFL Liberation Sans font, so it needs no external font asset.

The window opens an editable sample workbook. New creates a blank workbook. Click a cell or use arrows/Tab/Page Up/Down; click its formula bar, double-click, Enter or F2 to edit existing input. Typing starts replacement; Enter commits and moves down; Tab commits and moves right; Shift+Tab moves left; Escape cancels. Delete clears a selected cell. Ctrl/Cmd+A selects the input text while editing. The address box (Ctrl/Cmd+G or F5) jumps to any supported A1-style address. Ctrl/Cmd+Home/End moves to the first/last occupied region; mouse wheel scrolls rows and Shift+wheel scrolls columns. Undo/Redo buttons and Ctrl/Cmd+Z/Y (or Shift+Z) support up to 128 individual edits.

New, Open/Save, Import/Export CSV use the toolbar or Ctrl/Cmd+N/O/S/I/E. XLSX in/out use their toolbar buttons or Ctrl/Cmd+Shift+I/E; also open XLSX with --open PATH. XLSX import replaces the full workbook and leaves it unsaved; export does not change the active JSON save path. File dialogs accept a local absolute or working-directory-relative path; Ctrl/Cmd+Shift+S saves a copy to another path. Open JSON validates the full shared workbook before replacing any grid. CSV is values-oriented export, not a lossless workbook format; JSON preserves formulas. JSON/CSV imports are bounded UTF-8; binary XLSX uses a bounded shared codec, and invalid input leaves the prior document unchanged. Enter twice to confirm replacing an existing destination or opening over unsaved work. Save stages and flushes a same-directory file, then publishes without replacing a destination unless explicitly confirmed. New and Close require confirmation with unsaved edits. File systems without hard links may reject creating a new destination rather than risk replacing it; confirmed saves use rename. No external network operations, macros or formula execution outside the shared Rust evaluator.

Headless `--smoke-test` runs the native editor model through formula editing, undo/redo, exact JSON and CSV file roundtrips, malformed import rollback and emits a deterministic FNV digest. It requires no display and returns nonzero on failure. `--render-smoke-test` uses an isolated offscreen native wgpu texture, verifies nonblank rendered pixels, identical redraw and a changed formula-result pixel crop without opening a window or sampling unrelated displays. It requires a functioning GPU or software adapter. `--window-smoke-test` opens one real native window, renders once and exits.

Native range editing: drag across cells or use Shift+arrow keys/Shift-click.
Ctrl/Cmd+C/X/V exchanges bounded raw-cell TSV with the operating-system clipboard.
Use **Paste rich** (Ctrl/Cmd+Alt+V) for the explicit internal snapshot preserving
relative formulas, styles and supported merged/validation metadata. Cut stages a
move until Paste rich is chosen; ordinary Paste always treats OS text as
external, even when byte-identical, and never clears a pending cut source.
External TSV paste is atomic. Blank cells clear their destination. If the
system clipboard is unavailable, the internal snapshot remains accessible
only via explicit Paste rich. The text-only arboard
adapter supports Windows, macOS, X11 and compatible Wayland compositors.
The native format ribbon provides copy/cut/paste/rich paste, bold, currency, percent,
general and fill; the Tools dialog has clickable command presets that do
not execute until confirmed. AccessKit exposes visible grid cells, values,
selection, formula field, toolbar actions and modal controls to the platform
accessibility system. Physical screen-reader interaction is not yet certified. Ctrl/Cmd+D/R fills down/right.
Drag the selection's bottom-right handle to fill; drag a column header's
right edge to resize. Delete clears the range as one edit.

Use **Tools…** (Ctrl/Cmd+Shift+F) for row/column insert/delete, merge/unmerge,
bold/italic/underline/wrap/border, alignment, size, colors, number formats,
sort/filter/freeze panes, find/replace, conditional fills, validation lists
and chart creation/edit/removal. For advanced data tools, select data rows and use `sort-keys A asc, B desc` or `dedupe A,B`; select one literal-text column and use `split ,`, `split tab`, or `split space`. Select headers plus data for `filter-all A eq West | B ge 100`. Clear criteria with `unfilter`. The dialog lists command examples, and
Ctrl/Cmd+F starts the find command. For example: select A1:C8, type
`chart column Budget` or `chart stacked-column Revenue` for two or more series, then use **Charts** to browse the live chart previews
(Next/Enter advances; Escape closes). Native charts draw all eight types (including single-series area and stacked column/bar) in
raw wgpu. Source tables, formulas and presentation use the shared model.

Known limits: the native interface is command-based for advanced tools, rather
than the web ribbon and dropdown controls. Font family and italic are stored
but use a single embedded regular face for display; bold is approximated.
The system clipboard, inline formula autocomplete, native file picker and
native accessibility tree are not yet implemented. The browser has the
fuller presentation/interaction experience. Text input is Unicode, but the embedded font covers Latin/Greek/Cyrillic and supported glyphs only (unavailable glyphs render as ?); complex-script shaping and IME preedit are not implemented. Unwrapped cells display a clipped single-line preview; wrapped cells use bounded row geometry. File paths and edit buffers remain local. Dirty status is deliberately conservative after undo. No Windows/macOS GUI runs or screen-reader checks are claimed from Linux alone.

Font: Liberation Sans Regular, unchanged, digitized data © 2010 Google Corporation, copyright © 2012 Red Hat, Inc. Licensed under the SIL Open Font License 1.1, see [included license](assets/Liberation-Sans-OFL.txt). Source: https://github.com/liberation-fonts/liberation-fonts. SHA-256 `ef452d55117c6b4b8b0a51f842c1ab16362518225f6c806b0e91f18ed0e331f5`. Redistributable native packages must include this license text.

Portable editor model coverage on Omarchy is 459/467 lines (98.29%) and 76/76 measured branch outcomes (100%). The GPU/event code is excluded from this headless instrumented report and checked through native Clippy and offscreen readback. Audit passed with a transitive unmaintained ttf-parser 0.25.1 warning (RUSTSEC-2026-0192); no external fonts are parsed, just the embedded verified Liberation font. No advisory is suppressed.

### Worksheets

The worksheet toolbar below the formula field offers previous/next, Add,
Rename, Delete and Move left/right. Ctrl+Page Up/Down switches sheets; Ctrl+Z/Y
undoes/redoes edits across worksheets. Use `=Data!A1` or
`=SUM('Sales data'!A1:A10)`; names containing apostrophes double them.
Workbook JSON opens v1/v2 and preserves v3 presentation metadata; plain books save as v2. CSV
import replaces only the active worksheet (undoable), export contains its
calculated values. Older single-sheet clients cannot open v2 files.

For print settings use `print-area` on the selected rectangle or `print-area clear` for used cells,
`print-paper a4 landscape`, `print-margin 500 500 500 500` (thousandths of an inch;
left, right, top, bottom), and `print-break-row` / `print-break-col` to toggle a break before
the first selected row/column. `print-plan` reports the planned page count; `print-reset` restores
automatic defaults. Preview/PDF printing is available in the browser client; save or export the
workbook to open it there.

Professional worksheet controls: `height 64`, `auto-height`, `hide-rows`,
`show-rows`, `hide-cols`, `show-cols`, `group-rows`, `collapse-rows`,
`ungroup-rows` and equivalent column commands. Numeric validations:
`validate-number whole 0 100`, `validate-number decimal 0.5 9.25`, or
`validate-number date 45292 45657`. Conditional formatting:
`contains ff0000 | Overdue`, `duplicates ffdd00`,
`scale 0 100 000000 ffffff`, `bar 0 100 008866`.

Use `table-sort Orders | B asc`, `table-filter Orders | A eq West`,
or `table-unfilter Orders` to operate on a named table without selecting its
range; headers and totals are preserved.

Delimited file import auto-detects comma, tab, semicolon or pipe. The browser also offers a preview, explicit dialect selection and a literal-text option.


Professional editing commands: `number accounting`, `number scientific`,
`number time`, `number elapsed`, or a documented bounded number-format code;
`note Text`, `link https://example.org` (or `link #A1`),
`inspect-note`, `protect`, `unprotect`, `find-book text`, and
`replace-book old | new`. Notes and protection persist in workbook JSON/XLSX.
