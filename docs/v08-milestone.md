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

## Stacked column and bar charts

Two new chart modes (kinds 6 and 7) require two or more numeric series
with a shared category column. Positive and negative values are stacked
separately around zero; missing values create no segment, and zero-height
values are not drawn as artificial bars. The shared Rust planner computes
normalized segment boundaries and axis extent without summing raw values
that could overflow. Browser and native raw-wgpu rendering consume those
same boundaries; SVG tooltips and the accessible data table show the original
series data. The browser uses scientific scale notation for ticks whose
absolute value is outside the finite number range.

Workbook JSON preserves both modes. XLSX import/export maps the standard
barChart grouping=stacked with overlap=100, distinguishing ordinary clustered
charts. Percentage-stacked charts and unsupported grouping are rejected
rather than silently rendered as clustered. Imported stacked charts with
fewer than two series are outside the supported subset.

## Service performance example

File → Templates → Use service analysis example loads a fresh original
fictional three-worksheet dashboard. Change the region to recalculate the
average/min/max hours and service assessment; edit ticket hours and see
stacked charts update. The report includes percentile, quartile, correlation,
working-day and review-date calculations, synthetic holidays, and closed/open
and above/below-target stacked columns/bars. It works offline and is covered
by browser and XLSX round-trip tests. Regenerate with
`python3 scripts/generate-service-analysis.py`.
