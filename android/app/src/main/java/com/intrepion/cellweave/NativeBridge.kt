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

    external fun importXlsx(input: ByteArray): Boolean
    external fun exportXlsx(): ByteArray?
    external fun sheetCount(): Int
    external fun sheetId(index: Int): Int
    external fun activeSheet(): Int
    external fun sheetName(id: Int): ByteArray?
    external fun selectSheet(id: Int): Boolean
    external fun addSheet(name: ByteArray): Boolean
    external fun renameSheet(name: ByteArray): Boolean
    external fun deleteSheet(): Boolean
    external fun moveSheet(index: Int): Boolean
    external fun undo(): Boolean
    external fun redo(): Boolean
    external fun canUndo(): Boolean
    external fun canRedo(): Boolean
    external fun formatted(row: Int, column: Int): ByteArray?
    external fun format(row: Int, column: Int, field: Int, value: Int): Boolean
    external fun style(row: Int, column: Int, field: Int): Int
    external fun chartCount(): Int
    external fun chartSnapshot(index: Int): ByteArray?
    external fun addChart(r1: Int, c1: Int, r2: Int, c2: Int, kind: Int, title: ByteArray): Boolean
    external fun removeChart(index: Int): Boolean

    data class Worksheet(val id: Int, val name: String)
    fun worksheets(): List<Worksheet> = (0 until sheetCount()).map {
        val id = sheetId(it)
        Worksheet(id, sheetName(id)?.toString(Charsets.UTF_8) ?: "")
    }
    fun display(row: Int, column: Int): String =
        formatted(row, column)?.toString(Charsets.UTF_8) ?: ""
    fun input(row: Int, column: Int): String =
        get(row, column, true)?.toString(Charsets.UTF_8) ?: ""
    fun value(row: Int, column: Int): String =
        get(row, column, false)?.toString(Charsets.UTF_8) ?: ""
}
