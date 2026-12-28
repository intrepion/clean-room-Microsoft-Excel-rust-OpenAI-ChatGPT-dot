#ifndef CELLWEAVE_H
#define CELLWEAVE_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
/* All calls on the same UI thread; copy outputs before the next output call.
   cwm_input reserves exactly len bytes; copy UTF-8 before calling set/import. */
uint8_t *cwm_input(size_t len);
uint32_t cwm_set(uint32_t row, uint32_t col);
const uint8_t *cwm_get(uint32_t row, uint32_t col, uint32_t raw);
size_t cwm_output_len(void);
void cwm_clear(void);
uint32_t cwm_workbook_import(void);
const uint8_t *cwm_workbook_export(void);
uint32_t cwm_csv_import(void);
const uint8_t *cwm_csv_export(void);
#ifdef __cplusplus
}
#endif
#endif
