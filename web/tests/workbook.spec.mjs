import {test,expect} from '@playwright/test';
const cell=(page,r,c)=>page.locator(`td[data-r="${r}"][data-c="${c}"]`);
async function ready(page){await page.goto('./');await expect(page.getByRole('button',{name:'Example'})).toBeEnabled();}
async function edit(page,r,c,text){await cell(page,r,c).click();await page.getByLabel('Cell input or formula').fill(text);await page.getByRole('button',{name:'Apply'}).click();}
test('real Rust formulas recalculate, keyboard navigation and local save survive offline',async({page,context})=>{
 await ready(page);await page.getByRole('button',{name:'Example'}).click();await expect(cell(page,5,3)).toHaveText('164.6');
 await edit(page,1,1,'20');await expect(cell(page,5,3)).toHaveText('173.6');
 await cell(page,1,1).focus();await page.keyboard.press('ArrowRight');await expect(page.getByLabel('Cell input or formula')).toHaveValue('4.5');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
 await context.setOffline(true);await page.reload();await expect(cell(page,5,3)).toHaveText('173.6');
});
test('formula error and recovery, jump to sparse cells, download and open',async({page})=>{
 await ready(page);await edit(page,0,0,'=B1');await edit(page,0,1,'=A1');await expect(cell(page,0,0)).toHaveText('#CYCLE!');
 await edit(page,0,1,'42');await expect(cell(page,0,0)).toHaveText('42');
 await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();await page.getByLabel('Cell input or formula').fill('far');await page.getByRole('button',{name:'Apply'}).click();await expect(cell(page,1048575,16383)).toHaveText('far');
 const pending=page.waitForEvent('download');await page.getByRole('button',{name:'Download workbook'}).click();const dl=await pending;const path=await dl.path();
 page.on('dialog',d=>d.accept());await page.getByRole('button',{name:'New',exact:true}).click();await page.locator('#import').setInputFiles(path);await expect(page.locator('#result')).toContainText('Imported');
 await expect(cell(page,0,0)).toHaveText('42');await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();await expect(cell(page,1048575,16383)).toHaveText('far');
});
test('CSV imports quoted values and exports calculated values; failed import preserves data',async({page})=>{
 await ready(page);page.on('dialog',d=>d.accept());
 await page.locator('#csv-import').setInputFiles({name:'fixture.csv',mimeType:'text/csv',buffer:Buffer.from('"a,b",5\r\nTotal,=B1*2\r\n')});
 await expect(cell(page,0,0)).toHaveText('a,b');await expect(cell(page,1,1)).toHaveText('10');
 const pending=page.waitForEvent('download');await page.getByRole('button',{name:'Export CSV values'}).click();const dl=await pending;
 const {readFile}=await import('node:fs/promises');expect(await readFile(await dl.path(),'utf8')).toBe('"a,b",5\r\nTotal,10\r\n');
 await page.locator('#csv-import').setInputFiles({name:'bad.csv',mimeType:'text/csv',buffer:Buffer.from('"bad')});
 await expect(page.locator('#result')).toContainText('Invalid or oversized CSV');await expect(cell(page,1,1)).toHaveText('10');
});
test('narrow viewport contains the scrollable worksheet',async({page})=>{
 await page.setViewportSize({width:390,height:844});await ready(page);
 expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
 await expect(page.getByRole('grid')).toBeVisible();await edit(page,0,0,'42');await expect(cell(page,0,0)).toHaveText('42');
});
