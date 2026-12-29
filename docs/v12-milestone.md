# v0.12: native spreadsheet editing

Development milestone, not a downloadable release. The offline-first browser,
desktop and mobile hosts now use the same bounded workbook engine and v1–v7
JSON/XLSX codecs. Mobile preserves the full workbook, including advanced
analysis metadata even when the UI does not expose its creation controls.

- iOS and Android: bounded 24×12 panes, worksheet tabs and sheet management,
  cross-sheet formulas, live recalculation, undo/redo, number formats, bold
  and fill, native chart data previews, chart creation/deletion and portable
  files. CSV replaces the current sheet; JSON and XLSX replace the whole
  workbook. Invalid imports preserve the prior workbook. JSON is lossless;
  XLSX follows the known interchange limitations.
- Desktop: raw-wgpu formatting ribbon and clickable worksheet-tool dialog
  presets, text-only platform clipboard plus rich in-app range snapshots,
  atomic external TSV paste, explicit rich paste for internal cut/move (text equality is never treated as ownership), and AccessKit semantics. Accessible cells use
  stable logical addresses and update only when an accessibility client is
  active. Selection, values, formula edits, toolbar and dialog actions are
  exposed. No claim of physical screen-reader certification.
- No UI toolkit added. Clipboard and accessibility adapters are native-only
  optional dependencies; neither enters the portable core, WASM or mobile.
  AccessKit's platform transport has a measurable dependency/size cost, justified
  by actual platform accessibility rather than an invented visual-only tree.
- Apple silicon desktop and iOS simulator/archive checks remain explicitly
  deferred from routine CI. Swift/Rust host smoke exercises real legacy v1,
  v7 and XLSX import/export, worksheet selection, formatting and history.
  The existing Intel Mac candidate also typechecks SwiftUI against its installed iOS SDK without starting a simulator. This is compile/host bridge evidence only. Android native UI uses hosted emulator
  verification; no physical phone or iOS UI success is implied.
- Advanced chart styles are faithfully retained in the portable workbook;
  mobile previews expose a bounded calculated series display, not every
  desktop/web chart's exact rendering. Arbitrary macros, cloud collaboration
  and external data connections remain outside this milestone.

## AccessKit and system clipboard trade-off

On Omarchy ARM64, the v0.11 stripped release executable was 8,395,192 bytes;
initial v0.12 native release with clipboard and accessibility was 11,346,240
bytes (+35.2%). The resolved native notice inventory grows from 133 to 202
packages (+69), largely Linux accessibility transport. These are native-only:
the portable core and web dependencies remain unchanged. Text-only clipboard
features avoid pulling in image codecs. Cargo Audit required updating zbus
from 5.19.0 to 5.19.1, then newly published Dec 29 advisories required
zbus 5.19.2 and zvariant 5.15.2. The updated audit reports no vulnerabilities.
The existing ttf-parser and three transitive unmaintained-package advisories
(zbus_names, zvariant, zvariant_derive) remain warnings with no fixed versions;
track upstream replacement. No audit exception was added. Upstream AccessKit
license notices omitted from crate archives are pinned and bundled.
