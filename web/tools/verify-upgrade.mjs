// Optional real-artifact old-to-new upgrade check. Both directories must be trusted
// Cellweave Pages builds using the same base as CELLWEAVE_BASE.
import {chromium} from '@playwright/test';
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import {resolve,extname,sep} from 'node:path';
import assert from 'node:assert/strict';
const [oldPath,newPath,oldVersion="v0.8",newVersion="v0.9"]=process.argv.slice(2);
if(!oldPath||!newPath)throw Error('Usage: node tools/verify-upgrade.mjs OLD_DIST NEW_DIST [OLD_VERSION NEW_VERSION]');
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
 assert.ok((await page.locator('.sub').textContent()).includes(oldVersion));
 const analysis=['v0.8','v0.9'].includes(oldVersion);
 if(analysis){
   await page.getByRole('tab',{name:'File',exact:true}).click();
   await page.getByRole('button',{name:'Templates',exact:true}).click();
   await page.getByRole('button',{name:'Use service analysis example'}).click();
   assert.equal(await cell(3,1).textContent(),'7');
   assert.equal(await page.locator('.chart-card[data-kind="6"]').count(),1);
   assert.equal(await page.locator('.chart-card[data-kind="7"]').count(),1);
 }else await edit(0,0,'7');
 await page.getByLabel('Worksheet name').fill('Data');await page.getByRole('button',{name:'Add sheet'}).click();await edit(0,0,analysis?'=Overview!B4*3':'=Sheet1!A1*3');
 const fileTab=page.getByRole('tab',{name:'File',exact:true});
 async function pageSetup(){if(await fileTab.getAttribute('aria-selected')!=='true')await fileTab.click();await page.getByRole('button',{name:'Page layout / print'}).click();}
 await pageSetup();await page.getByLabel('Print area').fill('A1:B6');await page.getByLabel('Row breaks before').fill('4');await page.getByRole('button',{name:'Apply and preview'}).click();assert.equal(await page.locator('.print-paper').count(),2);await page.getByRole('button',{name:'Close preview'}).click();
 await page.getByRole('button',{name:'Save locally'}).click();
 assert.equal(await cell(0,0).textContent(),'21');
 const originalLegacy=oldVersion==='v0.9'?await page.evaluate(()=>localStorage.getItem('cellweave.workbook.v4')):null;
 if(oldVersion==='v0.9')assert.ok(originalLegacy);
 await context.setOffline(true);await page.reload();await offlineReady();
 await page.getByRole('button',{name:'Data',exact:true}).click();assert.equal(await cell(0,0).textContent(),'21');
 await context.setOffline(false);root=resolve(newPath);
 await page.goto(url);await offlineReady();assert.ok((await page.locator('.sub').textContent()).includes(newVersion));
 if(analysis){
   await page.getByRole('button',{name:'Overview',exact:true}).click();assert.equal(await cell(3,1).textContent(),'7');
   assert.equal(await page.locator('.chart-card[data-kind="6"]').count(),1);assert.equal(await page.locator('.chart-card[data-kind="7"]').count(),1);
 }
 await page.getByRole('button',{name:'Data',exact:true}).click();assert.equal(await cell(0,0).textContent(),'21');
 await pageSetup();assert.equal(await page.getByLabel('Print area').inputValue(),'A1:B6');assert.equal(await page.getByLabel('Row breaks before').inputValue(),'4');
 if(await page.getByLabel('Repeat title rows').count()){
   await page.getByLabel('Repeat title rows').fill('1:2');await page.getByLabel('Page header').fill('Upgrade report');await page.getByRole('button',{name:'Apply and preview'}).click();assert.equal(await page.locator('.print-paper').count(),2);await page.getByRole('button',{name:'Close preview'}).click();
 }else await page.getByRole('button',{name:'Close',exact:true}).click();
 await edit(0,1,'=A1+1');await page.getByRole('button',{name:'Save locally'}).click();
 await page.locator('#result').filter({hasText:'saved locally'}).waitFor();
 if(oldVersion==='v0.9')assert.equal(await page.evaluate(()=>localStorage.getItem('cellweave.workbook.v4')),originalLegacy);
 await context.setOffline(true);await page.reload();await offlineReady();
 await page.getByRole('button',{name:'Data',exact:true}).click();assert.equal(await cell(0,0).textContent(),'21');assert.equal(await cell(0,1).textContent(),'22');
 await pageSetup();assert.equal(await page.getByLabel('Print area').inputValue(),'A1:B6');if(await page.getByLabel('Repeat title rows').count()){assert.equal(await page.getByLabel('Repeat title rows').inputValue(),'1:2');assert.equal(await page.getByLabel('Page header').inputValue(),'Upgrade report');}
 if(analysis){
   await page.getByRole('button',{name:'Close',exact:true}).click();
   await page.getByRole('button',{name:'Overview',exact:true}).click();assert.equal(await cell(3,1).textContent(),'7');
   assert.equal(await page.locator('.chart-card[data-kind="6"]').count(),1);assert.equal(await page.locator('.chart-card[data-kind="7"]').count(),1);
   await cell(1,1).click();await page.getByLabel('Allowed value').selectOption('South');assert.equal(await cell(3,1).textContent(),'8');
   await page.getByRole('button',{name:'Data',exact:true}).click();assert.equal(await cell(0,0).textContent(),'24');assert.equal(await cell(0,1).textContent(),'25');
   await page.getByLabel('Go to cell').fill('A1:B1');await page.getByRole('button',{name:'Go',exact:true}).click();
   await page.locator('#selection-summary').filter({hasText:'Sum: 49'}).waitFor();
 }
 console.log('ACTUAL '+oldVersion+' → '+newVersion+' OFFLINE UPGRADE PASS, original data and new formula retained');
}finally{await browser?.close();server.closeAllConnections();await new Promise(r=>server.close(r));}
