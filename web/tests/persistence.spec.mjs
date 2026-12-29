import {test,expect} from '@playwright/test';

async function ready(page){
 await page.goto('./');
 await expect(page.getByRole('button',{name:'Example'})).toBeEnabled();
}
async function edit(page,value){
 await page.locator('td[data-r="0"][data-c="0"]').click();
 await page.getByLabel('Cell input or formula').fill(value);
 await page.getByRole('button',{name:'Apply'}).click();
}
const first=page=>page.locator('td[data-r="0"][data-c="0"]');

test('saved baseline and unsaved recovery draft remain separate across reload',async({page})=>{
 await ready(page);
 await edit(page,'baseline');
 await page.getByRole('button',{name:'Save locally'}).click();
 await expect(page.locator('#result')).toContainText('saved locally');
 await edit(page,'draft');
 await expect(page.locator('#storage-status')).toContainText('Recovery draft saved');
 page.on('dialog',dialog=>dialog.accept());
 await page.reload();
 await expect(first(page)).toHaveText('baseline');
 await expect(page.getByRole('button',{name:'Recover unsaved changes'})).toBeVisible();
 await page.getByRole('button',{name:'Recover unsaved changes'}).click();
 await expect(first(page)).toHaveText('draft');
 await page.getByRole('button',{name:'Save locally'}).click();
 await expect(page.locator('#result')).toContainText('saved locally');
 await page.reload();
 await expect(first(page)).toHaveText('draft');
 await expect(page.getByRole('button',{name:'Recover unsaved changes'})).toBeHidden();
});
test('IndexedDB transaction failure preserves the saved baseline and allows export',async({page})=>{
 await ready(page);
 await edit(page,'baseline');
 await page.getByRole('button',{name:'Save locally'}).click();
 await expect(page.locator('#result')).toContainText('saved locally');
 await page.evaluate(()=>{
   const original=IDBObjectStore.prototype.put;
   IDBObjectStore.prototype.put=function(...args){
     if(this.name==='workbooks')throw new DOMException('Test quota limit','QuotaExceededError');
     return original.apply(this,args);
   };
 });
 await edit(page,'unsaved');
 await page.getByRole('button',{name:'Save locally'}).click();
 await expect(page.locator('#result')).toContainText('Could not save locally');
 await expect(page.locator('#result')).toContainText('Download workbook');
 const download=page.waitForEvent('download');
 await page.getByRole('tab',{name:'File',exact:true}).click();
 await page.getByRole('button',{name:'Download workbook'}).click();
 const {readFile}=await import('node:fs/promises');
 expect(JSON.parse(await readFile(await (await download).path(),'utf8')).sheets[0].cells).toContainEqual(['A1','unsaved']);
 page.on('dialog',dialog=>dialog.accept());
 await page.reload();
 await expect(first(page)).toHaveText('baseline');
});

test('workbook beyond Web Storage quota saves in IndexedDB and opens offline',async({page,context})=>{
 await ready(page);
 // The raw input total is below the existing 4 MiB engine budget; escaping
 // quotes makes the portable JSON substantially larger than Web Storage quota.
 const cells=Array.from({length:125},(_,i)=>['A'+(i+1),'"'.repeat(6500)]);
 const payload=JSON.stringify({version:2,sheets:Array.from({length:4},(_,i)=>({id:i+1,name:i===0?'Large':'Data'+i,cells}))});
 expect(Buffer.byteLength(payload)).toBeGreaterThan(5*1024*1024);
 await page.locator('#import').setInputFiles({name:'large.json',mimeType:'application/json',buffer:Buffer.from(payload)});
 await expect(page.locator('#result')).toContainText('Imported large.json');
 await page.getByRole('button',{name:'Save locally'}).click();
 await expect(page.locator('#result')).toContainText('saved locally');
 await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await context.setOffline(true);
 await page.reload();
 await expect(page.getByRole('button',{name:'Large',exact:true})).toBeVisible();
 await expect(first(page)).toHaveText(cells[0][1]);
});
test('a stale tab cannot overwrite a newer local save',async({page,context})=>{
 await ready(page);
 await edit(page,'original');
 await page.getByRole('button',{name:'Save locally'}).click();
 await expect(page.locator('#result')).toContainText('saved locally');
 const stale=await context.newPage();await ready(stale);
 await expect(first(stale)).toHaveText('original');
 await edit(page,'newest');await page.getByRole('button',{name:'Save locally'}).click();
 await expect(page.locator('#result')).toContainText('saved locally');
 await edit(stale,'stale');await stale.getByRole('button',{name:'Save locally'}).click();
 await expect(stale.locator('#result')).toContainText('Another tab changed');
 stale.on('dialog',dialog=>dialog.accept());await stale.reload();
 await expect(first(stale)).toHaveText('newest');
});
