package com.intrepion.cellweave

fun main() {
    for ((s, expected) in listOf("A1" to CellAddress(0, 0), "z99" to CellAddress(98, 25), "AA1" to CellAddress(0, 26),
        " XFD1048576 " to CellAddress(1_048_575, 16_383), "A0001" to CellAddress(0, 0))) {
        check(CellAddress.parse(s) == expected)
        check(CellAddress.parse(expected.toString()) == expected)
    }
    for (s in listOf("", "A0", "XFE1", "A1048577", "=A1", "A١", "1A", "ZZZZ1", "A999999999", "A-1"))
        check(CellAddress.parse(s) == null) { "Accepted invalid address: $s" }
    val bridge = NativeBridge
    fun set(row:Int, col:Int, text:String) = check(bridge.set(row,col,text.toByteArray(Charsets.UTF_8)))
    bridge.clear()
    set(0,0,"4")
    set(0,1,"=A1*3")
    check(bridge.input(0,1) == "=A1*3")
    check(bridge.value(0,1) == "12")
    set(0,0,"7")
    check(bridge.value(0,1) == "21")
    val unicode = "Astral 🪐, 日本語\nline\u0000"
    set(1,0,unicode)
    set(1_048_575,16_383,"Distant")
    val workbook = checkNotNull(bridge.exportWorkbook())
    check(!bridge.importWorkbook("bad".toByteArray()))
    check(bridge.value(0,1) == "21")
    check(!bridge.set(-1,0,"x".toByteArray()))
    check(!bridge.set(1_048_576,0,"x".toByteArray()))
    check(!bridge.set(0,0,byteArrayOf(0xff.toByte())))
    check(!bridge.importWorkbook(ByteArray(8*1024*1024+1)))
    check(bridge.get(-1,0,false)?.isEmpty() == true)
    check(bridge.exportCsv() == null) // bounded sparse export
    bridge.clear()
    check(bridge.input(0,1).isEmpty())
    check(bridge.importWorkbook(workbook))
    check(bridge.input(1,0) == unicode)
    check(bridge.input(1_048_575,16_383) == "Distant")
    check(bridge.value(0,1) == "21")
    set(1_048_575,16_383,"")
    check(bridge.exportCsv() != null)
    check(bridge.importCsv("2,=A1*4\r\n".toByteArray()))
    check(bridge.value(0,1) == "8")
    check(bridge.exportCsv()?.toString(Charsets.UTF_8) == "2,8\r\n")
    check(!bridge.importCsv("\"malformed".toByteArray()))
    check(bridge.value(0,1) == "8")
    println("Android host JNI/address smoke: formulas, recalculation, UTF-8, sparse bounds, rollback-safe import, CSV and checkpoint pass.")
}
