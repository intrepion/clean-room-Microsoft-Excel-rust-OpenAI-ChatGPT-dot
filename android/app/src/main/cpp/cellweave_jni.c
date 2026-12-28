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
