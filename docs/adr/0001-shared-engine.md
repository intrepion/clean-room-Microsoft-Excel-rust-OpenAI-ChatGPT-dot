# ADR 0001: Shared deterministic engine, thin hosts

Status: accepted for milestone 1.

The engine owns sparse addresses, exact input strings, typed calculation, bounds, error propagation and CSV. It has no system I/O, dependencies or UI. The first host uses a narrow byte-buffer WebAssembly interface; Astro builds static pages. Host code owns keyboard/focus, file pickers, rendering, downloads and localStorage. The browser does not fetch workbook data from a server.

The engine evaluates on demand with a per-evaluation cache, global nesting and work budgets. Start simple and measure before adopting a dependency graph; incremental dirty propagation is a separate milestone. Input is bounded to 16 KiB per cell, 1 MiB cell text, 100,000 occupied cells. CSV is bounded to 4 MiB and a 100,000-cell rectangular export; import is transactional. The workbook JSON file preserves formulas, CSV exports evaluated values and prefixes potentially formula-like text with an apostrophe for spreadsheet interchange. Floating-point arithmetic uses finite f64 and does not promise Excel's precision/formatting quirks.

Later hosts will use versioned shared model operations and an FFI bridge. Winit/raw wgpu desktop, Swift/Metal iOS, Kotlin Android, optional Axum/ConnectRPC/SQLite sync; offline local state stays authoritative until deliberate sync implementation. No placeholder crates or speculative dependencies.

Interchange compatibility is independently tested against public specifications (e.g., ECMA-376 for XLSX); no decompilation, proprietary implementation material, or copied visual identity.
