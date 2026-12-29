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

private let xlsxType = UTType(filenameExtension: "xlsx") ?? .data

struct SheetFile: FileDocument {
    static let readableContentTypes: [UTType] = [.json, .commaSeparatedText, xlsxType]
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
    private let rows = 24
    private let columns = 12
    private let cellWidth: CGFloat = 96
    private let cellHeight: CGFloat = 36
    @State private var selected = Workbook.Cell(row: 0, column: 0)!
    @State private var top = 0
    @State private var left = 0
    @State private var address = "A1"
    @State private var draft = ""
    @State private var values: [String] = []
    @State private var styles: [[UInt32]] = []
    @State private var worksheets: [Workbook.SheetInfo] = []
    @State private var activeSheet: UInt32 = 1
    @State private var canUndo = false
    @State private var canRedo = false
    @State private var sheetName = ""
    @State private var renaming = false
    @State private var naming = false
    @State private var deleting = false
    @State private var chartsOpen = false
    @State private var chartEnd = "B3"
    @State private var chartTitle = "Chart"
    @State private var chartKind: UInt32 = 0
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
                book.get(Workbook.Cell(row: top + row, column: left + column)!, formatted: true)
            }
        }
        styles = (0..<rows).flatMap { row in
            (0..<columns).map { column in
                let cell = Workbook.Cell(row: top + row, column: left + column)!
                return [book.style(cell, field: 0), book.style(cell, field: 3), book.style(cell, field: 4)]
            }
        }
        worksheets = book.sheets
        activeSheet = book.activeSheet
        canUndo = book.canUndo
        canRedo = book.canRedo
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
            exportType = switch format {
            case .workbook: .json
            case .csv: .commaSeparatedText
            case .xlsx: xlsxType
            }
            exporting = true
        } catch { status = error.localizedDescription }
    }

    private func change(_ message: String, _ edit: () throws -> Void) {
        guard apply() else { return }
        do {
            let previous = book.activeSheet
            try edit()
            if previous != book.activeSheet {
                selected = Workbook.Cell(row: 0, column: 0)!
                top = 0
                left = 0
            }
            syncSelection()
            try persist()
            status = message
        } catch {
            syncSelection()
            status = error.localizedDescription
        }
    }

    private func switchSheet(_ id: UInt32) {
        guard apply(), id != book.activeSheet else { return }
        do {
            try book.selectSheet(id)
            selected = Workbook.Cell(row: 0, column: 0)!
            top = 0
            left = 0
            syncSelection()
            status = "Worksheet selected"
        } catch { status = error.localizedDescription }
    }

    private func nameSheet(rename: Bool) {
        renaming = rename
        sheetName = rename ? worksheets.first { $0.id == activeSheet }?.name ?? "" : ""
        naming = true
    }

    private func color(_ rgb: UInt32) -> Color {
        Color(red: Double((rgb >> 16) & 255) / 255,
              green: Double((rgb >> 8) & 255) / 255,
              blue: Double(rgb & 255) / 255)
    }

    private var sheetStrip: some View {
        HStack(spacing: 5) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(worksheets) { sheet in
                        Button(sheet.name) { switchSheet(sheet.id) }
                            .font(.subheadline.weight(sheet.id == activeSheet ? .bold : .regular))
                            .padding(.horizontal, 8)
                            .frame(minHeight: 44)
                            .background(sheet.id == activeSheet ? Color.accentColor.opacity(0.2) : Color.secondary.opacity(0.08))
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                            .accessibilityAddTraits(sheet.id == activeSheet ? .isSelected : [])
                            .accessibilityIdentifier("sheet-\(sheet.name)")
                    }
                }
            }
            Button { nameSheet(rename: false) } label: { Image(systemName: "plus.circle") }
                .accessibilityLabel("Add worksheet")
                .frame(minWidth: 44, minHeight: 44)
            Menu {
                Button("Rename worksheet") { nameSheet(rename: true) }
                Button("Move left") {
                    if let index = worksheets.firstIndex(where: { $0.id == activeSheet }), index > 0 {
                        change("Worksheet moved") { try book.moveSheet(to: index - 1) }
                    }
                }
                Button("Move right") {
                    if let index = worksheets.firstIndex(where: { $0.id == activeSheet }), index + 1 < worksheets.count {
                        change("Worksheet moved") { try book.moveSheet(to: index + 1) }
                    }
                }
                Button("Delete worksheet", role: .destructive) { deleting = true }.disabled(worksheets.count <= 1)
            } label: {
                Image(systemName: "ellipsis.circle").frame(minWidth: 44, minHeight: 44)
            }.accessibilityLabel("Worksheet options")
        }
    }

    private var formatStrip: some View {
        HStack(spacing: 8) {
            Button { change("Undid edit") { try book.undo() } } label: { Image(systemName: "arrow.uturn.backward") }
                .disabled(!canUndo).accessibilityLabel("Undo")
            Button { change("Redid edit") { try book.redo() } } label: { Image(systemName: "arrow.uturn.forward") }
                .disabled(!canRedo).accessibilityLabel("Redo")
            Button {
                let flag = book.style(selected, field: 0) & 1 == 0
                change("Bold updated") { try book.format(selected, field: flag ? 8 : 9, value: 1) }
            } label: { Image(systemName: "bold") }.accessibilityLabel("Bold")
            Menu("Number") {
                ForEach(Array(["General", "Decimal", "Currency", "Percent", "Date", "Accounting", "Scientific"].enumerated()), id: \.offset) { option in
                    Button(option.element) { change("Number format updated") { try book.format(selected, field: 6, value: UInt32(option.offset)) } }
                }
            }
            Menu("Fill") {
                Button("Pale green") { change("Fill updated") { try book.format(selected, field: 4, value: 0xd6e9e3) } }
                Button("Pale gold") { change("Fill updated") { try book.format(selected, field: 4, value: 0xffedbe) } }
                Button("Clear fill") { change("Fill cleared") { try book.format(selected, field: 4, value: 0x1000000) } }
            }
            Spacer(minLength: 0)
            Button("Charts") { if apply() { chartsOpen = true } }
        }
        .buttonStyle(.bordered)
        .font(.subheadline)
    }

    private var chartPanel: some View {
        NavigationStack {
            List {
                Section("Add chart from selected cell") {
                    Text("Start: \(selected.address); include headers and category column")
                    TextField("Last cell", text: $chartEnd).textInputAutocapitalization(.characters)
                    TextField("Title", text: $chartTitle)
                    Picker("Type", selection: $chartKind) {
                        Text("Column").tag(UInt32(0))
                        Text("Bar").tag(UInt32(1))
                        Text("Line").tag(UInt32(2))
                    }
                    Button("Add chart") {
                        guard let last = Workbook.Cell(address: chartEnd) else { status = "Invalid chart range"; return }
                        change("Chart added") { try book.addChart(first: selected, last: last, kind: chartKind, title: chartTitle) }
                    }
                }
                ForEach(book.charts) { chart in
                    Section(chart.title.isEmpty ? "Chart" : chart.title) {
                        Text("Calculated data preview").font(.caption).foregroundStyle(.secondary)
                        if let plot = chart.data {
                            ChartDataPreview(plot: plot)
                            ForEach(Array(plot.series.enumerated()), id: \.offset) { series in
                                Text(series.element.name.isEmpty ? "Series \(series.offset + 1)" : series.element.name)
                                    .font(.caption)
                                Text(series.element.values.prefix(12).map { $0.map { String(format: "%.4g", $0) } ?? "—" }.joined(separator: " · "))
                                    .font(.caption.monospacedDigit())
                            }
                        } else { Text("Data unavailable") }
                        Button("Delete chart", role: .destructive) {
                            change("Chart deleted") { try book.removeChart(chart.index) }
                        }
                    }
                }
                Text(status).font(.caption)
            }
            .navigationTitle("Charts")
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { chartsOpen = false } } }
        }
    }

    private var grid: some View {
        ScrollView([.horizontal, .vertical]) {
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 1) {
                    Text("#").frame(width: 44, height: cellHeight)
                    ForEach(0..<columns, id: \.self) { column in
                        Text(String(Workbook.Cell(row: 0, column: left + column)!.address.dropLast()))
                            .frame(width: cellWidth, height: cellHeight)
                    }
                }
                .font(.subheadline.weight(.semibold))
                ForEach(0..<rows, id: \.self) { row in
                    HStack(spacing: 1) {
                        Text(String(top + row + 1))
                            .font(.subheadline)
                            .frame(width: 44, height: cellHeight)
                        ForEach(0..<columns, id: \.self) { column in
                            let cell = Workbook.Cell(row: top + row, column: left + column)!
                            let index = row * columns + column
                            let value = values.indices.contains(index) ? values[index] : ""
                            let style = styles.indices.contains(index) ? styles[index] : [0, 0x26352e, 0x1000000]
                            Button {
                                select(cell)
                            } label: {
                                Text(value.isEmpty ? " " : value)
                                    .lineLimit(1)
                                    .font(.system(size: 14, weight: style[0] & 1 != 0 ? .bold : .regular))
                                    .foregroundStyle(color(style[1]))
                                    .frame(width: cellWidth - 12, height: cellHeight, alignment: .leading)
                                    .padding(.horizontal, 6)
                                    .background(selected == cell ? Color.accentColor.opacity(0.20) : (style[2] == 0x1000000 ? Color.secondary.opacity(0.08) : color(style[2])))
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
                formatStrip
                grid
                sheetStrip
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
                        Button("Import CSV into current sheet") { chooseImport(.csv) }
                        Button("Open XLSX") { chooseImport(.xlsx) }
                        Button("Export workbook") { export(.workbook) }
                        Button("Export CSV (values)") { export(.csv) }
                        Button("Export XLSX") { export(.xlsx) }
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
            .alert(renaming ? "Rename worksheet" : "Add worksheet", isPresented: $naming) {
                TextField("Worksheet name", text: $sheetName)
                Button("Cancel", role: .cancel) {}
                Button("Save") {
                    change(renaming ? "Worksheet renamed" : "Worksheet added") {
                        if renaming { try book.renameSheet(sheetName) } else { try book.addSheet(sheetName) }
                    }
                }
            }
            .confirmationDialog("Delete current worksheet?", isPresented: $deleting, titleVisibility: .visible) {
                Button("Delete worksheet", role: .destructive) {
                    change("Worksheet deleted") { try book.deleteSheet() }
                }
            }
            .sheet(isPresented: $chartsOpen) { chartPanel }
            .fileImporter(isPresented: $importing, allowedContentTypes: importFormat == .workbook ? [.json] : (importFormat == .csv ? [.commaSeparatedText, .plainText] : [xlsxType]), onCompletion: open)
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

/// Bounded native chart-data preview; detailed chart geometry stays in the shared
/// desktop/web renderer. Numeric series and negative values are never faked.
private struct ChartDataPreview: View {
    let plot: Workbook.Chart.Plot
    var body: some View {
        let series = Array(plot.series.prefix(8))
        let scale = max(1, series.flatMap { $0.values.compactMap { $0 } }.map { abs($0) }.max() ?? 1)
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(plot.labels.prefix(16).enumerated()), id: \.offset) { label in
                Text(label.element).font(.caption).lineLimit(1)
                ForEach(Array(series.enumerated()), id: \.offset) { entry in
                    if entry.element.values.indices.contains(label.offset),
                       let number = entry.element.values[label.offset] {
                        GeometryReader { geometry in
                            HStack(spacing: 0) {
                                Spacer(minLength: 0)
                                Rectangle().fill(number < 0 ? Color.orange : Color.clear)
                                    .frame(width: number < 0 ? geometry.size.width * 0.5 * CGFloat(abs(number) / scale) : 0)
                                Rectangle().fill(Color.secondary).frame(width: 1)
                                Rectangle().fill(number >= 0 ? Color.accentColor : Color.clear)
                                    .frame(width: number >= 0 ? geometry.size.width * 0.5 * CGFloat(number / scale) : 0)
                                Spacer(minLength: 0)
                            }
                        }.frame(height: 8).accessibilityLabel("\(entry.element.name), \(number)")
                    }
                }
            }
        }
    }
}
