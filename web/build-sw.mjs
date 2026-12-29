import { createHash } from 'node:crypto';
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
const root='dist';
async function walk(dir){return (await Promise.all((await readdir(join(root,dir),{withFileTypes:true})).map(entry=>entry.isDirectory()?walk(join(dir,entry.name)):join(dir,entry.name)))).flat()}
const files=(await walk('')).filter(p=>p!=='sw.js').sort();
const hash=createHash('sha256');
for(const file of files){hash.update(file);hash.update(await readFile(join(root,file)));}
const version='cellweave-'+hash.digest('hex').slice(0,20);
await writeFile('dist/sw.js',`const VERSION=${JSON.stringify(version)};
const scope=new URL(self.registration.scope);
const PREFIX='cellweave-'+scope.pathname+'-';
const CACHE=PREFIX+VERSION;
const FILES=${JSON.stringify(files)};
addEventListener('install', event=>event.waitUntil((async()=>{const cache=await caches.open(CACHE);await cache.addAll(FILES.map(path=>new URL(path,scope).href));await self.skipWaiting();})()));
addEventListener('activate',event=>event.waitUntil((async()=>{for(const key of await caches.keys()){if(key.startsWith(PREFIX)&&key!==CACHE)await caches.delete(key);}await self.clients.claim();})()));
addEventListener('message',event=>{
if(event.data?.type==='cellweave-offline-ready-v2'&&event.ports[0]){
event.waitUntil((async()=>{const path=event.data.enginePath,shell=event.data.shellPath;const cache=await caches.open(CACHE);const ready=typeof path==='string'&&FILES.includes(path)&&path.startsWith('generated/cellweave-')&&typeof shell==='string'&&FILES.includes(shell)&&shell.endsWith('.js')&&Boolean(await cache.match(new URL(path,scope).href))&&Boolean(await cache.match(new URL(shell,scope).href));event.ports[0].postMessage(ready)})());
}});
addEventListener('fetch',event=>{const url=new URL(event.request.url);if(event.request.method!=='GET'||url.origin!==scope.origin||!url.pathname.startsWith(scope.pathname))return;
if(event.request.mode==='navigate'){event.respondWith((async()=>{try{return await fetch(event.request)}catch{return (await caches.open(CACHE)).match(new URL('index.html',scope).href)}})());return;}
if(FILES.includes(url.pathname.slice(scope.pathname.length))){event.respondWith((async()=>{const cached=await (await caches.open(CACHE)).match(new URL(url.pathname,scope.origin).href);return cached||fetch(event.request)})());}});
`);
