import Foundation

@main
struct BridgeSmoke {
    @MainActor
    static func main() throws {
        let book = Workbook()
        book.clear()
        let a = Workbook.Cell(address: "A1")!
        let b = Workbook.Cell(address: "b1")!
        try book.set(a, "7")
        try book.set(b, "=A1*3")
        assert(book.get(b) == "21")
        assert(book.get(b, raw: true) == "=A1*3")
        let snapshot = try book.save()
        let csv = try book.save(as: .csv)
        assert(String(decoding: csv, as: UTF8.self) == "7,21\r\n")
        book.clear()
        try book.load(snapshot, as: .workbook)
        assert(book.get(b) == "21")
        do {
            try book.load(Data("invalid".utf8), as: .workbook)
            fatalError("Invalid workbook accepted")
        } catch Workbook.Failure.invalidInput {}
        assert(book.get(b) == "21")
        try book.load(Data("2,=A1*4\r\n".utf8), as: .csv)
        assert(book.get(b) == "8")
        assert(Workbook.Cell(address: "XFD1048576")?.address == "XFD1048576")
        for address in ["XFE1", "A1048577", "A0", "1A", "A01", "ABC", "ß1", "", "ZZZZZZZZ9999999999999"] {
            assert(Workbook.Cell(address: address) == nil)
        }
        assert(Workbook.Cell(row: -1, column: 0) == nil)
        let legacy = Data(#"{"version":1,"cells":[["A1","10"]]}"#.utf8)
        try book.load(legacy, as: .workbook)
        let first = book.activeSheet
        try book.addSheet("Forecast")
        let second = book.activeSheet
        assert(first != second && book.sheets.count == 2)
        try book.set(a, "=Sheet1!A1*2")
        try book.format(a, field: 6, value: 2)
        assert(book.get(a, formatted: true) == "$20.00")
        try book.undo()
        assert(book.get(a, formatted: true) == "20")
        try book.redo()
        try book.set(b, "Revenue")
        try book.set(Workbook.Cell(address: "A2")!, "January")
        try book.set(Workbook.Cell(address: "B2")!, "10")
        try book.addChart(first: a, last: Workbook.Cell(address: "B2")!, kind: 11, title: "Forecast")
        assert(book.charts.first?.kind == 11)
        let v7 = try book.save()
        assert(String(decoding: v7, as: UTF8.self).contains(#""version":7"#))
        book.clear()
        try book.load(v7, as: .workbook)
        try book.selectSheet(second)
        assert(book.get(a, formatted: true) == "$20.00")
        assert(book.charts.first?.data?.series.first?.values == [10])
        let xlsx = try book.save(as: .xlsx)
        try book.load(xlsx, as: .xlsx)
        assert(book.sheets.count == 2)
        let forecast = book.sheets.first { $0.name == "Forecast" }!
        try book.selectSheet(forecast.id)
        assert(book.get(a, formatted: true) == "$20.00")
        print("Swift/Rust bridge smoke passed: v1, v7, XLSX, worksheets, history, formatting and chart data")
    }
}
