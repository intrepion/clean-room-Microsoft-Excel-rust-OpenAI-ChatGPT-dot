package com.intrepion.cellweave

/** Byte arrays use standard UTF-8: JNI's modified UTF-8 is not interchangeable. */
object NativeBridge {
    init { System.loadLibrary("cellweave_jni") }

    external fun set(row: Int, column: Int, input: ByteArray): Boolean
    external fun get(row: Int, column: Int, raw: Boolean): ByteArray?
    external fun clear()
    external fun importWorkbook(input: ByteArray): Boolean
    external fun exportWorkbook(): ByteArray?
    external fun importCsv(input: ByteArray): Boolean
    external fun exportCsv(): ByteArray?

    fun input(row: Int, column: Int): String =
        get(row, column, true)?.toString(Charsets.UTF_8) ?: ""
    fun value(row: Int, column: Int): String =
        get(row, column, false)?.toString(Charsets.UTF_8) ?: ""
}
