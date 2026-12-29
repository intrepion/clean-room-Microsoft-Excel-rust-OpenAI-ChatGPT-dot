# Tests and quality

The first test-first slice exercises typed values, malformed input, formula parsing, arithmetic, ranges, dependency cycles, work/memory limits, deterministic generated address/arithmetic fixtures, quoted CSV, and the portable WASM ABI. Browser scenarios use the actual served WASM app for edits, recalculation, sparse navigation, import/export, local save and offline reload, and narrow viewport. They run at both root and the GitHub Pages subpath.

Per-crate Rust line and measured branch coverage use pinned nightly LLVM instrumentation (`python3 scripts/coverage.py`) and reject regressions against initial measured floors, aiming toward 100% where practical. Test files and non-Rust host code are not counted as Rust source coverage. Browser scenarios currently cover host behavior; no claim of 100% TypeScript coverage or physical screen-reader verification. Branch coverage refers to emitted LLVM branch mappings, not exhaustive path coverage.

```sh
rustup toolchain install nightly-2026-12-16 --profile minimal --component llvm-tools-preview
python3 scripts/coverage.py
python3 scripts/mutation-smoke.py
```

Mutation smoke checks arithmetic, cycles, sum, stale cache, wrong-sheet references, conditional evaluation, criteria, lookup, cut offsets, sort direction, filter inversion and validation bypass. Visual screenshot baselines, broader property/mutation suites and performance regression comparisons will grow with features; no gate is weakened silently. CI runs formatting, lint, workspace tests across Linux, Windows and macOS, security audits, browser/offline tests, coverage and mutation smoke. Main deployments require successful jobs.

### Native interchange checks

The portable codec and C bridge run independently of platform UI. The v1
fixture uses the original browser envelope, a formula dependency and a
far-away Unicode cell. Browser tests cover both local save and opened file.
The bridge covers invalid imports without document replacement, invalid
UTF-8 and addresses, CSV, formula recalculation, and export/reopen.
Codec coverage is initially guarded at 92.3% lines and 85.7% branches:
the serializer's internal failure branch and redundant maximum output
guard are defensive over bounded, valid data. The shared engine and WASM
thresholds are unchanged. Mobile bridge is guarded at 100% line and branch.

The desktop portable editor model is guarded at 98.2% line and 100% measured branch coverage (459/467 lines, 76/76 branches). GPU/window glue is opt-in and tested through the real executable smoke and offscreen rendering check, not misrepresented in the portable coverage denominator. The bundled font parser is used only with the immutable shipped OFL font; Cargo Audit reports an unmaintained advisory for its ttf-parser dependency but no vulnerability. Track upstream replacement rather than accepting arbitrary font uploads.

### Exact-tree Mac CI evidence

The ordinary Rust matrix still executes all five commands on Intel macOS for every
pull request and manual dispatch. A main-branch push may reuse that successful
same-repository PR run only when GitHub identifies the merged PR, its endpoint
tree exactly matches the pushed tree, the tracked CI workflow succeeded, and
the Mac job explicitly proved its checkout and passed each required command.
Any ineligible or unavailable evidence runs the full matrix. The verification
job is required by Pages and includes regression tests for rejected evidence.
Routine PRs defer Apple silicon macOS and iOS because hosted ARM64 runners
have repeatedly delayed development. Intel macOS, both Windows and Linux
architectures, Android, all portable checks, and Pages verification remain
required. The native candidate workflow's explicit manual `apple_arm64`
input restores Apple silicon desktop, full workspace checks and iOS simulator
and archive verification. A deferred target is not a passing target; no
Apple silicon or iOS release may be claimed verified without that evidence.

### Multi-sheet and incremental calculation

The workbook tests cover sheet identity, rename, reorder, deletion and undo,
cross-sheet references, ranges, cycles, blank dependencies, shared dependents,
cache eviction and history limits. V1 and V2 migration/serialization tests
verify that corrupt imports leave the original document intact. Browser tests
exercise offline loading, migration and user-facing worksheet controls; native
package smoke checks cross-sheet editing, history, raw-formula preservation and
reopen. The offscreen GPU smoke changes a cell on another worksheet and checks
the rendered formula-result pixels. The mutation gate also checks stale-cache
and wrong-worksheet faults. v0.12 mobile clients use full workbook v1–v7 and XLSX; Swift and JNI host tests exercise the shared bridge with true v7 chart metadata and legacy v1 migration.

### Installed PWA upgrade

The WASM filename includes its content hash. An older active worker that
caches the previous stable filename must not supply the old ABI for a
network-fresh shell. The new shell confirms its controlling worker has
cached the exact engine before reporting offline readiness. The regression
test warms an old-worker stable-path cache, opens the new shell on the same
origin, verifies migration and a v2 save/reload offline without clearing
site data. We also reproduced and verified the fix using the actual v0.1
deployed Pages artifact in a local origin mirror.


### Everyday editing and XLSX

The v3 codec tests sparse presentation, width/freeze/filter/validation,
merged ranges, conditional formatting, chart specifications, structural
reference repair and atomic undo/redo. XLSX unit tests cover all five live
chart types, style words, merge/freeze/filter/validation metadata, nested
new-function prefixes, malformed inputs and both example documents.
The browser tests download and reopen actual binary workbooks. See
[xlsx.md](xlsx.md) for supported features and interoperability checks.
The native desktop uses the same XLSX codec; file actions test confirmation,
invalid-file rollback, formatted value preservation and non-overwrite saves.

### v0.4 analytics and print verification

