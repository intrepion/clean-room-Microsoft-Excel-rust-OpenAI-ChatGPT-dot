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
        print("Swift/Rust bridge smoke passed")
    }
}
