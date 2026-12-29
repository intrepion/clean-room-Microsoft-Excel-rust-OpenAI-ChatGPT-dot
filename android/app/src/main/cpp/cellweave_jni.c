// Original, deliberately small bridge. Rust owns every workbook and formula.
#include <jni.h>
#include <stdbool.h>
#include <limits.h>
#include "cellweave.h"

static bool receive(JNIEnv *env, jbyteArray input) {
    if (input == NULL) return false;
    jsize len = (*env)->GetArrayLength(env, input);
    uint8_t *dst = cwm_input((size_t)len);
    if (dst == NULL) return false;
    if (len != 0) (*env)->GetByteArrayRegion(env, input, 0, len, (jbyte *)dst);
    return !(*env)->ExceptionCheck(env);
}

static jbyteArray copy(JNIEnv *env, const uint8_t *src) {
    if (src == NULL) return NULL;
    size_t len = cwm_output_len();
    if (len > INT_MAX) return NULL;
    jbyteArray output = (*env)->NewByteArray(env, (jsize)len);
    if (output != NULL && len != 0) {
        (*env)->SetByteArrayRegion(env, output, 0, (jsize)len, (const jbyte *)src);
        if ((*env)->ExceptionCheck(env)) return NULL;
    }
    return output;
}

JNIEXPORT jboolean JNICALL Java_com_intrepion_cellweave_NativeBridge_set(
    JNIEnv *env, jobject self, jint row, jint col, jbyteArray input) {
    (void)self;
    if (row < 0 || col < 0 || !receive(env, input)) return JNI_FALSE;
    return cwm_set((uint32_t)row, (uint32_t)col) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jbyteArray JNICALL Java_com_intrepion_cellweave_NativeBridge_get(
    JNIEnv *env, jobject self, jint row, jint col, jboolean raw) {
    (void)self;
    if (row < 0 || col < 0) return (*env)->NewByteArray(env, 0);
    return copy(env, cwm_get((uint32_t)row, (uint32_t)col, raw ? 1u : 0u));
}

JNIEXPORT void JNICALL Java_com_intrepion_cellweave_NativeBridge_clear(
    JNIEnv *env, jobject self) {
    (void)env;
    (void)self;
    cwm_clear();
}

JNIEXPORT jboolean JNICALL Java_com_intrepion_cellweave_NativeBridge_importWorkbook(
    JNIEnv *env, jobject self, jbyteArray input) {
    (void)self;
    return receive(env, input) && cwm_workbook_import() ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jbyteArray JNICALL Java_com_intrepion_cellweave_NativeBridge_exportWorkbook(
    JNIEnv *env, jobject self) {
    (void)self;
    return copy(env, cwm_workbook_export());
}

JNIEXPORT jboolean JNICALL Java_com_intrepion_cellweave_NativeBridge_importCsv(
    JNIEnv *env, jobject self, jbyteArray input) {
    (void)self;
    return receive(env, input) && cwm_csv_import() ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jbyteArray JNICALL Java_com_intrepion_cellweave_NativeBridge_exportCsv(
    JNIEnv *env, jobject self) {
    (void)self;
    return copy(env, cwm_csv_export());
}

#define CWM_JNI(name) Java_com_intrepion_cellweave_NativeBridge_##name
#define UINT_GETTER(name, function) \
    JNIEXPORT jint JNICALL CWM_JNI(name)(JNIEnv *env, jobject self) { \
        (void)env; (void)self; return (jint)function(); }
#define BOOL_ACTION(name, function) \
    JNIEXPORT jboolean JNICALL CWM_JNI(name)(JNIEnv *env, jobject self) { \
        (void)env; (void)self; return function() ? JNI_TRUE : JNI_FALSE; }
#define INPUT_ACTION(name, function) \
    JNIEXPORT jboolean JNICALL CWM_JNI(name)(JNIEnv *env, jobject self, jbyteArray input) { \
        (void)self; return receive(env,input) && function() ? JNI_TRUE : JNI_FALSE; }
#define OUTPUT_ACTION(name, function) \
    JNIEXPORT jbyteArray JNICALL CWM_JNI(name)(JNIEnv *env, jobject self) { \
        (void)self; return copy(env,function()); }

UINT_GETTER(sheetCount, cwm_sheet_count)
UINT_GETTER(activeSheet, cwm_sheet_active)
UINT_GETTER(chartCount, cwm_chart_count)
BOOL_ACTION(deleteSheet, cwm_sheet_delete)
BOOL_ACTION(undo, cwm_undo)
BOOL_ACTION(redo, cwm_redo)
BOOL_ACTION(canUndo, cwm_can_undo)
BOOL_ACTION(canRedo, cwm_can_redo)
INPUT_ACTION(addSheet, cwm_sheet_add)
INPUT_ACTION(renameSheet, cwm_sheet_rename)
INPUT_ACTION(importXlsx, cwm_xlsx_import)
OUTPUT_ACTION(exportXlsx, cwm_xlsx_export)

JNIEXPORT jint JNICALL CWM_JNI(sheetId)(JNIEnv *env, jobject self, jint index) {
    (void)env; (void)self;
    return index >= 0 ? (jint)cwm_sheet_id((uint32_t)index) : 0;
}
JNIEXPORT jbyteArray JNICALL CWM_JNI(sheetName)(JNIEnv *env, jobject self, jint id) {
    (void)self; return copy(env,cwm_sheet_name((uint32_t)id));
}
JNIEXPORT jboolean JNICALL CWM_JNI(selectSheet)(JNIEnv *env, jobject self, jint id) {
    (void)env; (void)self; return cwm_sheet_select((uint32_t)id) ? JNI_TRUE : JNI_FALSE;
}
JNIEXPORT jboolean JNICALL CWM_JNI(moveSheet)(JNIEnv *env, jobject self, jint index) {
    (void)env; (void)self;
    return index >= 0 && cwm_sheet_move((uint32_t)index) ? JNI_TRUE : JNI_FALSE;
}
JNIEXPORT jbyteArray JNICALL CWM_JNI(formatted)(JNIEnv *env, jobject self, jint row, jint col) {
    (void)self;
    if (row < 0 || col < 0) return (*env)->NewByteArray(env,0);
    return copy(env,cwm_get((uint32_t)row,(uint32_t)col,2));
}
JNIEXPORT jboolean JNICALL CWM_JNI(format)(JNIEnv *env, jobject self, jint row, jint col, jint field, jint value) {
    (void)env; (void)self;
    return row >= 0 && col >= 0 && field >= 0 && value >= 0 &&
        cwm_format((uint32_t)row,(uint32_t)col,(uint32_t)field,(uint32_t)value) ? JNI_TRUE : JNI_FALSE;
}
JNIEXPORT jint JNICALL CWM_JNI(style)(JNIEnv *env, jobject self, jint row, jint col, jint field) {
    (void)env; (void)self;
    if (row < 0 || col < 0 || field < 0) return 0;
    return (jint)cwm_style((uint32_t)row,(uint32_t)col,(uint32_t)field);
}
JNIEXPORT jboolean JNICALL CWM_JNI(addChart)(JNIEnv *env, jobject self, jint r1, jint c1, jint r2, jint c2, jint kind, jbyteArray title) {
    (void)self;
    return r1 >= 0 && c1 >= 0 && r2 >= 0 && c2 >= 0 && kind >= 0 && receive(env,title) &&
        cwm_chart_edit(cwm_chart_count(),(uint32_t)r1,(uint32_t)c1,(uint32_t)r2,(uint32_t)c2,(uint32_t)kind) ? JNI_TRUE : JNI_FALSE;
}
JNIEXPORT jboolean JNICALL CWM_JNI(removeChart)(JNIEnv *env, jobject self, jint index) {
    (void)env; (void)self;
    return index >= 0 && cwm_chart_remove((uint32_t)index) ? JNI_TRUE : JNI_FALSE;
}
JNIEXPORT jbyteArray JNICALL CWM_JNI(chartSnapshot)(JNIEnv *env, jobject self, jint index) {
    (void)self;
    if (index < 0) return NULL;
    return copy(env,cwm_chart_snapshot((uint32_t)index));
}
