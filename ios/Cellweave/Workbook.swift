import Foundation
import CellweaveRust

// The Rust bridge owns one sheet per thread. Restrict access to the main actor.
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

    enum Format { case workbook, csv }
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

    func get(_ cell: Cell, raw: Bool = false) -> String {
        let pointer = cwm_get(UInt32(cell.row), UInt32(cell.column), raw ? 1 : 0)
        return (try? output(pointer)).flatMap { String(data: $0, encoding: .utf8) } ?? ""
    }

    func load(_ data: Data, as format: Format) throws {
        try send(data)
        let status = format == .workbook ? cwm_workbook_import() : cwm_csv_import()
        guard status == 1 else { throw Failure.invalidInput }
    }

    func save(as format: Format = .workbook) throws -> Data {
        try output(format == .workbook ? cwm_workbook_export() : cwm_csv_export())
    }
}
