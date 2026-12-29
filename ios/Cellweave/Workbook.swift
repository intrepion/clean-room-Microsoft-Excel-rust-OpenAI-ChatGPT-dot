import Foundation
import CellweaveRust

// The Rust bridge owns one workbook per thread. Restrict access to the main actor.
@MainActor
struct Workbook {
    nonisolated static let maxRows = 1_048_576
    nonisolated static let maxColumns = 16_384

    struct Cell: Equatable {
        let row: Int
        let column: Int

        init?(row: Int, column: Int) {
            guard (0..<Workbook.maxRows).contains(row),
                  (0..<Workbook.maxColumns).contains(column) else { return nil }
            self.row = row
            self.column = column
        }

        var address: String {
            var n = column + 1
            var letters = ""
            while n > 0 {
                n -= 1
                letters = String(UnicodeScalar(65 + n % 26)!) + letters
                n /= 26
            }
            return letters + String(row + 1)
        }

        init?(address: String) {
            var letters = 0
            var digits = 0
            var sawDigit = false
            for rawByte in address.utf8 {
                let byte = (97...122).contains(rawByte) ? rawByte - 32 : rawByte
                if (65...90).contains(byte), !sawDigit {
                    letters = letters * 26 + Int(byte - 64)
                    guard letters <= Workbook.maxColumns else { return nil }
                } else if (48...57).contains(byte), letters > 0 {
                    if !sawDigit && byte == 48 { return nil }
                    sawDigit = true
                    digits = digits * 10 + Int(byte - 48)
                    guard digits <= Workbook.maxRows else { return nil }
                } else { return nil }
            }
            guard sawDigit else { return nil }
            self.init(row: digits - 1, column: letters - 1)
        }
    }

    enum Format { case workbook, csv, xlsx }
    struct SheetInfo: Identifiable, Equatable {
        let id: UInt32
        let name: String
    }
    struct Chart: Decodable, Identifiable {
        struct Series: Decodable {
            let name: String
            let values: [Double?]
        }
        struct Plot: Decodable {
            let labels: [String]
            let series: [Series]
        }
        let index: Int
        let title: String
        let kind: Int
        let data: Plot?
        var id: Int { index }
    }
    var sheets: [SheetInfo] {
        (0..<cwm_sheet_count()).map { index in
            let id = cwm_sheet_id(index)
            let name = (try? output(cwm_sheet_name(id))).flatMap { String(data: $0, encoding: .utf8) } ?? ""
            return SheetInfo(id: id, name: name)
        }
    }
    var activeSheet: UInt32 { cwm_sheet_active() }
    var canUndo: Bool { cwm_can_undo() == 1 }
    var canRedo: Bool { cwm_can_redo() == 1 }

    private func check(_ status: UInt32) throws {
        guard status != 0 else { throw Failure.invalidInput }
    }
    func selectSheet(_ id: UInt32) throws { try check(cwm_sheet_select(id)) }
    func addSheet(_ name: String) throws {
        try send(Data(name.utf8)); try check(cwm_sheet_add())
    }
    func renameSheet(_ name: String) throws {
        try send(Data(name.utf8)); try check(cwm_sheet_rename())
    }
    func deleteSheet() throws { try check(cwm_sheet_delete()) }
    func moveSheet(to index: Int) throws {
        guard let index = UInt32(exactly: index) else { throw Failure.invalidInput }
        try check(cwm_sheet_move(index))
    }
    func undo() throws { try check(cwm_undo()) }
    func redo() throws { try check(cwm_redo()) }
    func format(_ cell: Cell, field: UInt32, value: UInt32) throws {
        try check(cwm_format(UInt32(cell.row), UInt32(cell.column), field, value))
    }
    func style(_ cell: Cell, field: UInt32) -> UInt32 {
        cwm_style(UInt32(cell.row), UInt32(cell.column), field)
    }
    var charts: [Chart] {
        (0..<cwm_chart_count()).compactMap { index in
            guard let data = try? output(cwm_chart_snapshot(index)) else { return nil }
            return try? JSONDecoder().decode(Chart.self, from: data)
        }
    }
    func addChart(first: Cell, last: Cell, kind: UInt32, title: String) throws {
        try send(Data(title.utf8))
        try check(cwm_chart_edit(cwm_chart_count(), UInt32(first.row), UInt32(first.column),
                                 UInt32(last.row), UInt32(last.column), kind))
    }
    func removeChart(_ index: Int) throws {
        guard let index = UInt32(exactly: index) else { throw Failure.invalidInput }
        try check(cwm_chart_remove(index))
    }
    enum Failure: LocalizedError {
        case invalidInput, exportFailed, fileTooLarge
        var errorDescription: String? {
            switch self {
            case .invalidInput: "The input could not be imported or applied."
            case .exportFailed: "The sheet could not be exported."
            case .fileTooLarge: "The input exceeds the supported workbook size."
            }
        }
    }

    func clear() { cwm_clear() }

    private func send(_ data: Data) throws {
        guard let destination = cwm_input(data.count) else { throw Failure.fileTooLarge }
        data.copyBytes(to: destination, count: data.count)
    }

    private func output(_ pointer: UnsafePointer<UInt8>?) throws -> Data {
        guard let pointer else { throw Failure.exportFailed }
        // Copy before the next output call invalidates the shared buffer.
        return Data(bytes: pointer, count: cwm_output_len())
    }

    func set(_ cell: Cell, _ input: String) throws {
        try send(Data(input.utf8))
        guard cwm_set(UInt32(cell.row), UInt32(cell.column)) == 1 else {
            throw Failure.invalidInput
        }
    }

    func get(_ cell: Cell, raw: Bool = false, formatted: Bool = false) -> String {
        let pointer = cwm_get(UInt32(cell.row), UInt32(cell.column), raw ? 1 : (formatted ? 2 : 0))
        return (try? output(pointer)).flatMap { String(data: $0, encoding: .utf8) } ?? ""
    }

    func load(_ data: Data, as format: Format) throws {
        try send(data)
        let status = switch format {
        case .workbook: cwm_workbook_import()
        case .csv: cwm_csv_import()
        case .xlsx: cwm_xlsx_import()
        }
        guard status == 1 else { throw Failure.invalidInput }
    }

    func save(as format: Format = .workbook) throws -> Data {
        let pointer = switch format {
        case .workbook: cwm_workbook_export()
        case .csv: cwm_csv_export()
        case .xlsx: cwm_xlsx_export()
        }
        return try output(pointer)
    }
}