The expanded mutation smoke gate detects 16 intentional faults, including
multi-criteria inversion, overwrite of spill blockers, incorrect pivot sums,
and missing/manual page breaks. Existing sort/filter mutations follow the
refactored code paths. The independent spreadsheet fixture can be generated
with `cargo run --locked --release -p cellweave-xlsx --example interop_fixture -- /tmp/cellweave-interop.xlsx`
(or append `dynamic` for dynamic arrays; the exporter refuses to overwrite an
existing file). For PDF preview, the browser integration test generates a
four-page A4 landscape PDF and checks its page count. The Omarchy run also
checked PDF dimensions and calculated text with Poppler tools.

Measured local v0.4 Rust coverage: core 6068/6221 lines (97.54%) and 1697/1846
branches (91.93%); XLSX 3009/3076 lines (97.82%) and 639/690 branches (92.61%);
WASM 1914/1914 and 184/184; workbook 988/1004 and 76/82; desktop
1116/1126 and 168/168; mobile 130/130 and 12/12. All existing gates passed.

### v0.5 professional workbook verification

- Rust workspace coverage gates: core 7,113/7,304 lines and 2,034/2,222
  branches; desktop 1,227/1,237 and 182/182; WASM 2,202/2,202 and 222/222;
  workbook 1,201/1,224 and 106/118; XLSX 3,441/3,510 and 720/780; mobile
  130/130 and 12/12. All prior thresholds are unchanged.
- 21/21 deliberate mutants killed, including NPV period, group collapse,
  scale direction, numeric minimum and table header preservation.
- 52/52 local browser tests at root and 52/52 at the GitHub Pages subpath
  (including historical upgrade fixtures and new offline planner).
- Rust dependency audit: existing allowed unmaintained ttf-parser advisory
  only; npm audit: zero vulnerabilities.
- Original Harborlight XLSX opened in LibreOffice independently; calculations
  for all eight overview metrics match. No direct Excel GUI result is claimed.
- Omarchy ARM64 native smoke digest unchanged; real offscreen GL data-bar
  crop changed repeatably, five chart types and formula repaint passed.

### v0.6 workbook interchange and analysis

- Native pivot tests independently validate supported caches, literal headers,
  multiple pivots, cache record indexes, unsupported shapes and fallback
  reports. The optional UNO verifier uses only a synthetic local workbook,
  refreshes the editable DataPilot, then reimports it using the Rust codec.
- Delimited parser/dialect tests cover multiline quoting, numeric/formula
  literal preservation, bounded preview and invalid input without mutation.
  Two deterministic mutation faults (dialect selection and literal mode)
  must be killed by these tests.
- Browser tests exercise all six chart types, native pivot XLSX round-trip
  and changed source cells, view-only pivot sorting/percentage display,
  import preview/cancel/undo, and both reusable templates offline.
- Native release-mode GL offscreen rendering verifies distinct, repeatable
  pixel hashes and data-dependent redraw for all six chart types. Hosted
  candidate verification remains unchanged. No personal Mac or Windows
  hardware is required for this development milestone.
- To check a real prior deployment artifact instead of the synthetic
  service-worker regression fixture, extract the trusted old Pages artifact
  into a private directory, build the current web app at the same base,
  and run `CELLWEAVE_BASE=/clean-room-Microsoft-Excel-rust-OpenAI-ChatGPT-dot/ node tools/verify-upgrade.mjs OLD_DIST dist` from `web/`.
  This runs an isolated local server, saves a workbook in v0.5, changes the
  served artifact to v0.6 and checks the saved formulas through offline reload.

### v0.7 professional print verification

- Shared planner tests exercise percentage scaling, fit-width with hidden
  columns, bounded physical pagination, repeated title rows, manual breaks,
  axis edit/undo semantics, and rejected invalid margins/title ranges.
- Codec and WASM tests cover JSON backward defaults, strict wire decoding,
  supported XLSX page settings and title names, and unsupported variants.
- Browser tests verify page scale, fit width, plain report labels and page
  numbering, repeated titles, saved settings, XLSX round trips and physical
  PDF page count. Original fixture independently exported through Calc and
  examined with pdftotext; see [v0.7](v07-milestone.md).
- Mutation smoke includes paper scale and repeated-title capacity regressions.
- The real previous Pages artifact upgrade additionally preserves print
  area and manual row breaks, then exercises new title rows while offline.

### v0.8 analytical formulas and chart verification

- Conditional, decision, statistics, calendar and Boolean function tests cover
  numeric/error results, lazy branches, cross-sheet dependency updates,
  extreme-magnitude values and work limits. Intentional regression mutants
  exercise minima, percentile interpolation, working-day weekend handling,
  Boolean functions and separate stack baselines.
- Shared stacked geometry tests verify mixed signs, normalized large finite
  inputs, blanks and zeros, invalid dimensions, workbook and standard XLSX
  chart interchange. Browser tests verify segment positions after edits,
  and the native offscreen smoke covers all eight chart modes.
- The original service example exercises local/offline navigation and edits,
  and independently recalculates and resaves through Calc before Cellweave
  reimport/recalculation. See [v0.8](v08-milestone.md).


v0.9 adds selection summary regression tests for mixed types, overlapping ranges,
arrays, errors, overflow and bounded aggregate work; two intentional mutations
detect incorrect sum and error counts. Browser checks exercise combobox
active-descendant/focus, atomic keyboard fill and large sparse workbook offline
navigation. The real prior-artifact upgrade script also validates both stacked
chart kinds and cross-sheet recalculation from the actual v0.8 web artifact.
