#ifndef CELLWEAVE_H
#define CELLWEAVE_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
/* All calls on the same UI thread; copy outputs before the next output call.
   cwm_input reserves exactly len bytes; copy UTF-8 or binary XLSX before calling set/import. */
uint8_t *cwm_input(size_t len);
uint32_t cwm_set(uint32_t row, uint32_t col);
const uint8_t *cwm_get(uint32_t row, uint32_t col, uint32_t raw);
size_t cwm_output_len(void);
void cwm_clear(void);
uint32_t cwm_workbook_import(void);
const uint8_t *cwm_workbook_export(void);
uint32_t cwm_csv_import(void); /* replace active worksheet only */
uint32_t cwm_xlsx_import(void);
const uint8_t *cwm_xlsx_export(void);
uint32_t cwm_sheet_count(void);
uint32_t cwm_sheet_id(uint32_t index);
uint32_t cwm_sheet_active(void);
const uint8_t *cwm_sheet_name(uint32_t id);
uint32_t cwm_sheet_select(uint32_t id);
uint32_t cwm_sheet_add(void);
uint32_t cwm_sheet_rename(void);
uint32_t cwm_sheet_delete(void);
uint32_t cwm_sheet_move(uint32_t index);
uint32_t cwm_undo(void);
uint32_t cwm_redo(void);
uint32_t cwm_can_undo(void);
uint32_t cwm_can_redo(void);
uint32_t cwm_format(uint32_t row, uint32_t col, uint32_t field, uint32_t value);
uint32_t cwm_style(uint32_t row, uint32_t col, uint32_t field);
uint32_t cwm_chart_count(void);
uint32_t cwm_chart_edit(uint32_t index, uint32_t r1, uint32_t c1, uint32_t r2, uint32_t c2, uint32_t kind);
uint32_t cwm_chart_remove(uint32_t index);
const uint8_t *cwm_chart_snapshot(uint32_t index);
const uint8_t *cwm_csv_export(void);
#ifdef __cplusplus
}
#endif
#endif
