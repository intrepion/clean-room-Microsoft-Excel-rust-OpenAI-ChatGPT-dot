import SwiftUI
import UniformTypeIdentifiers

@main
struct CellweaveApp: App {
    var body: some Scene {
        // One editor/window: the bridge holds one workbook on the main thread.
        WindowGroup {
            EditorView()
        }
    }
}

struct SheetFile: FileDocument {
    static let readableContentTypes: [UTType] = [.json, .commaSeparatedText]
    var data: Data
    init(data: Data) { self.data = data }
    init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents else {
            throw CocoaError(.fileReadCorruptFile)
        }
        self.data = data
    }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

@MainActor
struct EditorView: View {
    private let book = Workbook()
    private let rows = 16
    private let columns = 8
    @State private var selected = Workbook.Cell(row: 0, column: 0)!
    @State private var top = 0
    @State private var left = 0
    @State private var address = "A1"
    @State private var draft = ""
    @State private var values: [String] = []
    @State private var loaded = false
    @State private var status = "Ready"
    @State private var importing = false
    @State private var importFormat = Workbook.Format.workbook
    @State private var exporting = false
    @State private var exportFile = SheetFile(data: Data())
    @State private var exportType = UTType.json
    @State private var newConfirmation = false
    @FocusState private var editing: Bool

