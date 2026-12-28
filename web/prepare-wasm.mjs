import { mkdir, copyFile } from 'node:fs/promises';
await mkdir('public/generated',{recursive:true});
await copyFile('../target/wasm32-unknown-unknown/release/cellweave_wasm.wasm','public/generated/cellweave.wasm');
