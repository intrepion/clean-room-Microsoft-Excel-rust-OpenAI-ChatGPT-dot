# v0.5: professional workbook editing

## Formula fidelity

The shared Rust engine now supports the following functions in every client that
uses the shared engine. The web editor provides function completion and
argument hints, including dotted names such as `STDEV.S`.

| Family | Functions |
|---|---|
| Math | ABS, INT, ROUND, ROUNDUP, ROUNDDOWN, MOD, POWER, SQRT |
| Statistics | MEDIAN, STDEV.S/STDEV, STDEV.P/STDEVP, VAR.S/VAR, VAR.P/VARP, COUNTA, COUNTBLANK, SUMPRODUCT |
| Logic and errors | AND, OR, NOT, IFERROR, IFNA, NA |
| Text | SUBSTITUTE, FIND, SEARCH, TEXTJOIN |
| Calendar | EDATE, EOMONTH, WEEKDAY |
| Finance | PMT, PV, FV, NPV |
| Lookup | VLOOKUP, HLOOKUP |

Formulas use IEEE-754 binary floating-point numbers rather than arbitrary
precision decimals. Statistics use centered variance accumulation and bounded
range arguments. Numeric-only statistics ignore text and logical values;
SUMPRODUCT treats nonnumeric entries as zero. This is a supported subset,
not complete Excel implicit-coercion compatibility. Scalar range/array inputs
are bounded by the existing shared evaluation and spill budgets.

Error fallbacks evaluate lazily; resource-limit and cyclic-reference errors
cannot be hidden by IFERROR. SEARCH supports single-character and multi-character
wildcards, plus tilde escapes, within the same work budget; FIND is literal and
case-sensitive. Character positions are Unicode scalar positions (not UTF-16
code units). VLOOKUP/HLOOKUP support exact and next-smaller matches using the
existing ASCII-case-insensitive comparison; wildcard lookups and locale-specific
collation are not implemented. Approximate lookup selects the largest eligible
key and last equal key. Calendar calculations follow the existing 1900 serial
system, including the historical fictional leap day. No volatile clock functions
are introduced; this maintains deterministic offline recalculation.

Newer XLSX function names use the published [MS-XLSX future-function convention](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/5d1b6d44-6fc1-4ecd-8fef-0b27406cc2bf).
Formula text and results are verified by a round-trip regression (including
quoted text and nested functions). This is not a claim that every Excel function
or coercion case is supported.
