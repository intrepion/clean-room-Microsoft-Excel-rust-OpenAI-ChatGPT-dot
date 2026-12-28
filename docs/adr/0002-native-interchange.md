# ADR 0002: Native clients and portable workbooks

Status: accepted.

All clients consume the same bounded, sparse Rust calculation engine. The
already-shipped browser-local key and downloaded v1 JSON are compatibility
contracts. Native callers read/write that same version, preserve raw formula
inputs and validate an entirely independent sheet before replacing the active
document. Native code uses the serde JSON parser rather than creating another
parser. The browser continues to use the original lightweight WASM interface and
JSON envelope; no new browser-side Rust dependency is introduced.

The mobile ABI is synchronous and thread-confined, with byte buffers copied by
the host. All file transport, permissions and UI remain in the native hosts.
The desktop uses winit and raw wgpu; the mobile hosts use platform-native
controls, not embedded web views. The shared engine remains dependency-free.

Desktop packages are built separately on the six target architectures. A
candidate with an ad-hoc macOS signature, or a debug Android certificate, is
not a production signed release. Signing keys, notarization, store enrollment
and actual publication are independent steps requiring verified authorization.
No private secrets are used by pull-request jobs. Package smoke tests verify
the exact installed or extracted binary, without claiming full GPU or
physical-device coverage. Existing browser, security and coverage gates
remain required.

A future workbook version must open the v1 local save and exported file,
preserve raw formulas, recalculate after editing any dependency, and retain
recoverability if a new-format save fails. CSV is a values-only export, not a
formula-preserving backup.
