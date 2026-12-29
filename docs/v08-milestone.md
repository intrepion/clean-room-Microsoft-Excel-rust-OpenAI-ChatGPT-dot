# v0.8: expanded analytical formulas and charts

Original clean-room implementation from publicly documented spreadsheet behavior,
using the same deterministic, resource-bounded Rust engine. No new runtime
dependencies or public downloadable release.

## Formula additions

- AVERAGEIF, AVERAGEIFS, MINIFS and MAXIFS extend the existing SUM/COUNT
  conditional workflows. Corresponding range shapes must match; numeric
  calculations omit text and blanks and preserve the existing numeric/text
  criteria comparisons (not arbitrary Excel wildcard behavior). No numeric
  average yields #DIV/0!; empty extrema yield zero. All qualifying references
  participate in incremental recalculation.
- IFS, SWITCH and CHOOSE evaluate the selected result only, following the
  shared engine's numeric truth and case-insensitive comparisons. No matching
  IFS/SWITCH without a fallback yields #N/A. CHOOSE truncates the index and
  validates its bounds.
- PERCENTILE.INC and QUARTILE.INC (including legacy PERCENTILE and QUARTILE)
  interpolate sorted numeric data. CORREL uses matched numeric pairs and
  normalizes the two variables before covariance, so large finite units do
  not by themselves cause an overflow. It rejects unequal element counts
  and degenerate variance; empty/text/boolean pairs are not observations.
- NETWORKDAYS and WORKDAY use the existing deterministic 1900-system serial
  date convention, Monday–Friday working week and a deduplicated optional
  numeric holiday range. NETWORKDAYS includes both ends and counts reversed
  intervals negatively. WORKDAY truncates the signed offset. Walks honor the
  formula work budget rather than traversing arbitrarily large spans. Invalid
  serials are rejected; localized date text and custom weekends are outside
  this subset.
- Browser autocomplete and argument hints cover these functions; supported
  OOXML future-function prefixes are mapped on import/export. No claim of full
  Excel semantics for arbitrary formulas or third-party files.

Public behavior references: Microsoft Support's
[AVERAGEIF](https://support.microsoft.com/en-us/excel/functions/averageif-function),
[AVERAGEIFS](https://support.microsoft.com/en-us/excel/functions/averageifs-function),
[MINIFS](https://support.microsoft.com/en-us/excel/functions/minifs-function),
[MAXIFS](https://support.microsoft.com/en-us/excel/functions/maxifs-function),
[IFS](https://support.microsoft.com/en-us/excel/functions/ifs-function),
[SWITCH](https://support.microsoft.com/en-us/excel/functions/switch-function),
[CHOOSE](https://support.microsoft.com/en-us/excel/functions/choose-function),
[PERCENTILE.INC](https://support.microsoft.com/en-us/excel/functions/percentile-inc-function),
[QUARTILE.INC](https://support.microsoft.com/en-us/excel/functions/quartile-inc-function),
[CORREL](https://support.microsoft.com/en-us/excel/functions/correl-function),
[NETWORKDAYS](https://support.microsoft.com/en-us/excel/functions/networkdays-function)
and [WORKDAY](https://support.microsoft.com/en-us/excel/functions/workday-function).
