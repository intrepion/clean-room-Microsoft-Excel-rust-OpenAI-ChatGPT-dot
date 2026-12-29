# Everyday spreadsheet milestone (v0.3 development target)

Issue #11. One coherent PR, tested before merge. **Do not create a new release
or tag before v1.0.** The existing v0.2 downloads remain unchanged; deploy the
web milestone through the established Pages workflow after all checks pass.

## Acceptance checklist

- [ ] Range editing: mouse/touch/keyboard selection, clipboard/cut/paste, drag
  fill, insert/delete rows and columns, column resizing, keyboard shortcuts.
  Range selection, clipboard, fill, atomic batch undo, anchored references,
  row/column insertion/deletion and formula repair are implemented on this
  branch. Same-sheet cut currently moves raw cell text but **does not yet
  retarget references to moved cells**; cross-sheet cut is not implemented.
  Cover these limitations before calling editing complete. Add desktop parity
  where practical without using private Windows/Mac hosts.
- [ ] Formatting: sparse cell formats, font/weight/size/colors/borders/alignment/
  wrapping, merged ranges, number/date/percentage/currency formats, conditional
  formatting. Include changes in the undo transaction and portable workbook.
- [ ] Formula ergonomics: relative/mixed/absolute addressing (implemented);
  comparisons and typed expressions, IF, SUMIF, COUNTIF, XLOOKUP, text/date
  functions, autocomplete. Evaluate lazily where required and track actual
  dependencies. No access to native commands, network or arbitrary code.
- [ ] Data tools: sort/filter/freeze/find-replace/validation dropdowns, retaining
  correct data/metadata on edits.
- [ ] XLSX: safe, bounded OOXML workbook input/output with shared strings, formulas,
  worksheet names, supported formats and charts, independent fixture/interop
  checks. Reject unsupported or oversized input clearly and never overwrite
  existing data on import failure. No macros/external-link fetching; never
  execute formulas outside the deterministic engine.
- [ ] Charts: editable, live column/bar/line/pie/scatter charts tied to source cells.
- [ ] Household budget and sales dashboard examples, realistic end-to-end tests.
- [ ] Regression: old v1/v2 saves reopen; predictable offline upgrade and
  offline operation, exact current CI coverage/mutation/audit/bench gates;
  visual grid usability, root + Pages browser tests, full local workspace tests.
- [ ] Exact-head CI, rebase merge, verify main deploy and live checks. No assets.

## Architecture notes

Use the shared sparse workbook for semantic edits and history rather than
duplicating formulas in JS. Formatting/width/freeze/validation/chart metadata
needs bounded portable persistence and atomic history (v3 codec with explicit
migration; consider keeping v2 output for purely v2 documents so older clients
never silently discard data). A new metadata format must be validated before
replacing the live workbook. Existing mobile v1 compatibility remains explicit,
not a claim of parity. Keep rendering virtualization and calculation cache
independent; avoid per-cell allocation proportional to the full grid. Choose
XLSX compression/XML dependencies based on WASM/native portability, license,
security, size and bounded expansion.

## Checkpoint (Dec 28, 6:22 PM PST)

Anchored/mixed formulas, atomic batch edits, rectangle copy, overlap-safe fill,
browser range selection/TSV clipboard with real keyboard test, drag fill,
structural axes and cross-sheet reference rewriting are implemented and tested
locally. Core coverage 1328/1355 lines, 373/394 branches; WASM 499/499 lines,
44/44 branches. All five existing mutation faults killed. No CI/merge claim
until the rest of the milestone is ready. Next: complete range semantics and
persistent worksheet styles/geometry; then formula/data tools, XLSX/charts, demos.
