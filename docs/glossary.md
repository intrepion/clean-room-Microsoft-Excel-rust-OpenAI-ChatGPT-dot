# Domain glossary

- **Workbook:** portable document holding worksheets; version 1 contains one worksheet; version 2 contains ordered named worksheets with stable numeric IDs.
- **Worksheet:** sparse mapping from addresses to nonempty cell input strings.
- **Cell address:** zero-based internal row and column, rendered as A1 notation.
- **Input:** authored text, number, boolean or formula beginning with =.
- **Value:** typed result, including blank and calculation errors.
- **Range:** inclusive rectangle between two cell references.
- **Recalculation:** deterministic on-demand evaluation; cached formula results are invalidated by affected dependencies, including blank cells and cells on other worksheets.
- **Portable workbook:** native versioned JSON retaining original input and formulas.
- **CSV:** single-worksheet interchange text containing rows and fields; export contains calculated values, not formatting or formulas.

- **Qualifying reference:** a sheet name before !, e.g. `Data!A1` or `'Sales data'!A1`; names with apostrophes escape them by doubling.
- **Edit history:** bounded reversible cell edits and worksheet transactions, local to the current editing session.
