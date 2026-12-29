# v0.7: professional report printing

Cellweave remains an original clean-room spreadsheet. The web app is the active
distribution; there is no new downloadable release or tag for this milestone.

## Professional page layout

- Print scale is an integer percentage from 10 to 400. It changes the printed
  geometry without resizing cells or mutating worksheet content. The shared
  Rust planner calculates page capacity with a conservative pixel allowance.
  The browser uses the same effective scale for preview and PDF printing.
- Fit one page wide uses the visible columns in the selected print area, chooses
  the greatest integer percentage up to 100 that will fit, and reports the
  actual percentage. Layouts requiring less than 10% are rejected. While fit
  is enabled, column breaks are ignored but retained for later use; manual row
  breaks still apply. Actual commercial spreadsheet pagination may differ.
- Optional plain centered header and footer, plus a right-aligned page number
  (Page X of Y), are shown on every preview page. Text is bounded, rendered
  literally, and requires at least 0.3-inch margins on the relevant edge.
  Overlong visual labels may be clipped to available space; no rich formatting,
  images, dates, or per-page variants are supported.
- Repeat title rows can be set to an absolute contiguous interval of up to 20
  rows starting at the explicit print area (e.g. rows 2:3 for B2:H75). The
  shared planner reserves their height on each later vertical page band,
  omits hidden rows, and counts repeated cells toward the 20,000-cell
  rendered-work bound. Manual breaks within or immediately after title rows
  are not allowed. Row insertions/deletions adjust title references; deleting
  all title or data rows clears the repeat setting. The browser uses the
  same rows and preserves the title formatting on subsequent pages.
- These settings are stored in workbook JSON with defaults for older files.
  Existing worksheet geometry and print settings are preserved. All controls
  remain offline-capable.
- Supported standard XLSX mappings include pageSetup scale, fitToWidth=1 and
  fitToHeight=0 with pageSetUpPr fitToPage=1, and ordinary centered plain
  header/footer text with escaped ampersands plus the right page counter.
  Unsupported rich/multiple-section headers and alternate first/even-page
  variants are not interpreted. One sheet-local absolute row-only
  `_xlnm.Print_Titles` name maps to repeat rows when it matches the print area;
  column titles, multiple regions and titles outside the explicit area are
  outside the supported subset. Other fit modes are not interpreted.

The preview remains limited to 20,000 cells and 128 pages. Existing
formatting, undo, filter, and page-break behavior remains tested. Desktop
and mobile print UI parity is not claimed.

Local Chromium PDF extraction verified three physical pages with the title and
column heading on every page, and the first and last body rows only once.

Independent LibreOffice Calc on Omarchy opened the synthetic XLSX report and
exported a three-page PDF containing the report title, column heading, plain
header/footer, and the correct Page 1 of 3 through Page 3 of 3 text. This is
evidence from Calc, not from Microsoft Excel or every spreadsheet program.
To reproduce (optional external verification, not runtime dependencies):

```sh
qa=$(mktemp -d)
cargo run --locked -p cellweave-xlsx --example print_report -- "$qa/report.xlsx"
libreoffice -env:UserInstallation="file://$qa/profile" --headless \
  --convert-to pdf --outdir "$qa" "$qa/report.xlsx"
pdftotext -layout "$qa/report.pdf" "$qa/report.txt"
```

Verification before the consolidated PR: 219 Rust tests, all six coverage
gates (WASM 100% line/branch, XLSX 97.91% line / 90.78% branch), 25/25
intentional mutations killed, 57/57 browser tests at both root and Pages
subpath. The exact previously deployed v0.6 artifact successfully upgraded
to v0.7 on a local HTTP server, preserving multi-sheet formulas and prior
print settings, then saving and reopening new repeat-title/header settings
offline without clearing data. npm audit reports no vulnerabilities; Cargo
audit reports its existing allowed ttf-parser maintenance warning. No new
runtime dependencies.
