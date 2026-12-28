package com.intrepion.cellweave

// Only navigation/presentation. Rust validates cell addresses and all edits.
data class CellAddress(val row: Int, val column: Int) {
    init {
        require(row in 0 until ROWS && column in 0 until COLUMNS)
    }

    override fun toString(): String = columnName(column) + (row + 1)

    companion object {
        const val ROWS = 1_048_576
        const val COLUMNS = 16_384

        fun columnName(column: Int): String {
            require(column in 0 until COLUMNS)
            var n = column + 1
            val reversed = StringBuilder()
            while (n > 0) {
                n--
                reversed.append(('A'.code + n % 26).toChar())
                n /= 26
            }
            return reversed.reverse().toString()
        }

        fun parse(input: String): CellAddress? {
            val text = input.trim()
            if (text.length !in 2..10) return null
            var index = 0
            var column = 0
            while (index < text.length && (text[index] in 'A'..'Z' || text[index] in 'a'..'z')) {
                column = column * 26 + (text[index].uppercaseChar() - 'A') + 1
                if (column > COLUMNS) return null
                index++
            }
            if (index == 0 || index == text.length) return null
            var row = 0
            while (index < text.length) {
                val ch = text[index++]
                if (ch !in '0'..'9') return null
                row = row * 10 + (ch - '0')
                if (row > ROWS) return null
            }
            if (row == 0) return null
            return CellAddress(row - 1, column - 1)
        }
    }
}
