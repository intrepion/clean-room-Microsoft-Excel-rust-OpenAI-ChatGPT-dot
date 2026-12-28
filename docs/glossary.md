# Domain glossary

- **Workbook:** portable document holding worksheets; version 1 contains one worksheet.
- **Worksheet:** sparse mapping from addresses to nonempty cell input strings.
- **Cell address:** zero-based internal row and column, rendered as A1 notation.
- **Input:** authored text, number, boolean or formula beginning with =.
- **Value:** typed result, including blank and calculation errors.
- **Range:** inclusive rectangle between two cell references.
- **Recalculation:** deterministic evaluation after edits; currently on demand.
- **Portable workbook:** native versioned JSON retaining original input and formulas.
- **CSV:** interchange text containing rows and fields; export contains calculated values, not formatting or formulas.
