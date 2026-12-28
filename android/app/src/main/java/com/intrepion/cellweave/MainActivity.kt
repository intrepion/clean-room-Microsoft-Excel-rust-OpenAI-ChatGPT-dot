package com.intrepion.cellweave

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.text.TextUtils
import android.util.AtomicFile
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream

/** Single-sheet offline native editor. All Rust calls stay on the activity thread. */
@Suppress("DEPRECATION")
class MainActivity : Activity() {
    private var selection = CellAddress(0, 0)
    private lateinit var address: EditText
    private lateinit var formula: EditText
    private lateinit var status: TextView
    private lateinit var currentValue: TextView
    private lateinit var range: TextView
    private lateinit var horizontal: HorizontalScrollView
    private lateinit var vertical: ScrollView
    private lateinit var table: LinearLayout
    private lateinit var local: AtomicFile
    private var pendingExport: ByteArray? = null
    private var pendingExportCode = 0

    private val surface = Color.rgb(239, 245, 242)
    private val ink = Color.rgb(27, 48, 43)
    private val muted = Color.rgb(62, 89, 80)
    private val selectedColor = Color.rgb(190, 228, 211)
    private val accent = Color.rgb(32, 98, 75)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        local = AtomicFile(File(filesDir, "workbook.json"))
        NativeBridge.clear()
        val restored = try {
            if (local.baseFile.exists() || File(local.baseFile.path + ".bak").exists()) {
                val bytes = local.openRead().use(::readBounded)
                if (NativeBridge.importWorkbook(bytes)) "Local workbook restored."
                else "Cannot read the local workbook. It is left untouched until you save a change."
            } else "New local workbook. Apply edits to save automatically."
        } catch (_: Exception) {
            "Local workbook could not be read. It is left untouched until you save a change."
        }
        selection = CellAddress.parse(savedInstanceState?.getString("selection") ?: "A1")
            ?: CellAddress(0, 0)
        pendingExportCode = savedInstanceState?.getInt("pendingExportCode") ?: 0
        buildUi()
        showSelection()
        savedInstanceState?.getString("draftFormula")?.let { formula.setText(it) }
        savedInstanceState?.getString("draftAddress")?.let { address.setText(it) }
        status.text = restored
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putString("selection", selection.toString())
        outState.putString("draftFormula", formula.text.toString())
        outState.putString("draftAddress", address.text.toString())
        // Pending file picker results must not depend on a multi-megabyte Bundle.
        // The already-committed workbook can regenerate the intended export.
        outState.putInt("pendingExportCode", pendingExportCode)
        super.onSaveInstanceState(outState)
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density + 0.5f).toInt()
    private fun label(text: String, size: Float = 14f): TextView = TextView(this).apply {
        this.text = text
        textSize = size
        setTextColor(ink)
    }
    private fun row(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
    }
    private fun button(text: String, description: String = text, action: () -> Unit): Button =
        Button(this).apply {
            this.text = text
            contentDescription = description
            isAllCaps = false
            minHeight = dp(44)
            setPadding(dp(4), 0, dp(4), 0)
            setOnClickListener { action() }
        }
    private fun addWeighted(parent: LinearLayout, child: View, weight: Float = 1f) {
        parent.addView(child, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, weight))
    }

    private fun buildUi() {
        val landscape = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
        val root = LinearLayout(this).apply {
            orientation = if (landscape) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
            setBackgroundColor(surface)
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        root.setOnApplyWindowInsetsListener { view, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                val padding = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime())
                view.setPadding(dp(12) + padding.left, dp(8) + padding.top, dp(12) + padding.right, dp(8) + padding.bottom)
            } else {
                view.setPadding(dp(12) + insets.systemWindowInsetLeft, dp(8) + insets.systemWindowInsetTop,
                    dp(12) + insets.systemWindowInsetRight, dp(8) + insets.systemWindowInsetBottom)
            }
            insets
        }
        val controls = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val gridPane = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        if (landscape) {
            val scroll = ScrollView(this).apply { isFillViewport = true }
            scroll.addView(controls, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
            root.addView(scroll, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f))
            root.addView(gridPane, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1.2f).apply { leftMargin = dp(8) })
        } else {
            root.addView(controls, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            root.addView(gridPane, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        val title = label("Cellweave", 24f).apply {
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(accent)
        }
        val heading = row()
        addWeighted(heading, title)
        heading.addView(button("Licenses", "View bundled software licenses") { showLicenses() })
        controls.addView(heading)
        controls.addView(label("Offline worksheet · formulas and portable files").apply { setTextColor(muted) })

        val actions = row()
        addWeighted(actions, button("New") { newWorkbook() })
        addWeighted(actions, button("Open") { openFile(false) })
        addWeighted(actions, button("Save copy") { beginExport(false) })
        controls.addView(actions)
        val csv = row()
        addWeighted(csv, button("Import CSV") { openFile(true) })
        addWeighted(csv, button("Export CSV") { beginExport(true) })
        controls.addView(csv)

        val goto = row()
        address = EditText(this).apply {
            isSingleLine = true
            hint = "A1"
            contentDescription = "Cell address"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions = EditorInfo.IME_ACTION_GO
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == EditorInfo.IME_ACTION_GO) { goToAddress(); true } else false
            }
        }
        addWeighted(goto, address)
        goto.addView(button("Go", "Go to cell address") { goToAddress() })
        controls.addView(goto)

        currentValue = label("")
        currentValue.maxLines = 1
        currentValue.ellipsize = TextUtils.TruncateAt.END
        controls.addView(currentValue)
        val edit = row()
        formula = EditText(this).apply {
            hint = "Value or =formula"
            contentDescription = "Selected cell formula or value"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            maxLines = 3
            minLines = 1
        }
        addWeighted(edit, formula)
        edit.addView(button("Apply", "Apply cell edit") { applyEdit() })
        edit.addView(button("Clear", "Clear selected cell") { formula.setText(""); applyEdit() })
        controls.addView(edit)

        val navigation = row()
        addWeighted(navigation, button("←", "Select cell to the left") { move(0, -1) })
        addWeighted(navigation, button("↑", "Select cell above") { move(-1, 0) })
        addWeighted(navigation, button("↓", "Select cell below") { move(1, 0) })
        addWeighted(navigation, button("→", "Select cell to the right") { move(0, 1) })
        controls.addView(navigation)
        range = label("")
        range.setTextColor(muted)
        gridPane.addView(range)

        horizontal = HorizontalScrollView(this).apply {
            isFillViewport = false
            contentDescription = "Worksheet columns"
        }
        vertical = ScrollView(this).apply {
            isFillViewport = false
            contentDescription = "Worksheet rows"
        }
        table = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        vertical.addView(table, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        horizontal.addView(vertical, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.MATCH_PARENT))
        gridPane.addView(horizontal, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f))
        status = label("")
        status.setTextColor(muted)
        status.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        if (landscape) controls.addView(status, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        else root.addView(status, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        setContentView(root)
        root.requestApplyInsets()
    }

    private fun showSelection() {
        address.setText(selection.toString())
        formula.setText(NativeBridge.input(selection.row, selection.column))
        formula.setSelection(formula.text.length)
        currentValue.text = "${selection}: ${NativeBridge.value(selection.row, selection.column)}"
        renderGrid()
    }

    private fun renderGrid() {
        val firstRow = selection.row / VIEW_ROWS * VIEW_ROWS
        val firstColumn = selection.column / VIEW_COLUMNS * VIEW_COLUMNS
        val pastRow = minOf(firstRow + VIEW_ROWS, CellAddress.ROWS)
        val pastColumn = minOf(firstColumn + VIEW_COLUMNS, CellAddress.COLUMNS)
        range.text = "${CellAddress(firstRow, firstColumn)} – ${CellAddress(pastRow - 1, pastColumn - 1)} · select or Go to any cell"
        table.removeAllViews()
        val headers = row()
        headers.addView(header("", 52))
        for (column in firstColumn until pastColumn) {
            headers.addView(header(CellAddress.columnName(column), 108))
        }
        table.addView(headers)
        for (r in firstRow until pastRow) {
            val cells = row()
            cells.addView(header((r + 1).toString(), 52))
            for (c in firstColumn until pastColumn) {
                val cell = CellAddress(r, c)
                val value = NativeBridge.value(r, c)
                val selected = cell == selection
                val widget = button(value, "$cell, ${if (value.isEmpty()) "empty" else value}${if (selected) ", selected" else ""}") {
                    select(cell)
                }.apply {
                    isSelected = selected
                    setTextColor(ink)
                    textSize = 13f
                    isSingleLine = true
                    ellipsize = TextUtils.TruncateAt.END
                    gravity = Gravity.CENTER_VERTICAL or Gravity.START
                    background = GradientDrawable().apply {
                        setColor(if (selected) selectedColor else Color.WHITE)
                        setStroke(dp(if (selected) 2 else 1), if (selected) accent else Color.rgb(190, 205, 197))
                    }
                }
                cells.addView(widget, LinearLayout.LayoutParams(dp(108), dp(48)))
            }
            table.addView(cells)
        }
        horizontal.post {
            val left = dp(52 + (selection.column - firstColumn) * 108)
            if (left < horizontal.scrollX) horizontal.scrollTo(left, 0)
            else if (left + dp(108) > horizontal.scrollX + horizontal.width)
                horizontal.scrollTo(left + dp(108) - horizontal.width, 0)
            val top = dp(34 + (selection.row - firstRow) * 48)
            if (top < vertical.scrollY) vertical.scrollTo(0, top)
            else if (top + dp(48) > vertical.scrollY + vertical.height)
                vertical.scrollTo(0, top + dp(48) - vertical.height)
        }
    }

    private fun showLicenses() {
        val text = try {
            listOf("LICENSE", "THIRD-PARTY-NOTICES.txt").joinToString("\n\n") { name ->
                assets.open(name).bufferedReader(Charsets.UTF_8).use { it.readText() }
            } + "\n\nAdditional Rust standard library copyright and licenses are included in the APK assets/rust directory."
        } catch (_: Exception) { "License files missing from this build." }
        val scroll = ScrollView(this)
        scroll.addView(label(text, 12f).apply { setPadding(dp(12), dp(8), dp(12), dp(8)); setTextIsSelectable(true) })
        AlertDialog.Builder(this).setTitle("Software licenses").setView(scroll).setPositiveButton("Close", null).show()
    }

    private fun header(text: String, width: Int): TextView = label(text, 12f).apply {
        layoutParams = LinearLayout.LayoutParams(dp(width), dp(34))
        gravity = Gravity.CENTER
        setBackgroundColor(Color.rgb(219, 232, 224))
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    private fun select(cell: CellAddress) {
        if (applyEdit(refresh = false)) {
            selection = cell
            showSelection()
        }
    }
    private fun move(rowDelta: Int, columnDelta: Int) = select(
        CellAddress(
            (selection.row + rowDelta).coerceIn(0, CellAddress.ROWS - 1),
            (selection.column + columnDelta).coerceIn(0, CellAddress.COLUMNS - 1)
        )
    )
    private fun goToAddress() {
        val next = CellAddress.parse(address.text.toString())
        if (next == null) status.text = "Enter an address between A1 and XFD1048576."
        else select(next)
    }

    private fun applyEdit(refresh: Boolean = true): Boolean {
        val text = formula.text.toString()
        if (text == NativeBridge.input(selection.row, selection.column)) return true
        val result = mutate("Saved ${selection} locally.") {
            NativeBridge.set(selection.row, selection.column, text.toByteArray(Charsets.UTF_8))
        }
        if (result && refresh) showSelection()
        return result
    }

    /** AtomicFile keeps last valid disk state. Reject the operation if we can't persist it. */
    private fun mutate(success: String, action: () -> Boolean): Boolean {
        val prior = NativeBridge.exportWorkbook()
        if (prior == null) {
            status.text = "Cannot snapshot this workbook; no change made."
            return false
        }
        if (!action()) {
            status.text = "Invalid input or workbook limit reached. Nothing changed."
            return false
        }
        val next = NativeBridge.exportWorkbook()
        if (next == null || !storeLocal(next)) {
            check(NativeBridge.importWorkbook(prior))
            status.text = "Could not save locally. Previous workbook preserved."
            return false
        }
        status.text = success
        return true
    }

    private fun storeLocal(bytes: ByteArray): Boolean = try {
        val stream = local.startWrite()
        try {
            stream.write(bytes)
            local.finishWrite(stream)
        } catch (_: Exception) {
            local.failWrite(stream)
            throw IllegalStateException("Atomic write failed")
        }
        // AtomicFile can log an underlying rename/sync failure rather than throw.
        local.openRead().use(::readBounded).contentEquals(bytes)
    } catch (_: Exception) {
        false
    }

    private fun newWorkbook() {
        if (!applyEdit()) return
        AlertDialog.Builder(this).setTitle("Start a new workbook?")
            .setMessage("This replaces the local workbook. Save a copy first if you want to keep it.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("New") { _, _ ->
                if (mutate("New workbook saved locally.") { NativeBridge.clear(); true }) {
                    selection = CellAddress(0, 0)
                    showSelection()
                }
            }.show()
    }

    private fun openFile(csv: Boolean) {
        if (!applyEdit()) return
        AlertDialog.Builder(this).setTitle("Open ${if (csv) "CSV" else "workbook"}?")
            .setMessage("An accepted file replaces the local workbook. Save a copy first if needed.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Open") { _, _ ->
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*")
                // MIME registration varies by file provider; Rust validates content, not suffix.
                startActivityForResult(intent, if (csv) IMPORT_CSV else IMPORT_WORKBOOK)
            }.show()
    }

    private fun beginExport(csv: Boolean) {
        if (!applyEdit()) return
        val data = if (csv) NativeBridge.exportCsv() else NativeBridge.exportWorkbook()
        if (data == null) {
            status.text = "Export exceeds the supported workbook or CSV size."
            return
        }
        pendingExport = data
        pendingExportCode = if (csv) EXPORT_CSV else EXPORT_WORKBOOK
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
            .setType(if (csv) "text/csv" else "application/json")
            .putExtra(Intent.EXTRA_TITLE, if (csv) "cellweave.csv" else "cellweave.json")
        startActivityForResult(intent, pendingExportCode)
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val uri = data?.data
        if (resultCode != RESULT_OK || uri == null) {
            if (requestCode == pendingExportCode) { pendingExport = null; pendingExportCode = 0 }
            return
        }
        when (requestCode) {
            IMPORT_WORKBOOK, IMPORT_CSV -> importFile(uri, requestCode == IMPORT_CSV)
            EXPORT_WORKBOOK, EXPORT_CSV -> {
                val bytes = if (requestCode == pendingExportCode) pendingExport else null
                pendingExport = null
                pendingExportCode = 0
                val snapshot = bytes ?: if (requestCode == EXPORT_CSV) NativeBridge.exportCsv() else NativeBridge.exportWorkbook()
                if (snapshot == null) status.text = "Export unavailable."
                else try {
                    val output = contentResolver.openOutputStream(uri, "w") ?: error("Cannot open output")
                    output.use { it.write(snapshot) }
                    status.text = if (requestCode == EXPORT_CSV) "CSV values exported." else "Workbook copy saved."
                } catch (_: Exception) { status.text = "Could not write the selected file; local workbook preserved." }
            }
        }
    }

    private fun importFile(uri: Uri, csv: Boolean) {
        val bytes = try {
            val input = contentResolver.openInputStream(uri) ?: error("Cannot open input")
            input.use(::readBounded)
        } catch (_: Exception) {
            status.text = "Cannot read the selected file or it exceeds 8 MiB."
            return
        }
        if (mutate("Imported and saved locally.") {
                if (csv) NativeBridge.importCsv(bytes) else NativeBridge.importWorkbook(bytes)
            }) {
            selection = CellAddress(0, 0)
            showSelection()
        }
    }

    private fun readBounded(input: InputStream): ByteArray {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        while (true) {
            val remaining = MAX_BYTES - output.size()
            val count = input.read(buffer, 0, minOf(buffer.size, remaining + 1))
            if (count < 0) break
            require(count <= remaining) { "File exceeds 8 MiB" }
            output.write(buffer, 0, count)
        }
        return output.toByteArray()
    }

    companion object {
        private const val MAX_BYTES = 8 * 1024 * 1024
        private const val VIEW_ROWS = 12
        private const val VIEW_COLUMNS = 6
        private const val IMPORT_WORKBOOK = 101
        private const val IMPORT_CSV = 102
        private const val EXPORT_WORKBOOK = 103
        private const val EXPORT_CSV = 104
    }
}
