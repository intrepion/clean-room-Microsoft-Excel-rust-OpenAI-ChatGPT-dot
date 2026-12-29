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
- These settings are stored in workbook JSON with defaults for older files.
  Existing worksheet geometry and print settings are preserved. All controls
  remain offline-capable.
- Supported standard XLSX mappings include pageSetup scale, fitToWidth=1 and
  fitToHeight=0 with pageSetUpPr fitToPage=1, and ordinary centered plain
  header/footer text with escaped ampersands plus the right page counter.
  Unsupported rich/multiple-section headers and alternate first/even-page
  variants are not interpreted. Other fit modes are outside the supported subset.

The preview remains limited to 20,000 cells and 128 pages. Existing
formatting, undo, filter, and page-break behavior remains tested. Desktop
and mobile print UI parity is not claimed.
