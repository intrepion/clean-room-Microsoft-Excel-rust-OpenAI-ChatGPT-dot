import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, unlink, writeFile } from 'node:fs/promises';
const directory='public/generated';
const wasm=await readFile('../target/wasm32-unknown-unknown/release/cellweave_wasm.wasm');
const name='cellweave-'+createHash('sha256').update(wasm).digest('hex').slice(0,20)+'.wasm';
await mkdir(directory,{recursive:true});
for(const entry of await readdir(directory)){
  if(/^cellweave(?:-[a-f0-9]{20})?\.wasm$/.test(entry)&&entry!==name)await unlink(directory+'/'+entry);
}
await writeFile(directory+'/'+name,wasm);
await mkdir('src/generated',{recursive:true});
await writeFile('src/generated/engine.ts','export const enginePath = '+JSON.stringify('generated/'+name)+';\n');