    private func path() throws -> URL {
        let directory = try FileManager.default.url(
            for: .applicationSupportDirectory, in: .userDomainMask,
            appropriateFor: nil, create: true).appendingPathComponent("Cellweave", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let filename = ProcessInfo.processInfo.arguments.contains("--ui-test") ? "ui-test.cellweave.json" : "current.cellweave.json"
        return directory.appendingPathComponent(filename)
    }

    private func persist() throws {
        try book.save().write(to: path(), options: .atomic)
    }

    private func refresh() {
        values = (0..<rows).flatMap { row in
            (0..<columns).map { column in
                book.get(Workbook.Cell(row: top + row, column: left + column)!)
            }
        }
    }

    private func syncSelection() {
        address = selected.address
        draft = book.get(selected, raw: true)
        refresh()
    }

    private func start() {
        guard !loaded else { return }
        loaded = true
        do {
            let existing = try path()
            if ProcessInfo.processInfo.arguments.contains("--reset-ui-test"), ProcessInfo.processInfo.arguments.contains("--ui-test") {
                book.clear()
                try persist()
            } else if FileManager.default.fileExists(atPath: existing.path) {
                try book.load(readFile(existing), as: .workbook)
                status = "Restored local workbook"
            } else {
                book.clear()
            }
        } catch {
            // Do not replace a corrupt local file automatically.
            status = "Local workbook could not be restored: \(error.localizedDescription)"
        }
        syncSelection()
    }

    @discardableResult
    private func apply() -> Bool {
        guard draft != book.get(selected, raw: true) else { return true }
        do {
            try book.set(selected, draft)
            refresh()
            do {
                try persist()
                status = "\(selected.address) saved"
            } catch {
                status = "Edited in memory; local save failed: \(error.localizedDescription)"
            }
            return true
        } catch {
            status = error.localizedDescription
            return false
        }
    }

    private func select(_ cell: Workbook.Cell) {
        guard apply() else { return }
        selected = cell
        if cell.row < top || cell.row >= top + rows {
            top = min(cell.row, Workbook.maxRows - rows)
        }
        if cell.column < left || cell.column >= left + columns {
            left = min(cell.column, Workbook.maxColumns - columns)
        }
        syncSelection()
    }

    private func go() {
        guard let cell = Workbook.Cell(address: address.trimmingCharacters(in: .whitespaces)) else {
            status = "Enter a cell address from A1 through XFD1048576."
            return
        }
        select(cell)
    }

    private func page(_ rowDelta: Int, _ columnDelta: Int) {
        let row = min(max(top + rowDelta, 0), Workbook.maxRows - rows)
        let column = min(max(left + columnDelta, 0), Workbook.maxColumns - columns)
        select(Workbook.Cell(row: row, column: column)!)
        top = row
        left = column
        refresh()
    }

    private func readFile(_ url: URL) throws -> Data {
        let limit = 8 * 1024 * 1024
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        let data = try handle.read(upToCount: limit + 1) ?? Data()
        guard data.count <= limit else { throw Workbook.Failure.fileTooLarge }
        return data
    }

    private func open(_ result: Result<URL, any Error>) {
        do {
            let file = try result.get()
            let scoped = file.startAccessingSecurityScopedResource()
            defer { if scoped { file.stopAccessingSecurityScopedResource() } }
            try book.load(readFile(file), as: importFormat)
            selected = Workbook.Cell(row: 0, column: 0)!
            top = 0
            left = 0
            syncSelection()
            do {
                try persist()
                status = "Workbook imported and saved"
            } catch { status = "Imported in memory; local save failed: \(error.localizedDescription)" }
        } catch { status = error.localizedDescription }
    }

    private func chooseImport(_ format: Workbook.Format) {
        guard apply() else { return }
        importFormat = format
        importing = true
    }

    private func export(_ format: Workbook.Format) {
        guard apply() else { return }
        do {
            exportFile = SheetFile(data: try book.save(as: format))
            exportType = format == .workbook ? .json : .commaSeparatedText
            exporting = true
        } catch { status = error.localizedDescription }
    }

    private var grid: some View {
        ScrollView([.horizontal, .vertical]) {
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 1) {
                    Text("#").frame(width: 60, height: 44)
                    ForEach(0..<columns, id: \.self) { column in
                        Text(String(Workbook.Cell(row: 0, column: left + column)!.address.dropLast()))
                            .frame(width: 128, height: 44)
                    }
                }
                .font(.subheadline.weight(.semibold))
                ForEach(0..<rows, id: \.self) { row in
                    HStack(spacing: 1) {
                        Text(String(top + row + 1))
                            .font(.subheadline)
                            .frame(width: 60, height: 44)
                        ForEach(0..<columns, id: \.self) { column in
                            let cell = Workbook.Cell(row: top + row, column: left + column)!
                            let index = row * columns + column
                            let value = values.indices.contains(index) ? values[index] : ""
                            Button {
                                select(cell)
                            } label: {
                                Text(value.isEmpty ? " " : value)
                                    .lineLimit(1)
                                    .frame(width: 116, height: 44, alignment: .leading)
                                    .padding(.horizontal, 6)
                                    .background(selected == cell ? Color.accentColor.opacity(0.20) : Color.secondary.opacity(0.08))
                                    .overlay {
                                        Rectangle().stroke(selected == cell ? Color.accentColor : Color.secondary.opacity(0.3), lineWidth: selected == cell ? 2 : 1)
                                    }
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(cell.address)
                            .accessibilityValue(value.isEmpty ? "Empty" : value)
                            .accessibilityAddTraits(selected == cell ? .isSelected : [])
                            .accessibilityIdentifier("cell-\(cell.address)")
                        }
                    }
                }
            }
        }
        .accessibilityIdentifier("worksheet")
    }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    TextField("Cell address", text: $address)
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()
                        .textFieldStyle(.roundedBorder)
                        .frame(maxWidth: 160)
                        .accessibilityIdentifier("address")
                        .onSubmit { go() }
                    Button("Go") { go() }
                    Spacer()
                    Text(selected.address).font(.headline)
                }
                HStack {
                    TextField("Value or formula", text: $draft)
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .focused($editing)
                        .accessibilityIdentifier("formula")
                        .onSubmit { _ = apply() }
                    Button("Apply") { apply(); editing = false }
                        .buttonStyle(.borderedProminent)
                }
                HStack {
                    Button { page(-rows, 0) } label: { Image(systemName: "arrow.up") }
                        .accessibilityLabel("Previous rows")
                    Button { page(rows, 0) } label: { Image(systemName: "arrow.down") }
                        .accessibilityLabel("Next rows")
                    Button { page(0, -columns) } label: { Image(systemName: "arrow.left") }
                        .accessibilityLabel("Previous columns")
                    Button { page(0, columns) } label: { Image(systemName: "arrow.right") }
                        .accessibilityLabel("Next columns")
                    Spacer()
                    Text("Rows \(top + 1)–\(top + rows)").font(.caption)
                }
                .buttonStyle(.bordered)
                grid
                Text(status)
                    .font(.footnote)
                    .accessibilityIdentifier("status")
            }
            .padding()
            .navigationTitle("Cellweave")
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    Menu("Workbook") {
                        Button("New workbook", role: .destructive) { newConfirmation = true }
                        Button("Open workbook") { chooseImport(.workbook) }
                        Button("Import CSV") { chooseImport(.csv) }
                        Button("Export workbook") { export(.workbook) }
                        Button("Export CSV (values)") { export(.csv) }
                    }
                }
            }
            .confirmationDialog("Replace the current workbook?", isPresented: $newConfirmation, titleVisibility: .visible) {
                Button("New blank workbook", role: .destructive) {
                    book.clear()
                    selected = Workbook.Cell(row: 0, column: 0)!
                    top = 0
                    left = 0
                    syncSelection()
                    do { try persist(); status = "New workbook saved" }
                    catch { status = error.localizedDescription }
                }
            }
            .fileImporter(isPresented: $importing, allowedContentTypes: importFormat == .workbook ? [.json] : [.commaSeparatedText, .plainText], onCompletion: open)
            .fileExporter(isPresented: $exporting, document: exportFile, contentType: exportType, defaultFilename: exportType == .json ? "Workbook.cellweave" : "Worksheet") { result in
                switch result {
                case .success: status = "Export completed"
                case .failure(let error): status = error.localizedDescription
                }
            }
            .onAppear { start() }
        }
    }
}
