import {test,expect} from '@playwright/test';
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {resolve,extname,sep} from 'node:path';

async function savedSnapshot(page){
 return await page.evaluate(()=>new Promise((resolve,reject)=>{
  const req=indexedDB.open('cellweave-workbooks',1);
  req.onerror=()=>reject(req.error);
  req.onsuccess=()=>{
   const db=req.result,tx=db.transaction('workbooks','readonly'),get=tx.objectStore('workbooks').get(document.body.dataset.base.replace(/\/?$/,'/'));
   get.onsuccess=()=>resolve(JSON.parse(get.result.saved));
   get.onerror=()=>reject(get.error);tx.oncomplete=()=>db.close();
  };
 }));
}
// Model the previous install's stable-WASM cache and network-first navigation.
// The deliberately incompatible old engine must not be returned to the new shell.
test('existing v1 service worker upgrades to fresh engine without clearing data',async({page,context,baseURL})=>{
 test.skip(!baseURL?.startsWith('http://127.0.0.1:'),'Runs against an isolated local staged build, not the live website.');
 const base=new URL(baseURL).pathname;
 const fixture=await readFile(new URL('../../fixtures/v1-workbook.json',import.meta.url),'utf8');
 const root=resolve('dist');let previous=true;
 const oldHtml='<meta charset="utf-8"><script>localStorage.setItem("cellweave.workbook.v1",'+JSON.stringify(fixture)+');navigator.serviceWorker.register("sw.js")</script>';
 const oldWorker=`const cacheName='cellweave-'+new URL(self.registration.scope).pathname+'-old';
 self.addEventListener('install',e=>e.waitUntil((async()=>{await (await caches.open(cacheName)).addAll(['index.html','generated/cellweave.wasm']);await self.skipWaiting()})()));
 self.addEventListener('activate',e=>e.waitUntil(self.clients.claim()));
 self.addEventListener('fetch',e=>{if(e.request.url.endsWith('/generated/cellweave.wasm'))e.respondWith((async()=>await (await caches.open(cacheName)).match(e.request)||fetch(e.request))());});`;
 const mime={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.wasm':'application/wasm','.css':'text/css'};
 const server=createServer(async(req,res)=>{
  try{
   const path=new URL(req.url,'http://localhost').pathname;
   if(!path.startsWith(base)){res.writeHead(404).end();return;}
   const name=decodeURIComponent(path.slice(base.length))||'index.html';
   if(previous){
    const old={'index.html':oldHtml,'sw.js':oldWorker,'generated/cellweave.wasm':'incompatible-old-engine'};
    if(!(name in old)){res.writeHead(404).end();return;}
    res.writeHead(200,{'Content-Type':mime[extname(name)]||'application/octet-stream','Cache-Control':'no-cache'}).end(old[name]);return;
   }
   const file=resolve(root,name);if(!file.startsWith(root+sep)){res.writeHead(404).end();return;}
   const bytes=await readFile(file);
   res.writeHead(200,{'Content-Type':mime[extname(name)]||'application/octet-stream','Cache-Control':'no-cache'}).end(bytes);
  }catch{res.writeHead(404).end();}
 });
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 const url='http://127.0.0.1:'+server.address().port+base;
 try{
  await page.goto(url);
  await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
  expect(await page.evaluate(async()=>await(await fetch('generated/cellweave.wasm')).text())).toBe('incompatible-old-engine');
  previous=false;await page.goto(url);
  await expect(page.getByRole('button',{name:'Add sheet'})).toBeEnabled();
  await expect(page.locator('td[data-r="0"][data-c="2"]')).toHaveText('12');
  await page.getByLabel('Worksheet name').fill('Data');await page.getByRole('button',{name:'Add sheet'}).click();
  await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
  expect(await page.evaluate(()=>localStorage.getItem('cellweave.workbook.v1'))).toBe(fixture);
  expect((await savedSnapshot(page)).sheets.length).toBe(2);
  await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
  await context.setOffline(true);await page.reload();await expect(page.getByRole('button',{name:'Data',exact:true})).toBeVisible();
  await page.getByRole('button',{name:'Sheet1',exact:true}).click();await expect(page.locator('td[data-r="0"][data-c="2"]')).toHaveText('12');
 }finally{server.closeAllConnections();await new Promise(resolve=>server.close(resolve));}
});

// A web-only release can keep exactly the same content-hashed engine. The old
// engine-only handshake must not mark the new shell ready before it is cached.
test('web-only upgrade with unchanged engine waits for current shell cache',async({page,context,baseURL})=>{
 test.skip(!baseURL?.startsWith('http://127.0.0.1:'),'Isolated local staged upgrade.');
 const base=new URL(baseURL).pathname,root=resolve('dist');
 const {readdir}=await import('node:fs/promises');
 const wasm=(await readdir(resolve(root,'generated'))).find(n=>n.endsWith('.wasm'));
 let previous=true, releaseWorker;
 const gate=new Promise(r=>{releaseWorker=r;});
 const oldHtml='<meta charset="utf-8"><script>navigator.serviceWorker.register("sw.js")</script>';
 const oldWorker=`const cache='cellweave-old';self.addEventListener('install',e=>e.waitUntil((async()=>{await (await caches.open(cache)).addAll(['index.html','generated/${wasm}']);await self.skipWaiting()})()));self.addEventListener('activate',e=>e.waitUntil(self.clients.claim()));self.addEventListener('message',e=>{if(e.data?.type==='cellweave-offline-ready')e.ports[0].postMessage(true)});self.addEventListener('fetch',e=>{if(e.request.url.endsWith('.wasm'))e.respondWith((async()=>await (await caches.open(cache)).match(e.request)||fetch(e.request))());if(e.request.mode==='navigate')e.respondWith(fetch(e.request).catch(async()=>await(await caches.open(cache)).match('index.html')));});`;
 const mime={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.wasm':'application/wasm','.css':'text/css'};
 const server=createServer(async(req,res)=>{
  try{
   const path=new URL(req.url,'http://localhost').pathname;
   if(!path.startsWith(base)){res.writeHead(404).end();return;}
   const name=decodeURIComponent(path.slice(base.length))||'index.html';
   if(previous&&(name==='index.html'||name==='sw.js')){
    res.writeHead(200,{'Content-Type':mime[extname(name)],'Cache-Control':'no-cache'}).end(name==='index.html'?oldHtml:oldWorker);return;
   }
   if(!previous&&name==='sw.js')await gate;
   const file=resolve(root,name);if(!file.startsWith(root+sep)){res.writeHead(404).end();return;}
   const bytes=await readFile(file);res.writeHead(200,{'Content-Type':mime[extname(name)]||'application/octet-stream','Cache-Control':'no-cache'}).end(bytes);
  }catch{res.writeHead(404).end();}
 });
 await new Promise(r=>server.listen(0,'127.0.0.1',r));
 const url='http://127.0.0.1:'+server.address().port+base;
 try{
  await page.goto(url);await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
  previous=false;await page.goto(url);await expect(page.getByRole('button',{name:'Example'})).toBeEnabled();
  await expect(page.locator('#runtime')).toHaveText('Local engine ready'); // New worker is held at the server.
  await page.waitForTimeout(500);await expect(page.locator('#runtime')).toHaveText('Local engine ready');
  releaseWorker();await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
  await context.setOffline(true);await page.reload();await expect(page.locator('#grid td[data-r="0"][data-c="0"]')).toBeVisible();
 }finally{releaseWorker();server.closeAllConnections();await new Promise(r=>server.close(r));}
});
