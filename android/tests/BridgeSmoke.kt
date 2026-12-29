package com.intrepion.cellweave

/** Runs the actual JNI byte-array bridge against the native Rust library on a host JVM. */
fun main() {
    val book = NativeBridge
    book.clear()
    check(book.importWorkbook("""{"version":1,"cells":[["A1","12"]]}""".toByteArray()))
    val first = book.activeSheet()
    check(book.addSheet("Forecast".toByteArray()))
    val second = book.activeSheet()
    check(first != second && book.sheetCount() == 2)
    check(book.set(0, 0, "=Sheet1!A1*2".toByteArray()))
    check(book.value(0, 0) == "24")
    check(book.format(0, 0, 6, 2) && book.display(0, 0) == "$24.00")
    check(book.undo() && book.display(0, 0) == "24")
    check(book.redo() && book.display(0, 0) == "$24.00")
    check(book.set(0, 1, "Revenue".toByteArray()))
    check(book.set(1, 0, "January".toByteArray()))
    check(book.set(1, 1, "10".toByteArray()))
    check(book.addChart(0,0,1,1,11,"Forecast".toByteArray()))
    check(book.chartCount() == 1)
    check(book.chartSnapshot(0)!!.toString(Charsets.UTF_8).contains("\"kind\":11"))
    val v7 = book.exportWorkbook()!!
    check(v7.toString(Charsets.UTF_8).contains("\"version\":7"))
    book.clear()
    check(book.importWorkbook(v7))
    check(book.selectSheet(second))
    check(book.display(0, 0) == "$24.00")
    val xlsx = book.exportXlsx()!!
    check(book.importXlsx(xlsx))
    check(book.worksheets().map { it.name } == listOf("Sheet1", "Forecast"))
    check(book.selectSheet(book.worksheets()[1].id))
    check(book.display(0,0) == "$24.00")
    check(!book.importXlsx("invalid".toByteArray()))
    check(book.display(0,0) == "$24.00")
    check(!book.selectSheet(-1) && !book.set(-1,0,"test".toByteArray()))
    println("Kotlin/JNI/Rust host smoke passed: v1, v7, XLSX, sheets, formatting, history and charts")
}
