# ADR 0002: Versioned worksheets and incremental formula invalidation

Accepted for the second milestone. The shared Rust workbook owns an ordered list
of up to 32 worksheets, stable positive numeric IDs, and unique names (ASCII
case-insensitive). It preserves inputs in v2 JSON; v1 opens as Sheet1. The
browser keeps the legacy storage entry and writes the new version separately.
Existing single-sheet mobile clients reject v2 rather than discard data.

Unqualified references resolve within their originating worksheet. A qualified
reference accepts a bare identifier or a quoted sheet name with doubled
apostrophes. A range is restricted to one worksheet. Renaming rewrites qualified
references to the new name; deleting writes explicit #REF! markers so a
subsequent sheet with the same name does not resurrect references. All structural
edits are transactional and undoable; moving sheets never changes IDs.

Calculation uses the existing bounded deterministic evaluator with per-root
memoization and cycle detection across sheet IDs. A persistent root cache
records *all* cell references visited during its calculation, including blank
cells and transitive dependencies. A reverse index invalidates roots affected
by an edit. Each uncached root starts with the same independent work/depth
budget; a persistent cached intermediate cannot make an otherwise-limited
calculation succeed depending on query order. Structural changes conservatively
clear the cache because name resolution can change. Cache is bounded to 4,096
formula roots and 200,000 dependency edges; when full it is cleared, with no
change to calculation results.

Per-sheet limits remain 100,000 cells and 1 MiB input, with workbook totals of
100,000 cells and 4 MiB input; serialized JSON is capped at 8 MiB. History is
bounded to 128 entries and an estimated 12 MiB, with cell deltas and structural
snapshots. An oversized structural transaction is rejected atomically rather
than silently losing required undo. History is session-local, not serialized.
CSV import and export operate on the active worksheet, and v2 JSON preserves
all inputs. No new external calculation dependency; web now uses the existing
shared codec rather than duplicate host validation.
