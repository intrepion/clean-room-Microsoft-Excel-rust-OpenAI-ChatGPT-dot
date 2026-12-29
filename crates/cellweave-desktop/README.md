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

Known limits: native desktop displays basic cell sizes, RGB fills/text, underline, borders, alignment, number formatting and conditional fills; other presentation metadata roundtrips but does not yet have full native editing/rendering. No native chart gallery, external clipboard, drag selection, platform file picker or accessibility tree yet. Text input is Unicode, but the embedded font covers Latin/Greek/Cyrillic and supported glyphs only (unavailable glyphs render as ?); complex-script shaping and IME preedit are not implemented. Cells display a clipped single-line preview of multiline text. File paths and edit buffers remain local. Dirty status is deliberately conservative after undo. No Windows/macOS GUI runs or screen-reader checks are claimed from Linux alone.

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
