// Optional real-artifact old-to-new upgrade check. Both directories must be trusted
// Cellweave Pages builds using the same base as CELLWEAVE_BASE.
import {chromium} from '@playwright/test';
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {resolve,extname,sep} from 'node:path';
import assert from 'node:assert/strict';
const [oldPath,newPath]=process.argv.slice(2);
if(!oldPath||!newPath)throw Error('Usage: node tools/verify-upgrade.mjs OLD_DIST NEW_DIST');
let root=resolve(oldPath);
const base=(process.env.CELLWEAVE_BASE||'/').replace(/\/?$/,'/');
const mime={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.wasm':'application/wasm','.css':'text/css','.json':'application/json'};
const server=createServer(async(req,res)=>{
 try{
  const path=new URL(req.url,'http://127.0.0.1').pathname;
  if(!path.startsWith(base))throw Error('wrong base');
  const name=decodeURIComponent(path.slice(base.length))||'index.html';
  const file=resolve(root,name);
  if(!file.startsWith(root+sep))throw Error('wrong path');
  const bytes=await readFile(file);res.writeHead(200,{'Content-Type':mime[extname(name)]||'application/octet-stream','Cache-Control':'no-cache'}).end(bytes);
 }catch{if(!res.headersSent)res.writeHead(404);res.end();}
});
await new Promise(r=>server.listen(0,'127.0.0.1',r));
let browser;
try{
 browser=await chromium.launch({executablePath:process.env.CHROMIUM_PATH||undefined});
 const context=await browser.newContext(),page=await context.newPage();
 const url='http://127.0.0.1:'+server.address().port+base;
 const cell=(r,c)=>page.locator(`td[data-r="${r}"][data-c="${c}"]`);
 async function edit(r,c,text){await cell(r,c).click();await page.getByLabel('Cell input or formula').fill(text);await page.getByRole('button',{name:'Apply',exact:true}).click();}
 async function offlineReady(){await page.locator('#runtime').filter({hasText:'Offline ready'}).waitFor({timeout:20000});}
 await page.goto(url);await offlineReady();
 assert.match(await page.locator('.sub').textContent(),/v0\.5/);
 await edit(0,0,'7');await page.getByLabel('Worksheet name').fill('Data');await page.getByRole('button',{name:'Add sheet'}).click();await edit(0,0,'=Sheet1!A1*3');
 await page.getByRole('button',{name:'Save locally'}).click();
 assert.equal(await cell(0,0).textContent(),'21');
 await context.setOffline(true);await page.reload();await offlineReady();
 await page.getByRole('button',{name:'Data',exact:true}).click();assert.equal(await cell(0,0).textContent(),'21');
 await context.setOffline(false);root=resolve(newPath);
 await page.goto(url);await offlineReady();assert.match(await page.locator('.sub').textContent(),/v0\.6/);
 await page.getByRole('button',{name:'Data',exact:true}).click();assert.equal(await cell(0,0).textContent(),'21');
 await edit(0,1,'=A1+1');await page.getByRole('button',{name:'Save locally'}).click();
 await context.setOffline(true);await page.reload();await offlineReady();
 await page.getByRole('button',{name:'Data',exact:true}).click();assert.equal(await cell(0,0).textContent(),'21');assert.equal(await cell(0,1).textContent(),'22');
 console.log('ACTUAL v0.5 → v0.6 OFFLINE UPGRADE PASS, original data and new formula retained');
}finally{await browser?.close();server.closeAllConnections();await new Promise(r=>server.close(r));}
