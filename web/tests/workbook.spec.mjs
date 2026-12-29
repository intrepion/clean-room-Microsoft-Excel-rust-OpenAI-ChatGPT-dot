import {test,expect} from '@playwright/test';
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
const cell=(page,r,c)=>page.locator(`td[data-r="${r}"][data-c="${c}"]`);
async function ready(page){await page.goto('./');await expect(page.getByRole('button',{name:'Example'})).toBeEnabled();}
async function ribbon(page,name){const tab=page.getByRole('tab',{name,exact:true});if(await tab.getAttribute('aria-selected')!=='true')await tab.click();await expect(tab).toHaveAttribute('aria-selected','true');}
async function edit(page,r,c,text){await cell(page,r,c).click();await page.getByLabel('Cell input or formula').fill(text);await page.getByRole('button',{name:'Apply'}).click();}
test('real Rust formulas recalculate, keyboard navigation and local save survive offline',async({page,context})=>{
 await ready(page);await ribbon(page,'File');await page.getByRole('button',{name:'Example'}).click();await expect(cell(page,5,3)).toHaveText('164.6');
 await edit(page,1,1,'20');await expect(cell(page,5,3)).toHaveText('173.6');
 await cell(page,1,1).focus();await page.keyboard.press('ArrowRight');await expect(page.getByLabel('Cell input or formula')).toHaveValue('4.5');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
 await context.setOffline(true);await page.reload();await expect(cell(page,5,3)).toHaveText('173.6');
});
test('formula error and recovery, jump to sparse cells, download and open',async({page})=>{
 await ready(page);await edit(page,0,0,'=B1');await edit(page,0,1,'=A1');await expect(cell(page,0,0)).toHaveText('#CYCLE!');
 await edit(page,0,1,'42');await expect(cell(page,0,0)).toHaveText('42');
 await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();await page.getByLabel('Cell input or formula').fill('far');await page.getByRole('button',{name:'Apply'}).click();await expect(cell(page,1048575,16383)).toHaveText('far');
 const pending=page.waitForEvent('download');await ribbon(page,'File');await page.getByRole('button',{name:'Download workbook'}).click();const dl=await pending;const path=await dl.path();
 page.on('dialog',d=>d.accept());await ribbon(page,'File');await page.getByRole('button',{name:'New',exact:true}).click();await ribbon(page,'File');await page.locator('#import').setInputFiles(path);await expect(page.locator('#result')).toContainText('Imported');
 await expect(cell(page,0,0)).toHaveText('42');await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();await expect(cell(page,1048575,16383)).toHaveText('far');
});
test('CSV imports quoted values and exports calculated values; failed import preserves data',async({page})=>{
 await ready(page);page.on('dialog',d=>d.accept());
 await ribbon(page,'File');await page.locator('#csv-import').setInputFiles({name:'fixture.csv',mimeType:'text/csv',buffer:Buffer.from('"a,b",5\r\nTotal,=B1*2\r\n')});
 await expect(page.getByRole('dialog')).toBeVisible();await expect(page.locator('#delimited-preview')).toContainText('a,b');await page.getByRole('button',{name:'Import worksheet'}).click();
 await expect(cell(page,0,0)).toHaveText('a,b');await expect(cell(page,1,1)).toHaveText('10');
 const pending=page.waitForEvent('download');await ribbon(page,'File');await page.getByRole('button',{name:'Export CSV values'}).click();const dl=await pending;
 const {readFile}=await import('node:fs/promises');expect(await readFile(await dl.path(),'utf8')).toBe('"a,b",5\r\nTotal,10\r\n');
 await ribbon(page,'File');await page.locator('#csv-import').setInputFiles({name:'bad.csv',mimeType:'text/csv',buffer:Buffer.from('"bad')});
 await expect(page.locator('#delimited-status')).toContainText('Invalid or oversized delimited text');await expect(page.getByRole('button',{name:'Import worksheet'})).toBeDisabled();await page.getByRole('button',{name:'Cancel'}).click();await expect(cell(page,1,1)).toHaveText('10');
});
test('delimited preview detects TSV and semicolon and imports text atomically',async({page})=>{
 await ready(page);await edit(page,0,0,'original');
 await ribbon(page,'File');await page.locator('#csv-import').setInputFiles({name:'fixture.tsv',mimeType:'text/tab-separated-values',buffer:Buffer.from('Name\tCode\nWest\t001\nEast\t=1+2')});
 await expect(page.locator('#delimited-status')).toHaveText('Detected delimiter: Tab');await expect(page.locator('#delimited-preview')).toContainText('001');
 await page.getByLabel('Delimiter',{exact:true}).selectOption('44');await expect(page.locator('#delimited-status')).toHaveText('Detected delimiter: Comma');
 await page.getByLabel('Delimiter',{exact:true}).selectOption('9');await page.getByLabel('Import all fields as text').check();
 await page.getByRole('button',{name:'Import worksheet'}).click();await expect(cell(page,1,1)).toHaveText('001');await expect(cell(page,2,1)).toHaveText('=1+2');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('original');
 await ribbon(page,'File');await page.locator('#csv-import').setInputFiles({name:'fixture.csv',mimeType:'text/csv',buffer:Buffer.from('Name;Code\nWest;12\nEast;=B2+8')});
 await expect(page.locator('#delimited-status')).toHaveText('Detected delimiter: Semicolon');await page.getByRole('button',{name:'Cancel'}).click();await expect(cell(page,0,0)).toHaveText('original');
});
test('narrow viewport contains the scrollable worksheet',async({page})=>{
 await page.setViewportSize({width:390,height:844});await ready(page);
 expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
 await expect(page.getByRole('grid')).toBeVisible();
 await expect(cell(page,0,0)).toBeInViewport();
 const bounds=await page.locator('.sheet-scroll').boundingBox();expect(bounds.y).toBeLessThan(360);expect(bounds.height).toBeGreaterThan(400);
 await edit(page,0,0,'42');await expect(cell(page,0,0)).toHaveText('42');
});
test('portable v1 fixture opens in browser, keeps formulas and saves offline',async({page,context})=>{
 const {readFile}=await import('node:fs/promises');
 const fixture=await readFile(new URL('../../fixtures/v1-workbook.json',import.meta.url),'utf8');
 await page.addInitScript(value=>{if(!localStorage.getItem('cellweave.workbook.v1'))localStorage.setItem('cellweave.workbook.v1',value)},fixture);
 await ready(page);
 await expect(cell(page,0,2)).toHaveText('12');
 await cell(page,0,2).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('=B1*2');
 await edit(page,0,1,'7');await expect(cell(page,0,2)).toHaveText('14');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
 expect(await page.evaluate(()=>localStorage.getItem('cellweave.workbook.v1'))).toBe(fixture);
 const migrated=await savedSnapshot(page);
 expect(migrated.version).toBe(2);expect(migrated.sheets[0].cells).toContainEqual(['C1','=B1*2']);
 await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
 await context.setOffline(true);await page.reload();await expect(cell(page,0,2)).toHaveText('14');
 await cell(page,0,2).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('=B1*2');
 await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('遠いcell'); // HTML input strips line breaks; cell still preserves raw value
 await expect(cell(page,1048575,16383)).toHaveText('遠い cell');
});
test('portable v1 file import preserves formulas and invalid import preserves document',async({page})=>{
 const {readFile}=await import('node:fs/promises');
 const fixture=await readFile(new URL('../../fixtures/v1-workbook.json',import.meta.url));
 await ready(page);
 await ribbon(page,'File');await page.locator('#import').setInputFiles({name:'v1.cellweave.json',mimeType:'application/json',buffer:fixture});
 await expect(cell(page,0,2)).toHaveText('12');
 await edit(page,0,1,'8');await expect(cell(page,0,2)).toHaveText('16');
 page.on('dialog',d=>d.accept());
 await ribbon(page,'File');await page.locator('#import').setInputFiles({name:'bad.json',mimeType:'application/json',buffer:Buffer.from('{"version":2,"cells":[]}')});
 await expect(page.locator('#result')).toContainText('Unsupported workbook');await expect(cell(page,0,2)).toHaveText('16');
});
test('installable app manifest and icons are scoped and cached offline',async({page,context})=>{
 await ready(page);
 await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
 await context.setOffline(true);
 const manifest=await page.evaluate(async()=>{
   const url=document.querySelector('link[rel=manifest]').href;
   const res=await fetch(url);if(!res.ok)throw Error('manifest missing');
   const manifest=await res.json();
   const icons=await Promise.all(manifest.icons.map(async icon=>{
     const response=await fetch(new URL(icon.src,url));
     if(!response.ok)throw Error('icon missing');
     const img=await createImageBitmap(await response.blob());
     const size=[img.width,img.height];img.close();return size;
   }));
   return {scope:new URL(manifest.scope,url).pathname,start:new URL(manifest.start_url,url).pathname,display:manifest.display,icons};
 });
 expect(manifest.scope).toBe(new URL(page.url()).pathname);
 expect(manifest.start).toBe(manifest.scope);
 expect(manifest.display).toBe('standalone');
 expect(manifest.icons).toEqual([[192,192],[512,512]]);
});
test('multi-sheet cross-formulas, rename/reorder, history and offline migration',async({page,context})=>{
 await ready(page);const name=page.getByLabel('Worksheet name');
 await name.fill("Sales data");await page.getByRole('button',{name:'Add sheet'}).click();
 await expect(page.getByRole('button',{name:'Sales data',exact:true})).toHaveAttribute('aria-pressed','true');await edit(page,0,0,'7');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await edit(page,0,0,"='Sales data'!A1*3");await expect(cell(page,0,0)).toHaveText('21');
 await page.getByRole('button',{name:'Sales data',exact:true}).click();await edit(page,0,0,'9');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await expect(cell(page,0,0)).toHaveText('27');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('21');
 await page.getByRole('button',{name:'Redo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('27');
 await page.getByRole('button',{name:'Sales data',exact:true}).click();await name.fill("O'Brien");await page.getByRole('button',{name:'Rename sheet'}).click();
 await page.getByRole('button',{name:'Move left'}).click();await page.getByRole('button',{name:'Sheet1',exact:true}).click();
 await expect(cell(page,0,0)).toHaveText('27');await cell(page,0,0).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue("='O''Brien'!A1*3");
 await page.getByRole('button',{name:"O'Brien",exact:true}).click();page.once('dialog',d=>d.accept());
 await page.getByRole('button',{name:'Delete sheet'}).click();await expect(cell(page,0,0)).toHaveText('#REF!');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('27');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
 await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
 await context.setOffline(true);await page.reload();await expect(page.getByRole('button',{name:"O'Brien",exact:true})).toBeVisible();
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await expect(cell(page,0,0)).toHaveText('27');
});

test('v2 download reopens with stable sheet identities and malformed v2 is atomic',async({page})=>{
 await ready(page);await page.getByLabel('Worksheet name').fill('Data');await page.getByRole('button',{name:'Add sheet'}).click();await edit(page,0,0,'8');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await edit(page,0,1,'=Data!A1*2');
 const dlPromise=page.waitForEvent('download');await ribbon(page,'File');await page.getByRole('button',{name:'Download workbook'}).click();const dl=await dlPromise;
 const path=await dl.path();const {readFile}=await import('node:fs/promises');const json=JSON.parse(await readFile(path,'utf8'));
 expect(json.version).toBe(2);expect(json.sheets).toEqual([{id:1,name:'Sheet1',cells:[['B1','=Data!A1*2']]},{id:2,name:'Data',cells:[['A1','8']]}]);
 page.on('dialog',d=>d.accept());await ribbon(page,'File');await page.getByRole('button',{name:'New',exact:true}).click();
 await ribbon(page,'File');await page.locator('#import').setInputFiles(path);await expect(cell(page,0,1)).toHaveText('16');
 await ribbon(page,'File');await page.locator('#import').setInputFiles({name:'invalid.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify({version:2,sheets:[json.sheets[0],{...json.sheets[1],id:1}]}))});
 await expect(page.locator('#result')).toContainText('Unsupported workbook');await expect(cell(page,0,1)).toHaveText('16');
 await page.getByRole('button',{name:'Data',exact:true}).click();await expect(cell(page,0,0)).toHaveText('8');
});

test('worksheet grid has visible cell borders and practical dimensions',async({page})=>{
 await page.setViewportSize({width:1280,height:800});await ready(page);
 const sizes=await cell(page,0,0).evaluate(el=>{const s=getComputedStyle(el),r=el.getBoundingClientRect();return {width:r.width,height:r.height,right:s.borderRightWidth,bottom:s.borderBottomWidth,color:s.borderRightColor,style:s.borderRightStyle}});
 expect(sizes.width).toBe(128);expect(sizes.height).toBe(28);expect(sizes.right).toBe('1px');expect(sizes.bottom).toBe('1px');expect(sizes.style).toBe('solid');expect(sizes.color).toBe('rgb(180, 194, 187)');
 await expect(cell(page,0,0)).toHaveAttribute('aria-selected','true');
 await expect(page.locator('#grid thead th').nth(1)).toHaveText('A');
});

test('scrolling both axes reaches the entire logical sheet with bounded DOM',async({page})=>{
 await page.setViewportSize({width:1280,height:800});await ready(page);
 const viewport=page.locator('.sheet-scroll');
 await viewport.evaluate(el=>{el.scrollTop=2000;el.scrollLeft=2200;});
 await expect.poll(async()=>await page.locator('#grid tbody tr:first-child th').textContent()).not.toBe('1');
 await expect.poll(async()=>Number(await page.locator('#grid tbody tr:first-child th').textContent())).toBeGreaterThan(35);
 await expect.poll(async()=>Number(await page.locator('#grid tbody td').first().getAttribute('data-c'))).toBeGreaterThan(11);
 const first=page.locator('#grid tbody td').first();
 const r=Number(await first.getAttribute('data-r')),c=Number(await first.getAttribute('data-c'));
 await edit(page,r,c,'scrolled');await expect(cell(page,r,c)).toHaveText('scrolled');
 await viewport.evaluate(el=>{el.scrollTop=el.scrollHeight;el.scrollLeft=el.scrollWidth;});
 await expect(cell(page,1048575,16383)).toBeVisible();
 expect(await page.locator('#grid td[data-r]').count()).toBeLessThan(500);
 await edit(page,1048575,16383,'last');await expect(cell(page,1048575,16383)).toHaveText('last');
 await page.getByLabel('Go to cell').fill('A1');await page.getByRole('button',{name:'Go',exact:true}).click();
 await expect(cell(page,0,0)).toHaveAttribute('aria-selected','true');
 expect(await viewport.evaluate(el=>[el.scrollTop,el.scrollLeft])).toEqual([0,0]);
 await viewport.evaluate(el=>{el.scrollTop=2000;el.scrollLeft=2200;});
 await expect(cell(page,r,c)).toHaveText('scrolled');
});

test('arrow navigation follows the selected cell beyond the viewport',async({page})=>{
 await page.setViewportSize({width:800,height:600});await ready(page);
 await page.getByLabel('Go to cell').fill('L35');await page.getByRole('button',{name:'Go',exact:true}).click();
 await expect(cell(page,34,11)).toBeFocused();
 await page.keyboard.press('ArrowRight');await page.keyboard.press('ArrowDown');
 await expect(cell(page,35,12)).toBeFocused();await expect(page.getByLabel('Go to cell')).toHaveValue('M36');
 await page.setViewportSize({width:390,height:844});
 expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
 await page.getByLabel('Go to cell').fill('M36');await page.getByRole('button',{name:'Go',exact:true}).click();
 await expect(cell(page,35,12)).toBeFocused();
});

test('ranges select with shift, copy anchored formulas, paste and undo atomically',async({page})=>{
 await ready(page);await edit(page,0,0,'3');await edit(page,0,1,'=A1+$A$1');
 await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');
 await expect(cell(page,0,0)).toHaveAttribute('aria-selected','true');await expect(cell(page,0,1)).toHaveAttribute('aria-selected','true');
 await expect(page.locator('#selection')).toHaveText('A1:B1');
 const copy=await page.evaluate(()=>{
   const clipboardData=new DataTransfer();document.activeElement.dispatchEvent(new ClipboardEvent('copy',{clipboardData,bubbles:true,cancelable:true}));
   return Array.from(clipboardData.types).map(t=>[t,clipboardData.getData(t)]);
 });
 expect(copy.find(([t])=>t==='text/plain')[1]).toBe('3\t=A1+$A$1');
 await cell(page,1,0).click();
 await page.evaluate(data=>{const clipboardData=new DataTransfer();for(const [t,v] of data)clipboardData.setData(t,v);document.activeElement.dispatchEvent(new ClipboardEvent('paste',{clipboardData,bubbles:true,cancelable:true}));},copy);
 await expect(cell(page,1,0)).toHaveText('3');await expect(cell(page,1,1)).toHaveText('6');await cell(page,1,1).click();
 await expect(page.getByLabel('Cell input or formula')).toHaveValue('=A2+$A$1');
 await page.keyboard.press('Control+z');await expect(cell(page,1,0)).toHaveText('');await expect(cell(page,1,1)).toHaveText('');
 await page.keyboard.press('Control+y');await expect(cell(page,1,1)).toHaveText('6');
 await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowDown');await page.keyboard.press('Delete');
 await expect(cell(page,0,0)).toHaveText('');await expect(cell(page,1,0)).toHaveText('');
 await page.keyboard.press('Control+z');await expect(cell(page,0,0)).toHaveText('3');await expect(cell(page,1,0)).toHaveText('3');
});

test('external TSV pastes quoted multiline and Unicode as a single undo step',async({page})=>{
 await ready(page);await cell(page,0,0).click();
 await page.evaluate(()=>{const clipboardData=new DataTransfer();clipboardData.setData('text/plain','one\t"two\tthree"\r\n"line\n二"\t4');document.activeElement.dispatchEvent(new ClipboardEvent('paste',{clipboardData,bubbles:true,cancelable:true}));});
 await expect(cell(page,0,0)).toHaveText('one');await expect(cell(page,0,1)).toHaveText('two three');await expect(cell(page,1,0)).toHaveText('line 二');await expect(cell(page,1,1)).toHaveText('4');
 await page.keyboard.press('Control+z');await expect(cell(page,1,1)).toHaveText('');await expect(cell(page,0,0)).toHaveText('');
});

test('drag selection and fill handle translate relative formulas without modifying anchors',async({page})=>{
 await ready(page);await edit(page,0,0,'3');await edit(page,0,1,'=A1+$A$1');
 const source=await cell(page,0,0).boundingBox(),end=await cell(page,0,1).boundingBox();
 await page.mouse.move(source.x+source.width/2,source.y+source.height/2);await page.mouse.down();await page.mouse.move(end.x+end.width/2,end.y+end.height/2,{steps:5});await page.mouse.up();
 await expect(page.locator('#selection')).toHaveText('A1:B1');
 const target=await cell(page,2,1).boundingBox();
 await page.mouse.move(end.x+end.width-4,end.y+end.height-4);await page.mouse.down();await page.mouse.move(target.x+target.width/2,target.y+target.height/2,{steps:10});await page.mouse.up();
 await expect(cell(page,1,0)).toHaveText('3');await expect(cell(page,2,1)).toHaveText('6');await cell(page,2,1).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('=A3+$A$1');
 await page.keyboard.press('Control+z');await expect(cell(page,1,0)).toHaveText('');await expect(cell(page,2,1)).toHaveText('');
});

test('real keyboard copy and paste retains the original relative reference origin',async({page,context})=>{
 await context.grantPermissions(['clipboard-read','clipboard-write']);
 await ready(page);await edit(page,0,0,'3');await edit(page,0,1,'=A1+$A$1');
 await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');
 await page.keyboard.press('Control+c');await expect(page.locator('#result')).toHaveText('Copied range.');
 await cell(page,2,0).click();await page.keyboard.press('Control+v');
 await expect(cell(page,2,1)).toHaveText('6');await cell(page,2,1).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('=A3+$A$1');
});

test('insert and delete axes preserve cross-sheet formulas and support undo',async({page})=>{
 await ready(page);await edit(page,0,0,'5');await edit(page,1,0,'8');await edit(page,0,2,'=SUM($A$1:A2)');
 await page.getByLabel('Worksheet name').fill('Analysis');await page.getByRole('button',{name:'Add sheet'}).click();await edit(page,0,0,'=SUM(Sheet1!$A$1:A2)');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await cell(page,1,0).click();await ribbon(page,'Edit');await page.getByRole('button',{name:'Insert row',exact:true}).click();
 await expect(cell(page,1,0)).toHaveText('');await expect(cell(page,2,0)).toHaveText('8');await expect(cell(page,0,2)).toHaveText('13');
 await cell(page,0,0).click();await ribbon(page,'Edit');await page.getByRole('button',{name:'Insert column',exact:true}).click();await expect(cell(page,0,1)).toHaveText('5');
 await page.getByRole('button',{name:'Analysis',exact:true}).click();await cell(page,0,0).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('=SUM(Sheet1!$B$1:B3)');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await cell(page,0,1).click();await ribbon(page,'Edit');await page.getByRole('button',{name:'Delete column',exact:true}).click();
 await page.getByRole('button',{name:'Analysis',exact:true}).click();await expect(cell(page,0,0)).toHaveText('#REF!');await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('13');
});

test('range formatting and resized columns survive undo, worksheet changes and offline reload',async({page,context})=>{
 await ready(page);await edit(page,0,0,'0.25');await edit(page,0,1,'=A1*2');
 await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');
 await ribbon(page,'Format');await page.getByRole('button',{name:'Bold',exact:false}).click();
 await ribbon(page,'Format');await page.getByLabel('Number format').selectOption('3');
 await expect(cell(page,0,0)).toHaveText('25.00%');await expect(cell(page,0,1)).toHaveText('50.00%');
 await expect(cell(page,0,1)).toHaveCSS('font-weight','700');
 await ribbon(page,'Format');await page.locator('#format-bg').fill('#fcd34d');
 await expect(cell(page,0,0)).toHaveCSS('background-color','rgb(252, 211, 77)');
 await ribbon(page,'Format');await page.getByLabel('Align').selectOption('2');await expect(cell(page,0,0)).toHaveCSS('text-align','center');
 await cell(page,0,0).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('0.25');
 await ribbon(page,'Format');await page.getByLabel('Column width').fill('220');await ribbon(page,'Format');await page.getByRole('button',{name:'Resize',exact:true}).click();
 await expect(cell(page,0,0)).toHaveCSS('width','220px');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('width','128px');
 await page.getByRole('button',{name:'Redo',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('width','220px');
 await page.getByLabel('Worksheet name').fill('Other');await page.getByRole('button',{name:'Add sheet'}).click();await expect(cell(page,0,0)).toHaveCSS('width','128px');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('width','220px');await expect(cell(page,0,1)).toHaveText('50.00%');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#result')).toContainText('saved locally');
 expect((await savedSnapshot(page)).version).toBe(3);
 await page.waitForFunction(async()=>!!navigator.serviceWorker?.controller);
 await page.waitForFunction(()=>document.querySelector('#runtime').textContent.includes('Offline ready'));
 await context.setOffline(true);await page.reload();await ready(page);
 await expect(cell(page,0,0)).toHaveCSS('width','220px');await expect(cell(page,0,0)).toHaveCSS('background-color','rgb(252, 211, 77)');await expect(cell(page,0,1)).toHaveText('50.00%');
});
test('header resize and formatted far-away selection preserve bounded grid',async({page})=>{
 await ready(page);const header=page.locator('th[data-column="0"]');const rect=await header.boundingBox();
 await page.mouse.move(rect.x+rect.width-3,rect.y+rect.height/2);await page.mouse.down();await page.mouse.move(rect.x+rect.width+57,rect.y+rect.height/2,{steps:5});await page.mouse.up();
 await expect(cell(page,0,0)).toHaveCSS('width','188px');
 await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();
 await expect(cell(page,1048575,16383)).toBeVisible();
 await ribbon(page,'Format');await page.getByLabel('Column width').fill('300');await ribbon(page,'Format');await page.getByRole('button',{name:'Resize',exact:true}).click();await expect(cell(page,1048575,16383)).toHaveCSS('width','300px');
 await page.getByLabel('Go to cell').fill('A1');await page.getByRole('button',{name:'Go',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('width','188px');
});

test('styled clipboard and wrapping geometry are atomic with undo',async({page,context})=>{
 await context.grantPermissions(['clipboard-read','clipboard-write']);
 await ready(page);await edit(page,0,0,'Long text that should wrap into multiple lines');
 await cell(page,0,0).click();await ribbon(page,'Format');await page.getByRole('button',{name:'Wrap',exact:true}).click();
 await expect(cell(page,0,0)).toHaveCSS('height','62px');await expect(cell(page,0,0).locator('.cell-value')).toHaveCSS('white-space','pre-wrap');
 await ribbon(page,'Format');await page.locator('#format-bg').fill('#fcd34d');await cell(page,0,0).click();await page.keyboard.press('Control+c');
 await cell(page,1,0).click();await page.keyboard.press('Control+v');
 await expect(cell(page,1,0)).toHaveText('Long text that should wrap into multiple lines');await expect(cell(page,1,0)).toHaveCSS('background-color','rgb(252, 211, 77)');await expect(cell(page,1,0)).toHaveCSS('height','62px');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,1,0)).toHaveText('');await expect(cell(page,1,0)).toHaveCSS('height','28px');
});

test('conditional formatting reacts to a changed formula and survives save',async({page})=>{
 await ready(page);await edit(page,0,0,'5');await edit(page,0,1,'=A1*2');
 await cell(page,0,1).click();await ribbon(page,'Format');await page.getByLabel('Threshold').fill('8');
 await ribbon(page,'Format');await page.locator('#condition-color').fill('#ff8800');await ribbon(page,'Format');await page.getByRole('button',{name:'Add rule',exact:true}).click();
 await expect(cell(page,0,1)).toHaveCSS('background-color','rgb(255, 136, 0)');
 await edit(page,0,0,'2');await expect(cell(page,0,1)).toHaveCSS('background-color','rgba(0, 0, 0, 0)');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,1)).toHaveCSS('background-color','rgb(255, 136, 0)');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await expect(cell(page,0,1)).toHaveCSS('background-color','rgb(255, 136, 0)');
 await cell(page,0,1).click();await ribbon(page,'Format');await page.getByRole('button',{name:'Clear rules',exact:true}).click();await cell(page,0,0).click();await expect(cell(page,0,1)).toHaveCSS('background-color','rgba(0, 0, 0, 0)');
});

test('merged cells preserve visible title, keyboard focus, clipboard and save',async({page,context})=>{
 await context.grantPermissions(['clipboard-read','clipboard-write']);await ready(page);
 await edit(page,0,0,'Budget');await edit(page,0,1,'Keep me');await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');
 await ribbon(page,'Format');await page.getByRole('button',{name:'Merge cells',exact:true}).click();await expect(page.locator('#result')).toContainText('Cannot merge');await expect(cell(page,0,1)).toHaveText('Keep me');
 await cell(page,0,1).click();await page.keyboard.press('Delete');await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');await page.keyboard.press('Shift+ArrowDown');
 await ribbon(page,'Format');await page.getByRole('button',{name:'Merge cells',exact:true}).click();await expect(cell(page,0,0)).toHaveAttribute('colspan','2');await expect(cell(page,0,0)).toHaveAttribute('rowspan','2');await expect(cell(page,0,1)).toHaveCount(0);await expect(cell(page,0,0)).toHaveText('Budget');
 await page.keyboard.press('ArrowRight');await expect(cell(page,0,2)).toBeFocused();
 await cell(page,0,0).click();await page.keyboard.press('Control+c');await cell(page,3,0).click();await page.keyboard.press('Control+v');
 await expect(cell(page,3,0)).toHaveAttribute('colspan','2');await expect(cell(page,3,0)).toHaveText('Budget');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await expect(cell(page,3,0)).toHaveAttribute('rowspan','2');
 await cell(page,3,0).click();await ribbon(page,'Format');await page.getByRole('button',{name:'Unmerge',exact:true}).click();await expect(cell(page,3,1)).toBeVisible();await expect(cell(page,3,0)).toHaveText('Budget');
});
test('cross-sheet cut moves dependent formulas and supports undo',async({page,context})=>{
 await context.grantPermissions(['clipboard-read','clipboard-write']);await ready(page);
 await edit(page,0,0,'7');await edit(page,1,0,'=A1*B1');await edit(page,0,1,'3');await edit(page,0,2,'=SUM(A1:A2)');
 await page.getByLabel('Worksheet name').fill("O'Brien");await page.getByRole('button',{name:'Add sheet'}).click();
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowDown');await page.keyboard.press('Control+x');
 await page.getByRole('button',{name:"O'Brien",exact:true}).click();await cell(page,1,1).click();await page.keyboard.press('Control+v');
 await expect(cell(page,1,1)).toHaveText('7');await expect(cell(page,2,1)).toHaveText('21');
 await cell(page,2,1).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue("=B2*'Sheet1'!B1");
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await expect(cell(page,0,0)).toHaveText('');await expect(cell(page,0,2)).toHaveText('28');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('7');await expect(cell(page,1,0)).toHaveText('21');
});

test('typed formulas, lookup, conditions, date and autocomplete use the shared engine',async({page})=>{
 await ready(page);await edit(page,0,0,'fruit');await edit(page,1,0,'veg');await edit(page,0,1,'4');await edit(page,1,1,'9');
 await edit(page,0,2,'=SUMIF(A1:A2,"veg",B1:B2)');await expect(cell(page,0,2)).toHaveText('9');
 await edit(page,1,2,'=IF(C1>8,"high","low")');await expect(cell(page,1,2)).toHaveText('high');
 await edit(page,2,2,'=XLOOKUP("FRUIT",A1:A2,B1:B2)');await expect(cell(page,2,2)).toHaveText('4');
 await cell(page,3,2).click();const formula=page.getByLabel('Cell input or formula');await formula.fill('=COU');
 await expect(page.getByRole('option',{name:'COUNT(',exact:true})).toBeVisible();await formula.press('ArrowDown');await formula.press('Tab');await expect(formula).toHaveValue('=COUNTIF(');
 await formula.press('End');await formula.pressSequentially('B1:B2,">5")');await formula.press('Enter');await expect(cell(page,3,2)).toHaveText('1');
 await edit(page,4,2,'=DATE(2024,2,29)');await ribbon(page,'Format');await page.getByLabel('Number format').selectOption('4');await expect(cell(page,4,2)).toHaveText('2024-02-29');
});

test('sorting, filtering, and literal find/replace operate on the shared workbook',async({page})=>{
 await ready(page);for(const [r,c,v] of [[0,0,'Name'],[0,1,'Group'],[1,0,'Zed'],[1,1,'No'],[2,0,'Ana'],[2,1,'Yes'],[3,0,'Ben'],[3,1,'No']])await edit(page,r,c,v);
 await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');for(let i=0;i<3;i++)await page.keyboard.press('Shift+ArrowDown');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Sort ↑',exact:true}).click();await expect(cell(page,1,0)).toHaveText('Ana');await expect(cell(page,2,0)).toHaveText('Ben');await expect(cell(page,3,0)).toHaveText('Zed');
 await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');for(let i=0;i<3;i++)await page.keyboard.press('Shift+ArrowDown');
 await ribbon(page,'Data');await page.getByLabel('Key column').fill('B');await ribbon(page,'Data');await page.getByLabel('Filter equals').fill('No');await ribbon(page,'Data');await page.getByRole('button',{name:'Filter selection',exact:true}).click();
 await expect(cell(page,1,0)).toHaveCount(0);await expect(cell(page,2,0)).toHaveText('Ben');await expect(cell(page,3,0)).toHaveText('Zed');
 await cell(page,0,0).click();await page.keyboard.press('ArrowDown');await expect(cell(page,2,0)).toBeFocused();
 await ribbon(page,'Data');await page.getByRole('button',{name:'Clear filter',exact:true}).click();await expect(cell(page,1,0)).toHaveText('Ana');
 await ribbon(page,'Data');await page.getByLabel('Find',{exact:true}).fill('zed');await ribbon(page,'Data');await page.getByRole('button',{name:'Find next',exact:true}).click();await expect(cell(page,3,0)).toBeFocused();
 await ribbon(page,'Data');await page.getByLabel('Replace',{exact:true}).fill('Zoe');await ribbon(page,'Data');await page.getByRole('button',{name:'Replace all',exact:true}).click();await expect(cell(page,3,0)).toHaveText('Zoe');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,3,0)).toHaveText('Zed');
});
test('freeze panes keep headers in view even at the far edge and survive offline save',async({page})=>{
 await ready(page);await edit(page,0,0,'Pinned');await edit(page,0,1,'Heading');await edit(page,1,0,'Key');
 await cell(page,1,1).click();await ribbon(page,'Data');await page.getByRole('button',{name:'Freeze panes',exact:true}).click();
 await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();
 await expect(cell(page,0,0)).toBeVisible();await expect(cell(page,0,0)).toHaveText('Pinned');await expect(cell(page,1048575,16383)).toBeVisible();
 await expect(cell(page,0,16383)).toBeVisible();await expect(cell(page,1048575,0)).toBeVisible();
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
 await page.reload();await ready(page);await page.getByLabel('Go to cell').fill('L300');await page.getByRole('button',{name:'Go',exact:true}).click();await expect(cell(page,0,0)).toBeVisible();await expect(cell(page,299,11)).toBeVisible();
 await ribbon(page,'Data');await page.getByRole('button',{name:'Unfreeze',exact:true}).click();await expect(cell(page,0,0)).toHaveCount(0);
});
test('validation dropdown rejects invalid direct entry and roundtrips',async({page})=>{
 await ready(page);await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowDown');
 await ribbon(page,'Data');await page.getByLabel('Validation list').fill('Yes, No');await ribbon(page,'Data');await page.getByRole('button',{name:'Add dropdown',exact:true}).click();
 await cell(page,0,0).click();await page.getByLabel('Allowed value').selectOption('Yes');await expect(cell(page,0,0)).toHaveText('Yes');
 await cell(page,1,0).click();await page.getByLabel('Cell input or formula').fill('invalid');await page.getByRole('button',{name:'Apply',exact:true}).click();await expect(cell(page,1,0)).toHaveText('');
 await page.getByLabel('Allowed value').selectOption('No');await expect(cell(page,1,0)).toHaveText('No');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await cell(page,1,0).click();await expect(page.getByLabel('Allowed value')).toHaveValue('No');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Clear validation',exact:true}).click();await expect(page.getByLabel('Allowed value')).not.toBeVisible();
});

test('filter hides rows dynamically after edit and stops safely at the formula budget',async({page})=>{
 await ready(page);await edit(page,0,0,'group');await edit(page,1,0,'Yes');await edit(page,2,0,'No');
 await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowDown');await page.keyboard.press('Shift+ArrowDown');
 await ribbon(page,'Data');await page.getByLabel('Filter equals').fill('Yes');await ribbon(page,'Data');await page.getByRole('button',{name:'Filter selection',exact:true}).click();await expect(cell(page,2,0)).toHaveCount(0);await expect(page.locator('#filter-count')).toHaveText('1 hidden');
 await edit(page,1,0,'=SUM(A1:XFD1048576)');await expect(page.locator('#filter-count')).toHaveText('Filter paused');await expect(page.locator('#result')).toContainText('Filter paused');await expect(cell(page,2,0)).toHaveText('No');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(page.locator('#filter-count')).toHaveText('1 hidden');await expect(cell(page,2,0)).toHaveCount(0);
});

test('all six chart types stay live, editable and stored with the workbook',async({page,context})=>{
 await ready(page);for(const [r,c,v] of [[0,0,'Quarter'],[0,1,'Sales'],[1,0,'1'],[1,1,'5'],[2,0,'2'],[2,1,'=B2*2']])await edit(page,r,c,v);
 await page.getByLabel('Chart title').fill('Sales chart');await page.getByLabel('Source range').fill('A1:B3');await page.getByRole('button',{name:'Add chart',exact:true}).click();
 const chart=page.locator('.chart-card');await expect(chart).toHaveCount(1);await expect(chart.locator('rect[data-value="10"]')).toHaveCount(1);
 for(const [kind,selector] of [[1,'rect'],[2,'circle'],[3,'path'],[4,'circle'],[5,'circle']]){await page.getByLabel('Chart type').selectOption(String(kind));await page.getByRole('button',{name:'Update chart',exact:true}).click();await expect(chart).toHaveAttribute('data-kind',String(kind));await expect(chart.locator(selector+'[data-value="10"]')).toHaveCount(1);}
 await expect(chart.locator('path[data-area="true"]')).toHaveCount(1);
 await edit(page,1,1,'7');await expect(chart.locator('circle[data-value="14"]')).toHaveCount(1);
 await chart.getByText('View chart data').click();await expect(chart.locator('table')).toContainText('14');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await context.setOffline(true);await page.reload();await expect(chart.locator('circle[data-value="14"]')).toHaveCount(1);
 await chart.getByRole('button',{name:'Edit chart'}).click();await page.getByRole('button',{name:'Remove chart',exact:true}).click();await expect(chart).toHaveCount(0);
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(chart).toHaveCount(1);
});
test('stacked column and bar charts preserve positive and negative stacks across edits and XLSX',async({page})=>{
 await ready(page);
 for(const [r,c,v] of [[0,0,'Month'],[0,1,'A'],[0,2,'B'],[1,0,'Jan'],[1,1,'10'],[1,2,'20'],[2,0,'Feb'],[2,1,'-5'],[2,2,'-15'],[3,0,'Mar'],[3,1,'8'],[3,2,'-10']])await edit(page,r,c,v);
 await page.getByLabel('Chart title').fill('Stacked report');await page.getByLabel('Source range').fill('A1:C4');await page.getByLabel('Chart type').selectOption('6');await page.getByRole('button',{name:'Add chart',exact:true}).click();
 const chart=page.locator('.chart-card');await expect(chart).toHaveAttribute('data-kind','6');
 await expect(chart.locator('rect[data-value="20"]')).toHaveAttribute('data-stack-start','0.5');await expect(chart.locator('rect[data-value="20"]')).toHaveAttribute('data-stack-end','1.5');
 await expect(chart.locator('rect[data-value="-15"]')).toHaveAttribute('data-stack-start','-0.25');await expect(chart.locator('rect[data-value="-10"]')).toHaveAttribute('data-stack-start','0');
 await page.getByLabel('Chart type').selectOption('7');await page.getByRole('button',{name:'Update chart',exact:true}).click();await expect(chart).toHaveAttribute('data-kind','7');
 await edit(page,1,1,'5');await expect(chart.locator('rect[data-value="20"]')).toHaveAttribute('data-stack-start','0.25');
 await ribbon(page,'File');const [download]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);await page.locator('#xlsx-import').setInputFiles(await download.path());
 await expect(chart).toHaveAttribute('data-kind','7');await expect(chart.locator('rect[data-value="-15"]')).toHaveAttribute('data-stack-end','-1');
});

test('household budget and sales dashboard examples are complete interactive workbooks',async({page})=>{
 await ready(page);await ribbon(page,'File');await page.getByRole('button',{name:'Household budget',exact:true}).click();await expect(cell(page,0,0)).toHaveText('January household budget');await expect(page.locator('.chart-card')).toHaveCount(2);
 await expect(cell(page,8,4)).toHaveText('Over budget');await page.getByRole('button',{name:'Transactions',exact:true}).click();
 await cell(page,1,1).click();await expect(page.getByLabel('Allowed value')).toHaveValue('Rent');
 await edit(page,1,2,'1500');await page.getByRole('button',{name:'Budget',exact:true}).click();await expect(cell(page,3,2)).toHaveText('$1500.00');await expect(cell(page,3,3)).toHaveText('$-100.00');
 page.once('dialog',d=>d.accept());await ribbon(page,'File');await page.getByRole('button',{name:'Sales dashboard',exact:true}).click();await expect(cell(page,0,0)).toHaveText('Quarterly sales dashboard');await expect(page.locator('.chart-card')).toHaveCount(2);
 await expect(cell(page,3,1)).toHaveText('$1350.00');await page.getByRole('button',{name:'Orders',exact:true}).click();await edit(page,1,2,'20');await page.getByRole('button',{name:'Dashboard',exact:true}).click();await expect(cell(page,3,1)).toHaveText('$1386.00');
});

test('plain XLSX export and reimport preserve cross-sheet formulas and reject bad files',async({page})=>{
 await ready(page);await edit(page,0,0,'7');await page.getByLabel('Worksheet name').fill('Data');await page.getByRole('button',{name:'Add sheet'}).click();await edit(page,0,0,'=Sheet1!A1*3');await edit(page,1,0,"'=literal");
 const pending=page.waitForEvent('download');await ribbon(page,'File');await page.getByRole('button',{name:'Download XLSX'}).click();const dl=await pending;const path=await dl.path();
 const {readFile}=await import('node:fs/promises');expect((await readFile(path)).subarray(0,2).toString()).toBe('PK');
 page.on('dialog',d=>d.accept());await ribbon(page,'File');await page.getByRole('button',{name:'New',exact:true}).click();await ribbon(page,'File');await page.locator('#xlsx-import').setInputFiles(path);
 await expect(page.locator('#result')).toContainText('Imported');await page.getByRole('button',{name:'Data',exact:true}).click();await expect(cell(page,0,0)).toHaveText('21');await expect(cell(page,1,0)).toHaveText('=literal');
 await ribbon(page,'File');await page.locator('#xlsx-import').setInputFiles({name:'bad.xlsx',mimeType:'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',buffer:Buffer.from('bad')});await expect(page.locator('#result')).toContainText('Invalid XLSX package');await expect(cell(page,0,0)).toHaveText('21');
});

test('XLSX household budget retains formatting, live charts and validated multi-sheet formulas',async({page})=>{
 await ready(page);await ribbon(page,'File');await page.getByRole('button',{name:'Household budget',exact:true}).click();
 const pending=page.waitForEvent('download');await ribbon(page,'File');await page.getByRole('button',{name:'Download XLSX'}).click();const dl=await pending;const path=await dl.path();
 page.on('dialog',d=>d.accept());await ribbon(page,'File');await page.getByRole('button',{name:'New',exact:true}).click();await ribbon(page,'File');await page.locator('#xlsx-import').setInputFiles(path);
 await expect(page.locator('#result')).toContainText('Imported');await expect(cell(page,0,0)).toHaveText('January household budget');
 await expect(page.locator('.chart-card')).toHaveCount(2);await expect(cell(page,8,4)).toHaveText('Over budget');
 await page.getByRole('button',{name:'Transactions',exact:true}).click();await cell(page,1,1).click();await expect(page.getByLabel('Allowed value')).toHaveValue('Rent');
 await edit(page,1,2,'1500');await page.getByRole('button',{name:'Budget',exact:true}).click();await expect(cell(page,3,2)).toHaveText('$1500.00');await expect(cell(page,3,3)).toHaveText('$-100.00');
});

test('ribbon tabs keep a useful sheet above the fold and preserve range selection',async({page})=>{
 await page.setViewportSize({width:390,height:844});await ready(page);
 await expect(page.getByRole('tabpanel',{name:'File'})).toBeVisible();
 await expect(page.getByRole('tabpanel',{name:'Format'})).toBeHidden();
 await edit(page,0,0,'7');await cell(page,0,0).click();await page.keyboard.press('Shift+ArrowRight');
 await ribbon(page,'Format');await expect(cell(page,0,0)).toHaveAttribute('aria-selected','true');await expect(cell(page,0,1)).toHaveAttribute('aria-selected','true');
 await page.getByRole('button',{name:'Bold',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('font-weight','700');
 await page.getByRole('tab',{name:'Format'}).focus();await page.keyboard.press('ArrowRight');await expect(page.getByRole('tab',{name:'Data'})).toBeFocused();await expect(page.getByRole('tabpanel',{name:'Data'})).toBeVisible();
 await expect(page.getByRole('tabpanel',{name:'Format'})).toBeHidden();await page.keyboard.press('Home');await expect(page.getByRole('tab',{name:'File'})).toBeFocused();await expect(page.getByRole('tabpanel',{name:'File'})).toBeVisible();
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('font-weight','400');
 await expect(cell(page,0,0)).toBeInViewport();expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test('touch-friendly address range and edit ribbon copy, cut, paste and clear without keyboard shortcuts',async({browser,baseURL})=>{
 const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true,baseURL});
 try{
   await ready(page);
   await cell(page,0,0).tap();await page.getByLabel('Cell input or formula').fill('4');await page.getByRole('button',{name:'Apply'}).tap();
   await edit(page,0,1,'=A1*2');
   await page.getByLabel('Go to cell').fill('B1:A1');await page.getByRole('button',{name:'Go',exact:true}).tap();
   await expect(cell(page,0,0)).toHaveAttribute('aria-selected','true');await expect(cell(page,0,1)).toHaveAttribute('aria-selected','true');
   await ribbon(page,'Edit');await page.getByRole('button',{name:'Copy range',exact:true}).tap();
   await page.getByLabel('Go to cell').fill('A3');await page.getByRole('button',{name:'Go',exact:true}).tap();await page.getByRole('button',{name:'Paste copied range'}).tap();
   await expect(cell(page,2,0)).toHaveText('4');await expect(cell(page,2,1)).toHaveText('8');
   await page.getByRole('button',{name:'Cut range',exact:true}).tap();await page.getByLabel('Go to cell').fill('A5');await page.getByRole('button',{name:'Go',exact:true}).tap();
   await page.getByRole('button',{name:'Paste copied range'}).tap();await expect(cell(page,2,0)).toHaveText('');await expect(cell(page,4,0)).toHaveText('4');
   await page.getByRole('button',{name:'Clear contents'}).tap();await expect(cell(page,4,0)).toHaveText('');await expect(cell(page,4,1)).toHaveText('');
   await page.getByRole('button',{name:'Undo',exact:true}).tap();await expect(cell(page,4,0)).toHaveText('4');
   await page.getByLabel('Go to cell').fill('A1:XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).tap();await expect(page.locator('#result')).toContainText('Range exceeds');
 }finally{await page.close();}
});

test('advanced formulas and named ranges persist across save, reload and XLSX interchange',async({page})=>{
 await ready(page);await edit(page,0,0,'West');await edit(page,1,0,'East');await edit(page,0,1,'4');await edit(page,1,1,'6');
 await page.getByLabel('Go to cell').fill('B1:B2');await page.getByRole('button',{name:'Go',exact:true}).click();
 await ribbon(page,'Data');await page.getByRole('button',{name:'Name manager',exact:true}).click();
 await page.getByLabel('Range name').fill('Revenue');await page.getByRole('button',{name:'Define name',exact:true}).click();
 await expect(page.getByRole('dialog').getByText('Defined Revenue.')).toBeVisible();
 await page.getByRole('button',{name:'Close',exact:true}).click();
 await edit(page,0,2,'=LET(total,SUM(Revenue),total*2)');await expect(cell(page,0,2)).toHaveText('20');
 await edit(page,1,2,'=SUMIFS(Revenue,A1:A2,"West")');await expect(cell(page,1,2)).toHaveText('4');
 await edit(page,2,2,'=INDEX(Revenue,MATCH("East",A1:A2,0))');await expect(cell(page,2,2)).toHaveText('6');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);
 await expect(cell(page,0,2)).toHaveText('20');
 await ribbon(page,'File');
 const [download]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);
 const path=await download.path();await page.locator('#xlsx-import').setInputFiles(path);
 await expect(cell(page,0,2)).toHaveText('20');await expect(cell(page,2,2)).toHaveText('6');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Name manager',exact:true}).click();
 await expect(page.getByRole('dialog').getByText('Sheet1!B1:B2',{exact:true})).toBeVisible();
 await page.getByRole('button',{name:'Delete Revenue',exact:true}).click();await page.getByRole('button',{name:'Close',exact:true}).click();
 await expect(cell(page,0,2)).toHaveText('#REF!');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,2)).toHaveText('20');
});

test('structured tables support expansion totals styling and XLSX round trip',async({page})=>{
 await ready(page);for(const [r,c,v] of [[0,0,'Region'],[0,1,'Revenue'],[1,0,'West'],[1,1,'8']])await edit(page,r,c,v);
 await page.getByLabel('Go to cell').fill('A1:B2');await page.getByRole('button',{name:'Go',exact:true}).click();
 await ribbon(page,'Data');await page.getByRole('button',{name:'Tables',exact:true}).click();
 await page.getByLabel('Table name').fill('Sales');await page.getByRole('button',{name:'Create table',exact:true}).click();
 await expect(page.getByRole('dialog').getByText('Created Sales.')).toBeVisible();await page.getByRole('button',{name:'Close',exact:true}).click();
 await edit(page,2,0,'East');await edit(page,2,1,'12');await edit(page,0,3,'=SUM(Sales[Revenue])');
 await expect(cell(page,0,3)).toHaveText('20');await expect(cell(page,0,0)).toHaveCSS('background-color','rgb(214, 233, 227)');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Tables',exact:true}).click();await page.getByRole('button',{name:'Totals row Sales'}).click();await page.getByRole('button',{name:'Close',exact:true}).click();
 await expect(cell(page,3,1)).toHaveText('20');
 await ribbon(page,'File');const [download]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);
 await page.locator('#xlsx-import').setInputFiles(await download.path());await expect(cell(page,3,1)).toHaveText('20');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await expect(cell(page,0,3)).toHaveText('20');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Tables',exact:true}).click();await expect(page.getByRole('dialog').getByText('Sheet1!A1:B3 + totals')).toBeVisible();
 await page.getByRole('button',{name:'Add row Sales'}).click();await page.getByRole('button',{name:'Close',exact:true}).click();
 await edit(page,3,1,'5');await expect(cell(page,4,1)).toHaveText('25');await expect(cell(page,0,3)).toHaveText('25');
});

test('pivot worksheet groups and filters recalculate with live chart and save',async({page})=>{
 await ready(page);
 for(const [r,c,v] of [[0,0,'Region'],[0,1,'Month'],[0,2,'Revenue'],[1,0,'East'],[1,1,'Jan'],[1,2,'4'],[2,0,'West'],[2,1,'Jan'],[2,2,'8'],[3,0,'East'],[3,1,'Feb'],[3,2,'6']])await edit(page,r,c,v);
 await page.getByLabel('Go to cell').fill('A1:C4');await page.getByRole('button',{name:'Go',exact:true}).click();
 await page.locator('#pivot-workspace summary').click();await page.locator('#pivot-use-selection').click();
 await page.getByLabel('Pivot name').fill('Sales pivot');await page.getByLabel('Column group (optional)').fill('B');await page.locator('#pivot-save').click();
 await expect(page.locator('#pivot-result tfoot')).toContainText('18');
 await expect(page.locator('#pivot-chart svg')).toBeVisible();
 await expect(page.locator('#pivot-result tbody')).toContainText('East');
 await page.getByLabel('Report row order').selectOption('asc');await expect(page.locator('#pivot-result tbody tr').first()).toContainText('West');
 await page.getByLabel('Show values').selectOption('share');await expect(page.locator('#pivot-result tfoot')).toContainText('100.0%');
 await expect(page.locator('#pivot-result tbody tr').first()).toContainText('44.4%');
 await page.getByLabel('Show values').selectOption('raw');await page.getByLabel('Report row order').selectOption('label');
 await page.getByLabel('Filter column (optional)').fill('B');await page.getByLabel('Filter value',{exact:true}).fill('Jan');await page.locator('#pivot-save').click();
 await expect(page.locator('#pivot-result tfoot')).toContainText('12');
 await edit(page,2,2,'10');await expect(page.locator('#pivot-result tfoot')).toContainText('14');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);
 await page.locator('#pivot-workspace summary').click();await expect(page.locator('#pivot-result tfoot')).toContainText('14');
 await page.getByLabel('Go to cell').fill('E1');await page.getByRole('button',{name:'Go',exact:true}).click();
 await page.locator('#pivot-materialize').click();await expect(cell(page,1,4)).toHaveText('East');
});

test('native XLSX pivot survives interchange and recalculates from source',async({page})=>{
 await ready(page);
 for(const [r,c,v] of [[0,0,'Region'],[0,1,'Amount'],[1,0,'West'],[1,1,'12'],[2,0,'West'],[2,1,'40'],[3,0,'East'],[3,1,'19']])await edit(page,r,c,v);
 await page.getByLabel('Go to cell').fill('A1:B4');await page.getByRole('button',{name:'Go',exact:true}).click();
 await page.locator('#pivot-workspace summary').click();await page.locator('#pivot-use-selection').click();
 await page.getByLabel('Pivot name').fill('Revenue');await page.locator('#pivot-value').fill('B');await page.locator('#pivot-save').click();
 await expect(page.locator('#pivot-result tfoot')).toContainText('71');
 await ribbon(page,'File');const [dl]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);
 await page.locator('#xlsx-import').setInputFiles(await dl.path());
 await expect(page.locator('#pivot-selected')).toHaveValue('Revenue');
 await expect(page.locator('#pivot-result tfoot')).toContainText('71');
 await edit(page,1,1,'20');await expect(page.locator('#pivot-result tfoot')).toContainText('79');
});

test('dynamic FILTER spill tracks table expansion collisions undo and offline save',async({page,context})=>{
 await ready(page);
 for(const [r,c,v] of [[0,0,'Region'],[0,1,'Revenue'],[1,0,'West'],[1,1,'12'],[2,0,'East'],[2,1,'33'],[3,0,'West'],[3,1,'40']])await edit(page,r,c,v);
 await page.getByLabel('Go to cell').fill('A1:B4');await page.getByRole('button',{name:'Go',exact:true}).click();
 await ribbon(page,'Data');await page.getByRole('button',{name:'Tables',exact:true}).click();await page.getByLabel('Table name').fill('Sales');await page.getByRole('button',{name:'Create table',exact:true}).click();await page.getByRole('button',{name:'Close',exact:true}).click();
 await edit(page,3,4,'protected');await edit(page,1,4,'=FILTER(Sales[Revenue],Sales[Region]="West")');
 await expect(cell(page,2,4)).toHaveText('40');await expect(cell(page,2,4)).toHaveAttribute('aria-readonly','true');
 await edit(page,4,0,'West');await edit(page,4,1,'19');await expect(cell(page,1,4)).toHaveText('#SPILL!');await expect(cell(page,3,4)).toHaveText('protected');
 // undo the value and the row expansion, then redo both
 await page.getByRole('button',{name:'Undo',exact:true}).click();await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,2,4)).toHaveText('40');
 await page.getByRole('button',{name:'Redo',exact:true}).click();await page.getByRole('button',{name:'Redo',exact:true}).click();
 await edit(page,3,4,'');await expect(cell(page,3,4)).toHaveText('19');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});await context.setOffline(true);await page.reload();await ready(page);
 await expect(cell(page,3,4)).toHaveText('19');await cell(page,3,4).click();await expect(page.getByLabel('Cell input or formula',{exact:true})).toHaveAttribute('readonly','');
});

test('advanced data tools sort, compact, split and filter with undo and XLSX persistence',async({page})=>{
 await ready(page);for(const [r,c,v] of [[0,0,'Region'],[0,1,'Revenue'],[1,0,'West'],[1,1,'15'],[2,0,'East'],[2,1,'20'],[3,0,'West'],[3,1,'30'],[4,0,'West'],[4,1,'30']])await edit(page,r,c,v);
 const range=async(value)=>{await page.getByLabel('Go to cell').fill(value);await page.getByRole('button',{name:'Go',exact:true}).click();};
 const advanced=async()=>{await ribbon(page,'Data');await page.getByRole('button',{name:'Advanced data'}).click();};
 await range('A1:B5');await advanced();await page.getByLabel('Sort keys').fill('A asc, B desc');await page.getByRole('button',{name:'Sort by keys'}).click();
 await expect(cell(page,1,0)).toHaveText('East');await expect(cell(page,2,1)).toHaveText('30');await expect(cell(page,4,1)).toHaveText('15');
 await range('A1:B5');await advanced();await page.getByRole('button',{name:'Remove duplicates'}).click();await expect(cell(page,3,1)).toHaveText('15');await expect(cell(page,4,1)).toHaveText('');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,4,1)).toHaveText('15');
 await page.getByRole('button',{name:'Redo',exact:true}).click();await expect(cell(page,4,1)).toHaveText('');
 await range('A1:B4');await advanced();await page.getByLabel('Filter criteria').fill('A=West\nB>=20');await page.getByRole('button',{name:'Apply all criteria'}).click();
 await expect(cell(page,1,0)).toHaveCount(0);await expect(cell(page,2,0)).toHaveText('West');await expect(cell(page,3,0)).toHaveCount(0);
 await expect(page.locator('#filter-count')).toHaveText('2 hidden');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await expect(page.locator('#filter-count')).toHaveText('2 hidden');await expect(cell(page,2,1)).toHaveText('30');
 await ribbon(page,'File');const pending=page.waitForEvent('download');await page.getByRole('button',{name:'Download XLSX'}).click();const path=await (await pending).path();
 page.on('dialog',d=>d.accept());await page.locator('#xlsx-import').setInputFiles(path);await expect(page.locator('#filter-count')).toHaveText('2 hidden');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Clear filter',exact:true}).click();
 await edit(page,0,3,'"hello, world",12');await range('D1');await advanced();await page.getByLabel('First row is a header').uncheck();await page.getByRole('button',{name:'Split text'}).click();await expect(cell(page,0,3)).toHaveText('hello, world');await expect(cell(page,0,4)).toHaveText('12');
});

test('formula argument hints highlight references and trace cross-sheet dependents',async({page})=>{
 await ready(page);await edit(page,0,0,'10');await edit(page,1,0,'20');await cell(page,0,1).click();
 const formula=page.getByLabel('Cell input or formula');await formula.fill('=SUM(A1:A2');
 await expect(page.locator('#formula-hint')).toContainText('SUM(');await expect(page.locator('#formula-refs')).toContainText('A1:A2');await expect(cell(page,0,0)).toHaveAttribute('data-formula-reference','');await expect(cell(page,1,0)).toHaveAttribute('data-formula-reference','');
 await formula.fill('=SUM(A1:A2)');await page.getByRole('button',{name:'Apply'}).click();await expect(cell(page,0,1)).toHaveText('30');
 await page.getByLabel('Worksheet name').fill('Other');await page.getByRole('button',{name:'Add sheet'}).click();await edit(page,0,0,'=Sheet1!A1');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await cell(page,0,0).click();await ribbon(page,'Data');await page.getByRole('button',{name:'Trace dependents'}).click();
 await expect(page.locator('#formula-hint')).toContainText('2 direct lexical dependent');await expect(page.locator('#formula-refs')).toContainText('Other!A1:A1');await expect(cell(page,0,1)).toHaveAttribute('data-formula-reference','');
});

test('print layout previews physical pages and exports PDF with persisted XLSX settings',async({page},info)=>{
 await ready(page);await edit(page,0,0,'North report');await edit(page,1,0,'Units');await edit(page,1,1,'4');await edit(page,2,0,'Total');await edit(page,2,1,'=B2*4');await edit(page,4,2,'End report');
 await page.getByLabel('Go to cell').fill('A1:C5');await page.getByRole('button',{name:'Go',exact:true}).click();
 await ribbon(page,'File');await page.getByRole('button',{name:'Page layout / print'}).click();await page.getByRole('button',{name:'Use selected print area',exact:true}).click();
 await page.getByLabel('Paper',{exact:true}).selectOption('1');await page.getByLabel('Orientation').selectOption('1');await page.getByLabel('Left margin (in)').fill('0.6');await page.getByLabel('Row breaks before').fill('3');await page.getByLabel('Column breaks before').fill('B');
 await page.getByRole('button',{name:'Apply and preview'}).click();await expect(page.locator('#print-page-count')).toHaveText('4 page(s) · A1:C5');await expect(page.locator('.print-paper')).toHaveCount(4);await expect(page.locator('.print-paper').nth(3)).toContainText('16');await expect(page.locator('.print-paper').nth(3)).toContainText('End report');
 await page.emulateMedia({media:'print'});await expect(page.locator('main')).toBeHidden();await expect(page.locator('.print-paper')).toHaveCount(4);
 const pdf=await page.pdf({path:info.outputPath('print-preview.pdf'),preferCSSPageSize:true,printBackground:true});
 expect(pdf.subarray(0,5).toString()).toBe('%PDF-');expect((pdf.toString('latin1').match(/\/Type\s*\/Page\b/g)||[]).length).toBe(4);
 await page.emulateMedia({media:'screen'});await page.evaluate(()=>{window.print=()=>{document.body.dataset.printInvoked='yes';};});await page.getByRole('button',{name:'Print / Save as PDF'}).click();await expect(page.locator('body')).toHaveAttribute('data-print-invoked','yes');
 await page.getByRole('button',{name:'Close preview'}).click();await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await ribbon(page,'File');
 await page.getByRole('button',{name:'Page layout / print'}).click();await expect(page.getByLabel('Print area')).toHaveValue('A1:C5');await expect(page.getByLabel('Left margin (in)')).toHaveValue('0.6');await expect(page.getByLabel('Row breaks before')).toHaveValue('3');await page.getByRole('button',{name:'Close',exact:true}).click();
 const dl=page.waitForEvent('download');await page.getByRole('button',{name:'Download XLSX'}).click();await page.locator('#xlsx-import').setInputFiles(await (await dl).path());await page.getByRole('button',{name:'Page layout / print'}).click();await expect(page.getByLabel('Column breaks before')).toHaveValue('B');await expect(page.getByLabel('Orientation')).toHaveValue('1');
 await page.getByLabel('Print area').fill('A1:XFD1048576');await page.getByRole('button',{name:'Apply and preview'}).click();await expect(page.locator('#print-status')).toContainText('exceeds');await page.getByRole('button',{name:'Reset layout'}).click();await expect(page.getByLabel('Print area')).toHaveValue('');
});

test('print scale shrinks or enlarges pagination and persists through XLSX',async({page})=>{
 await ready(page);await edit(page,0,0,'Print report');await page.getByLabel('Go to cell').fill('J20');await page.getByRole('button',{name:'Go',exact:true}).click();await page.getByLabel('Cell input or formula').fill('Last cell');await page.getByRole('button',{name:'Apply'}).click();
 await ribbon(page,'File');await page.getByRole('button',{name:'Page layout / print'}).click();
 await page.getByLabel('Print area').fill('A1:J20');
 await page.getByLabel('Print scale (%)').fill('50');await page.getByLabel('Page header').fill('Revenue & expenses | 雪');await page.getByLabel('Page footer').fill('Internal');await page.getByLabel('Page numbers').check();
 await page.getByRole('button',{name:'Apply and preview'}).click();
 await expect(page.locator('.print-paper')).toHaveCount(1);await expect(page.locator('.print-paper')).toContainText('Last cell');
 await expect(page.locator('.print-table')).toHaveCSS('zoom','0.5');await expect(page.locator('.print-header')).toHaveText('Revenue & expenses | 雪');await expect(page.locator('.print-footer')).toContainText('Internal');await expect(page.locator('.print-page-number')).toHaveText('Page 1 of 1');
 await page.getByRole('button',{name:'Close preview'}).click();
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await ribbon(page,'File');
 await page.getByRole('button',{name:'Page layout / print'}).click();await expect(page.getByLabel('Print scale (%)')).toHaveValue('50');await expect(page.getByLabel('Page header')).toHaveValue('Revenue & expenses | 雪');
 await page.getByRole('button',{name:'Close',exact:true}).click();
 const dl=page.waitForEvent('download');await page.getByRole('button',{name:'Download XLSX'}).click();await page.locator('#xlsx-import').setInputFiles(await (await dl).path());
 await page.getByRole('button',{name:'Page layout / print'}).click();await expect(page.getByLabel('Print scale (%)')).toHaveValue('50');await expect(page.getByLabel('Page footer')).toHaveValue('Internal');await expect(page.getByLabel('Page numbers')).toBeChecked();
 await page.getByLabel('Print scale (%)').fill('200');await page.getByRole('button',{name:'Apply and preview'}).click();
 const count=await page.locator('.print-paper').count();expect(count).toBeGreaterThan(2);await expect(page.locator('.print-page-number').last()).toHaveText('Page '+count+' of '+count);
 await page.getByRole('button',{name:'Close preview'}).click();await page.getByRole('button',{name:'Page layout / print'}).click();
 await page.getByLabel('Fit one page wide (ignore column breaks)').check();await expect(page.getByLabel('Print scale (%)')).toBeDisabled();await page.getByLabel('Column breaks before').fill('E');
 await page.getByRole('button',{name:'Apply and preview'}).click();await expect(page.locator('.print-paper')).toHaveCount(1);await expect(page.locator('#print-page-count')).toContainText('fit ');
 await page.getByRole('button',{name:'Close preview'}).click();const fitDownload=page.waitForEvent('download');await page.getByRole('button',{name:'Download XLSX'}).click();await page.locator('#xlsx-import').setInputFiles(await (await fitDownload).path());await page.getByRole('button',{name:'Page layout / print'}).click();
 await expect(page.getByLabel('Fit one page wide (ignore column breaks)')).toBeChecked();await expect(page.getByLabel('Column breaks before')).toHaveValue('E');
});

test('print titles repeat across vertical pages and survive local and XLSX round trips',async({page},info)=>{
 await ready(page);await edit(page,0,0,'REPORT TITLE');await edit(page,1,0,'Item heading');
 await edit(page,2,0,'Body first');await page.getByLabel('Go to cell').fill('A45');await page.getByRole('button',{name:'Go',exact:true}).click();await page.getByLabel('Cell input or formula').fill('Body last');await page.getByRole('button',{name:'Apply'}).click();
 await ribbon(page,'File');await page.getByRole('button',{name:'Page layout / print'}).click();
 await page.getByLabel('Print area').fill('A1:C45');await page.getByLabel('Repeat title rows').fill('1:2');await page.getByLabel('Row breaks before').fill('21');await page.getByLabel('Print scale (%)').fill('150');await page.getByRole('button',{name:'Apply and preview'}).click();
 const pages=page.locator('.print-paper');const count=await pages.count();expect(count).toBeGreaterThan(1);
 for(let i=0;i<count;i++){await expect(pages.nth(i)).toContainText('REPORT TITLE');await expect(pages.nth(i)).toContainText('Item heading');}
 await expect(pages.first()).toContainText('Body first');await expect(pages.last()).toContainText('Body last');await expect(pages.last()).not.toContainText('Body first');
 const pdf=await page.pdf({path:info.outputPath('repeat-report.pdf'),preferCSSPageSize:true,printBackground:true});expect((pdf.toString('latin1').match(/\/Type\s*\/Page\b/g)||[]).length).toBe(count);
 await page.getByRole('button',{name:'Close preview'}).click();await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await ribbon(page,'File');
 await page.getByRole('button',{name:'Page layout / print'}).click();await expect(page.getByLabel('Repeat title rows')).toHaveValue('1:2');await page.getByRole('button',{name:'Close',exact:true}).click();
 const dl=page.waitForEvent('download');await page.getByRole('button',{name:'Download XLSX'}).click();await page.locator('#xlsx-import').setInputFiles(await (await dl).path());await page.getByRole('button',{name:'Page layout / print'}).click();await expect(page.getByLabel('Repeat title rows')).toHaveValue('1:2');
 await page.getByLabel('Row breaks before').fill('2');await page.getByRole('button',{name:'Apply and preview'}).click();await expect(page.locator('#print-status')).toContainText('Repeat titles');
});

test('disjoint selections format and clear atomically, and paste special retains chosen properties',async({page})=>{
 await ready(page);await edit(page,0,0,'2');await edit(page,0,1,'=A1*2');await edit(page,1,0,'="001"');await edit(page,1,1,'=TRUE');
 // Ctrl-click adds a separate rectangle. Formatting is one shared transaction.
 await cell(page,0,0).click();await cell(page,1,1).click({modifiers:['Control']});await expect(page.locator('#selection')).toContainText('2 ranges');
 await expect(cell(page,0,0)).toHaveAttribute('aria-selected','true');await expect(cell(page,0,1)).toHaveAttribute('aria-selected','false');await expect(cell(page,1,1)).toHaveAttribute('aria-selected','true');
 await ribbon(page,'Format');await page.getByRole('button',{name:'Bold',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('font-weight','700');await expect(cell(page,1,1)).toHaveCSS('font-weight','700');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveCSS('font-weight','400');await expect(cell(page,1,1)).toHaveCSS('font-weight','400');
 const range=async(value)=>{await page.getByLabel('Go to cell').fill(value);await page.getByRole('button',{name:'Go',exact:true}).click();};
 await range('A1,B2');await ribbon(page,'Edit');await page.getByRole('button',{name:'Clear contents'}).click();await expect(cell(page,0,0)).toHaveText('');await expect(cell(page,1,1)).toHaveText('');await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('2');await expect(cell(page,1,1)).toHaveText('TRUE');
 await range('A1:B2');await ribbon(page,'Format');await page.getByRole('button',{name:'Bold',exact:true}).click();await ribbon(page,'Edit');await page.getByRole('button',{name:'Copy range',exact:true}).click();
 const special=async(value,option)=>{await range(value);await ribbon(page,'Edit');await page.getByRole('button',{name:'Paste special',exact:true}).click();await page.getByLabel('Paste option').selectOption(option);await page.getByRole('button',{name:'Paste selected option'}).click();};
 await special('D1','values');await expect(cell(page,0,4)).toHaveText('4');await cell(page,1,3).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue("'001");await expect(cell(page,1,4)).toHaveText('TRUE');await expect(cell(page,0,3)).toHaveCSS('font-weight','400');
 await special('D1','formats');await expect(cell(page,0,3)).toHaveCSS('font-weight','700');await expect(cell(page,0,4)).toHaveText('4');
 await special('D4','formulas');await expect(cell(page,3,4)).toHaveText('4');await cell(page,3,4).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('=D4*2');await expect(cell(page,3,3)).toHaveCSS('font-weight','400');
 await special('A5','transpose-values');await expect(cell(page,4,1)).toHaveText('001');await expect(cell(page,5,0)).toHaveText('4');
});

test('Northstar analytics 2400-order workbook updates charts, filtered detail and live pivot offline',async({page,context})=>{
 await ready(page);await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});await page.evaluate(async()=>{await navigator.serviceWorker.ready;if(!navigator.serviceWorker.controller)await new Promise(r=>navigator.serviceWorker.addEventListener('controllerchange',r,{once:true}));});
 await context.setOffline(true);await ribbon(page,'File');await page.getByRole('button',{name:'Business analytics (2,400 orders)',exact:true}).click();
 await expect(page.locator('#result')).toContainText('Northstar business analytics loaded.',{timeout:20000});
 await expect(cell(page,1,6)).toHaveText('$138970.00');await expect(cell(page,5,1)).toHaveText('$14240.00');await expect(page.locator('.chart-card')).toHaveCount(3); // two worksheet charts and one live pivot
 await cell(page,1,1).click();await page.getByLabel('Allowed value').selectOption('East');await expect(cell(page,1,6)).toHaveText('$132678.00');await expect(cell(page,5,1)).toHaveText('$11454.00');
 await expect(page.locator('#pivot-result')).toContainText('West');await expect(page.locator('#pivot-result')).toContainText('East');
 await page.getByRole('button',{name:'Region detail',exact:true}).click();await expect(cell(page,2,0)).toHaveAttribute('data-spill-child','');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await page.getByRole('button',{name:'Dashboard',exact:true}).click();await expect(cell(page,1,6)).toHaveText('$132678.00');
});

test('professional functions, dotted autocomplete, error fallback and XLSX round trip',async({page})=>{
 await ready(page);await edit(page,0,0,'2');await edit(page,1,0,'4');await edit(page,2,0,'6');
 await cell(page,0,1).click();const formula=page.getByLabel('Cell input or formula');
 await formula.fill('=STDEV.');await expect(page.getByRole('option',{name:'STDEV.S('})).toBeVisible();
 await page.getByRole('option',{name:'STDEV.S('}).click();await expect(formula).toHaveValue('=STDEV.S(');
 await formula.fill('=STDEV.S(A1:A3');await expect(page.locator('#formula-hint')).toContainText('STDEV.S(');await expect(page.locator('#formula-refs')).toContainText('A1:A3');await formula.fill('=STDEV.S(A1:A3)');
 await page.getByRole('button',{name:'Apply'}).click();await expect(cell(page,0,1)).toHaveText('2');
 await edit(page,1,1,'=ROUND(PMT(0.01,12,1000),2)');await expect(cell(page,1,1)).toHaveText('-88.85');
 await edit(page,2,1,'=TEXTJOIN("|",TRUE,A1:A3)');await expect(cell(page,2,1)).toHaveText('2|4|6');
 await edit(page,3,1,'=IFNA(NA(),"Pending")');await expect(cell(page,3,1)).toHaveText('Pending');
 await edit(page,4,1,'=DAY(EOMONTH(DATE(2024,1,1),1))');await expect(cell(page,4,1)).toHaveText('29');
 await edit(page,0,0,'8');await expect(cell(page,2,1)).toHaveText('8|4|6');
 await ribbon(page,'File');
 const [download]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);
 await page.locator('#xlsx-import').setInputFiles(await download.path());
 await expect(cell(page,0,1)).toHaveText('2');await expect(cell(page,2,1)).toHaveText('8|4|6');
 await cell(page,0,1).click();await expect(formula).toHaveValue('=STDEV.S(A1:A3)');
});

test('extended analytics, decision and working-day formulas recalculate and round-trip',async({page})=>{
 await ready(page);await edit(page,0,0,'East');await edit(page,1,0,'West');await edit(page,2,0,'East');
 await edit(page,0,1,'2');await edit(page,1,1,'100');await edit(page,2,1,'6');
 await edit(page,0,2,'=AVERAGEIFS(B1:B3,A1:A3,"East")');await expect(cell(page,0,2)).toHaveText('4');
 await edit(page,1,2,'=MINIFS(B1:B3,A1:A3,"East")');await expect(cell(page,1,2)).toHaveText('2');
 await edit(page,2,2,'=IFS(FALSE,1/0,TRUE,MAXIFS(B1:B3,A1:A3,"East"))');await expect(cell(page,2,2)).toHaveText('6');
 await cell(page,3,2).click();const formula=page.getByLabel('Cell input or formula');await formula.fill('=PERCENTILE.');await expect(page.getByRole('option',{name:'PERCENTILE.INC('})).toBeVisible();await page.getByRole('option',{name:'PERCENTILE.INC('}).click();
 await formula.fill('=PERCENTILE.INC(B1:B3,0.5)');await page.getByRole('button',{name:'Apply'}).click();await expect(cell(page,3,2)).toHaveText('6');
 await edit(page,4,2,'=DAY(WORKDAY(DATE(2026,1,9),1))');await expect(cell(page,4,2)).toHaveText('12');
 await edit(page,5,2,'=NETWORKDAYS(DATE(2026,1,5),DATE(2026,1,9))');await expect(cell(page,5,2)).toHaveText('5');
 await edit(page,0,1,'10');await expect(cell(page,0,2)).toHaveText('8');await expect(cell(page,1,2)).toHaveText('6');await expect(cell(page,2,2)).toHaveText('10');await expect(cell(page,3,2)).toHaveText('10');
 await ribbon(page,'File');const [download]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);await page.locator('#xlsx-import').setInputFiles(await download.path());
 await expect(cell(page,0,2)).toHaveText('8');await expect(cell(page,3,2)).toHaveText('10');await cell(page,3,2).click();await expect(formula).toHaveValue('=PERCENTILE.INC(B1:B3,0.5)');
});

test('service analysis example updates regional metrics and stacked data offline',async({page,context})=>{
 await ready(page);await ribbon(page,'File');await page.getByRole('button',{name:'Templates',exact:true}).click();await page.getByRole('button',{name:'Use service analysis example'}).click();
 await expect(cell(page,0,0)).toHaveText('Service performance report');await expect(cell(page,3,1)).toHaveText('7');await expect(cell(page,4,1)).toHaveText('2');await expect(cell(page,5,1)).toHaveText('12');await expect(cell(page,6,1)).toHaveText('11.9');await expect(cell(page,7,1)).toHaveText('7.5');await expect(cell(page,9,1)).toHaveText('4');await expect(cell(page,11,1)).toHaveText('Watch');
 await expect(page.locator('.chart-card[data-kind="6"]')).toHaveCount(1);await expect(page.locator('.chart-card[data-kind="7"]')).toHaveCount(1);
 await cell(page,1,1).click();await page.getByLabel('Allowed value').selectOption('South');await expect(cell(page,3,1)).toHaveText('8');
 await page.getByRole('button',{name:'Tickets',exact:true}).click();await edit(page,2,2,'15');await page.getByRole('button',{name:'Overview',exact:true}).click();await expect(cell(page,3,1)).toHaveText('10');await expect(cell(page,11,1)).toHaveText('Review');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});await context.setOffline(true);await page.reload();await expect(cell(page,3,1)).toHaveText('10');await expect(page.locator('.chart-card[data-kind="7"]')).toHaveCount(1);
});

test('worksheet layout hides, groups, resizes, navigates and saves original logical cells',async({page,context})=>{
 await ready(page);await edit(page,1,1,'40');await edit(page,0,2,'=SUM(B1:B4)');
 await ribbon(page,'Format');await page.getByRole('button',{name:'Worksheet layout'}).click();
 const dialog=page.getByRole('dialog',{name:'Worksheet layout'}),axis=dialog.getByLabel('Axis'),first=dialog.getByLabel('First',{exact:true}),last=dialog.getByLabel('Last',{exact:true});
 await first.fill('2');await last.fill('2');await dialog.getByLabel('Height (px)').fill('60');await dialog.getByRole('button',{name:'Set row height',exact:true}).click();
 await expect(cell(page,1,0)).toHaveCSS('height','60px');
 await first.fill('3');await last.fill('4');await dialog.getByRole('button',{name:'Create group',exact:true}).click();await dialog.getByRole('button',{name:'Collapse Rows 3:4',exact:true}).click();
 await expect(cell(page,2,0)).toHaveCount(0);await expect(cell(page,3,0)).toHaveCount(0);
 await axis.selectOption('1');await first.fill('B');await last.fill('B');await dialog.getByRole('button',{name:'Hide',exact:true}).click();await expect(cell(page,1,1)).toHaveCount(0);
 await dialog.getByRole('button',{name:'Close',exact:true}).click();await expect(cell(page,0,2)).toHaveText('40');
 await cell(page,0,0).click();await page.keyboard.press('ArrowRight');await expect(page.getByLabel('Cell input or formula')).toHaveValue('=SUM(B1:B4)');await page.keyboard.press('ArrowDown');await page.keyboard.press('ArrowDown');await expect(page.getByLabel('Go to cell')).toHaveValue('C5');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await context.setOffline(true);await page.reload();await ready(page);await expect(cell(page,2,0)).toHaveCount(0);await expect(cell(page,1,1)).toHaveCount(0);
 await ribbon(page,'Format');await page.getByRole('button',{name:'Worksheet layout'}).click();
 await dialog.getByRole('button',{name:'Expand Rows 3:4',exact:true}).click();await axis.selectOption('1');await first.fill('B');await last.fill('B');await dialog.getByRole('button',{name:'Show',exact:true}).click();await dialog.getByRole('button',{name:'Close',exact:true}).click();
 await expect(cell(page,1,1)).toHaveText('40');await expect(cell(page,2,0)).toBeVisible();await expect(cell(page,1,0)).toHaveCSS('height','60px');
});

test('XLSX preserves explicit worksheet heights and hidden axes without losing values',async({page})=>{
 await ready(page);await edit(page,0,1,'15');
 await ribbon(page,'Format');await page.getByRole('button',{name:'Worksheet layout'}).click();
 const d=page.getByRole('dialog',{name:'Worksheet layout'}),first=d.getByLabel('First',{exact:true}),last=d.getByLabel('Last',{exact:true});
 await first.fill('2');await last.fill('2');await d.getByLabel('Height (px)').fill('64');await d.getByRole('button',{name:'Set row height',exact:true}).click();
 await d.getByLabel('Axis').selectOption('1');await first.fill('B');await last.fill('B');await d.getByRole('button',{name:'Hide',exact:true}).click();await d.getByRole('button',{name:'Close',exact:true}).click();
 await ribbon(page,'File');const [download]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);
 await page.locator('#xlsx-import').setInputFiles(await download.path());
 await expect(cell(page,0,1)).toHaveCount(0);await expect(cell(page,1,0)).toHaveCSS('height','64px');
 await ribbon(page,'Format');await page.getByRole('button',{name:'Worksheet layout'}).click();await d.getByLabel('Axis').selectOption('1');await first.fill('B');await last.fill('B');await d.getByRole('button',{name:'Show',exact:true}).click();await d.getByRole('button',{name:'Close',exact:true}).click();await expect(cell(page,0,1)).toHaveText('15');
});

test('numeric and date validation prevent invalid entry and persist in XLSX',async({page})=>{
 await ready(page);await ribbon(page,'Data');await page.getByRole('button',{name:'Numeric / date validation'}).click();
 const d=page.getByRole('dialog',{name:'Numeric / date validation'});await d.getByLabel('Validation type').selectOption('1');await d.getByLabel('Minimum').fill('0.5');await d.getByLabel('Maximum').fill('2.5');await d.getByRole('button',{name:'Apply validation'}).click();
 await expect(page.locator('#numeric-hint')).toContainText('Decimal · 0.5 to 2.5');await edit(page,0,0,'3');await expect(page.locator('#result')).toContainText('rejected by validation');await edit(page,0,0,'1.5');await expect(cell(page,0,0)).toHaveText('1.5');
 await cell(page,0,1).click();await ribbon(page,'Data');await page.getByRole('button',{name:'Numeric / date validation'}).click();await d.getByLabel('Validation type').selectOption('2');await d.getByLabel('Minimum').fill('45292');await d.getByLabel('Maximum').fill('45657');await d.getByRole('button',{name:'Apply validation'}).click();
 await edit(page,0,1,'45300.5');await expect(page.locator('#result')).toContainText('rejected by validation');await edit(page,0,1,'45300');await expect(cell(page,0,1)).toHaveText('45300');
 await ribbon(page,'File');const [dl]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);await page.locator('#xlsx-import').setInputFiles(await dl.path());await expect(cell(page,0,0)).toHaveText('1.5');await edit(page,0,0,'4');await expect(page.locator('#result')).toContainText('rejected by validation');
});

test('conditional color scales, duplicate highlights and data bars update on recalculation',async({page})=>{
 await ready(page);await edit(page,0,0,'50');await edit(page,1,0,'100');await edit(page,2,0,'0');await page.getByLabel('Go to cell').fill('A1:A3');await page.getByRole('button',{name:'Go',exact:true}).click();await ribbon(page,'Format');
 const d=page.getByRole('dialog',{name:'Conditional formatting'});await page.getByRole('button',{name:'Color scales / data bars'}).click();await d.getByLabel('Rule type').selectOption('2');await d.getByLabel('Low color').fill('#000000');await d.getByLabel('Highlight / high color').fill('#ffffff');await d.getByRole('button',{name:'Apply rule'}).click();
 await expect(cell(page,0,0)).toHaveCSS('background-color','rgb(128, 128, 128)');
 await page.getByRole('button',{name:'Color scales / data bars'}).click();await d.getByLabel('Rule type').selectOption('3');await d.getByRole('button',{name:'Apply rule'}).click();
 await expect(cell(page,0,0)).toHaveCSS('background-image',/50%/);await edit(page,0,0,'25');await expect(cell(page,0,0)).toHaveCSS('background-image',/25%/);
 await edit(page,0,1,'West');await edit(page,1,1,'west');await page.getByLabel('Go to cell').fill('B1:B2');await page.getByRole('button',{name:'Go',exact:true}).click();await ribbon(page,'Format');await page.getByRole('button',{name:'Color scales / data bars'}).click();await d.getByLabel('Rule type').selectOption('1');await d.getByLabel('Highlight / high color').fill('#ff0000');await d.getByRole('button',{name:'Apply rule'}).click();await expect(cell(page,0,1)).toHaveCSS('background-color','rgb(255, 0, 0)');
 await edit(page,1,1,'North');await expect(cell(page,0,1)).not.toHaveCSS('background-color','rgb(255, 0, 0)');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await expect(cell(page,0,0)).toHaveCSS('background-image',/25%/);
});

test('table manager header picker sorts records and filters appended rows without moving totals',async({page})=>{
 await ready(page);for(const [r,c,v] of [[0,0,'Region'],[0,1,'Amount'],[1,0,'West'],[1,1,'30'],[2,0,'East'],[2,1,'10'],[3,0,'West'],[3,1,'20']])await edit(page,r,c,v);
 await page.getByLabel('Go to cell').fill('A1:B4');await page.getByRole('button',{name:'Go',exact:true}).click();await ribbon(page,'Data');await page.getByRole('button',{name:'Tables',exact:true}).click();const manager=page.getByRole('dialog',{name:'Structured tables'});await manager.getByLabel('Table name').fill('Orders');await manager.getByRole('button',{name:'Create table'}).click();await manager.getByRole('button',{name:'Totals row Orders'}).click();
 await manager.getByRole('button',{name:'Sort and filter Orders'}).click();const data=page.getByRole('dialog',{name:'Table sort and filter'});
 await data.getByLabel('Table column').selectOption({label:'B · Amount'});await data.getByRole('button',{name:'Sort ascending'}).click();await expect(cell(page,1,1)).toHaveText('10');await expect(cell(page,4,1)).toHaveText('60');
 await data.getByLabel('Table column').selectOption({label:'A · Region'});await data.getByLabel('Table filter value').fill('West');await data.getByRole('button',{name:'Apply table filter'}).click();await expect(cell(page,1,1)).toHaveCount(0);await data.getByRole('button',{name:'Close',exact:true}).click();
 await ribbon(page,'Data');await page.getByRole('button',{name:'Tables',exact:true}).click();await manager.getByRole('button',{name:'Add row Orders'}).click();await manager.getByRole('button',{name:'Sort and filter Orders'}).click();await data.getByRole('button',{name:'Clear table filter'}).click();await data.getByRole('button',{name:'Close',exact:true}).click();
 await edit(page,4,0,'East');await edit(page,4,1,'70');await expect(cell(page,5,1)).toHaveText('130');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Tables',exact:true}).click();await manager.getByRole('button',{name:'Sort and filter Orders'}).click();await data.getByLabel('Table filter value').fill('West');await data.getByRole('button',{name:'Apply table filter'}).click();await expect(cell(page,4,0)).toHaveCount(0);await expect(cell(page,5,1)).toHaveText('130');
});

test('Harborlight planner offline example links cash, validated assumptions and inventory',async({page,context})=>{
 await ready(page);await expect(page.locator('.sub')).toContainText('v0.12');await ribbon(page,'File');await page.getByRole('button',{name:'Operations planner'}).click();
 await expect(cell(page,3,1)).toHaveText('$173100.00');await expect(cell(page,7,1)).toHaveText('$7523.00');await expect(cell(page,8,1)).toHaveText('18');
 const payment=await cell(page,6,1).textContent();await page.getByRole('button',{name:'Assumptions',exact:true}).click();await edit(page,2,1,'1');await expect(page.locator('#result')).toContainText('rejected by validation');await edit(page,2,1,'0.08');
 await page.getByRole('button',{name:'Overview',exact:true}).click();await expect(cell(page,6,1)).not.toHaveText(payment);
 await page.getByRole('button',{name:'Inventory',exact:true}).click();await expect(cell(page,1,7)).toHaveText('$157.50');await expect(cell(page,1,10)).toHaveCount(0);await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
 await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});await context.setOffline(true);await page.reload();await ready(page);
 await page.getByRole('button',{name:'Overview',exact:true}).click();await expect(cell(page,3,1)).toHaveText('$173100.00');await expect(cell(page,6,1)).not.toHaveText(payment);
 await ribbon(page,'File');const [dl]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);await page.locator('#xlsx-import').setInputFiles(await dl.path());await expect(cell(page,3,1)).toHaveText('$173100.00');
});

test('reusable templates work offline and are fresh independently editable workbooks',async({page,context})=>{
 await ready(page);await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await context.setOffline(true);await ribbon(page,'File');await page.getByRole('button',{name:'Templates',exact:true}).click();
 await page.getByRole('button',{name:'Use cash flow template'}).click();await expect(cell(page,0,0)).toHaveText('Month');
 await edit(page,1,1,'100');await edit(page,1,2,'70');await edit(page,1,3,'30');
 await page.getByRole('button',{name:'Forecast',exact:true}).click();await expect(cell(page,1,1)).toHaveText('140');
 await expect(page.locator('.chart-card[data-kind="5"]')).toHaveCount(1);
 await ribbon(page,'File');const [dl]=await Promise.all([page.waitForEvent('download'),page.getByRole('button',{name:'Download XLSX',exact:true}).click()]);
 page.on('dialog',d=>d.accept());await page.locator('#xlsx-import').setInputFiles(await dl.path());
 await page.getByRole('button',{name:'Forecast',exact:true}).click();await expect(page.locator('.chart-card[data-kind="5"]')).toHaveCount(1);
 await ribbon(page,'File');await page.getByRole('button',{name:'Templates',exact:true}).click();
 await page.getByRole('button',{name:'Use project tracker template'}).click();
 await edit(page,1,0,'Design');await edit(page,1,3,'8');await edit(page,1,4,'3');await page.getByRole('button',{name:'Progress',exact:true}).click();await expect(cell(page,3,1)).toHaveText('5');
 await ribbon(page,'File');await page.getByRole('button',{name:'Templates',exact:true}).click();await page.getByRole('button',{name:'Use cash flow template'}).click();
 await expect(cell(page,1,1)).toHaveText('0');
});

test('formula combobox maintains active option, escape and cell focus',async({page})=>{
 await ready(page);await edit(page,0,0,'3');await edit(page,1,0,'5');
 await cell(page,0,1).click();await page.keyboard.press('F2');
 const f=page.getByRole('combobox',{name:'Cell input or formula'});
 await f.fill('=SUM');
 await expect(f).toHaveAttribute('aria-autocomplete','list');await expect(f).toHaveAttribute('aria-expanded','true');
 await expect(f).toBeFocused();
 const active=()=>f.getAttribute('aria-activedescendant');
 const initial=await active();expect(initial).toBeTruthy();
 await expect(page.locator('#'+initial)).toHaveAttribute('aria-selected','true');
 await f.press('ArrowDown');const next=await active();expect(next).not.toBe(initial);
 await expect(page.locator('#'+next)).toHaveAttribute('aria-selected','true');
 await f.press('Escape');await expect(f).toHaveValue('=SUM');await expect(f).toBeFocused();
 await expect(f).toHaveAttribute('aria-expanded','false');await expect(f).not.toHaveAttribute('aria-activedescendant',/./);
 await f.fill('=SU');await f.press('Tab');await expect(f).toHaveValue('=SUM(');
 await f.pressSequentially('A1:A2)');await f.press('Enter');
 await expect(cell(page,0,1)).toHaveText('8');await expect(cell(page,0,1)).toBeFocused();
});

test('selection status aggregates overlapping ranges and rejects expensive selections',async({page})=>{
 await ready(page);
 for(const [r,c,v] of [[0,0,'4'],[1,0,'=A1*2'],[2,0,"'11"],[3,0,'TRUE'],[4,0,'=1/0']])await edit(page,r,c,v);
 const go=async(value)=>{await page.getByLabel('Go to cell').fill(value);await page.getByRole('button',{name:'Go',exact:true}).click();};
 await go('A1:A3,A2:A6');
 const status=page.locator('#selection-summary');
 await expect(status).toHaveText('Cells: 6 · Count: 5 · Numbers: 2 · Errors: 1 · Sum: 12 · Average: 6 · Min: 4 · Max: 8');
 await go('A1:A4097');await expect(status).toHaveText('Statistics unavailable: selection exceeds 4,096 cells.');
 expect(await page.locator('td[data-r]').count()).toBeLessThan(1500);
 await go('A3:A6');await expect(status).toHaveText('Cells: 4 · Count: 3 · Numbers: 0 · Errors: 1');
 await go('XFD1048576');await expect(cell(page,1048575,16383)).toBeFocused();
 await expect(status).toHaveText('');
});

test('keyboard fill down and right are atomic and translate references',async({page})=>{
 await ready(page);await edit(page,0,0,'3');await edit(page,1,0,'5');await edit(page,2,0,'7');await edit(page,0,1,'=A1*2');
 await page.getByLabel('Go to cell').fill('B1:B3');await page.getByRole('button',{name:'Go',exact:true}).click();
 await page.keyboard.press('Control+d');await expect(cell(page,1,1)).toHaveText('10');await expect(cell(page,2,1)).toHaveText('14');
 await page.keyboard.press('Control+z');await expect(cell(page,1,1)).toHaveText('');await expect(cell(page,2,1)).toHaveText('');
 await page.keyboard.press('Control+y');await expect(cell(page,2,1)).toHaveText('14');
 await page.getByLabel('Go to cell').fill('D1:F1');await page.getByRole('button',{name:'Go',exact:true}).click();
 await edit(page,0,3,'=A1+$A$2');await page.getByLabel('Go to cell').fill('D1:F1');await page.getByRole('button',{name:'Go',exact:true}).click();
 await page.keyboard.press('Control+r');await expect(cell(page,0,4)).toHaveText('11');await expect(cell(page,0,5)).toHaveText('5');
 await page.keyboard.press('Control+z');await expect(cell(page,0,4)).toHaveText('');await expect(cell(page,0,5)).toHaveText('');
});

test('large sparse workbook navigation, page shortcuts and offline persistence',async({page,context})=>{
 await ready(page);
 const cells=Array.from({length:8192},(_,i)=>['A'+(i*100+1),String(i+1)]);
 cells.push(['XFD1048576','far'],['B1','=A1+A819101']);
 const fixture={version:1,title:'Sparse inventory',cells};
 await ribbon(page,'File');await page.locator('#import').setInputFiles({name:'sparse.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(fixture))});
 await expect(cell(page,0,1)).toHaveText('8193');
 await cell(page,0,1).click();await page.keyboard.press('PageDown');
 expect(Number(await page.locator('[data-active]').getAttribute('data-r'))).toBeGreaterThan(0);
 await page.keyboard.press('Control+Home');await expect(cell(page,0,0)).toBeFocused();
 await page.getByLabel('Go to cell').fill('XFD1048576');await page.getByRole('button',{name:'Go',exact:true}).click();
 await expect(cell(page,1048575,16383)).toHaveText('far');
 expect(await page.locator('td[data-r]').count()).toBeLessThan(1500);
 await page.keyboard.press('Control+Home');await expect(cell(page,0,0)).toBeFocused();
 await page.getByLabel('Worksheet name').fill('Summary');await page.getByRole('button',{name:'Add sheet'}).click();
 await edit(page,0,0,'=Sheet1!B1*2');await expect(cell(page,0,0)).toHaveText('16386');
 await page.keyboard.press('Control+PageUp');await expect(page.getByRole('grid')).toHaveAttribute('aria-label','Sheet1');await expect(cell(page,0,0)).toBeFocused();
 await page.keyboard.press('Control+PageDown');await expect(page.getByRole('grid')).toHaveAttribute('aria-label','Summary');await expect(cell(page,0,0)).toBeFocused();
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});
 await context.setOffline(true);await page.reload();await readyOffline();
 async function readyOffline(){await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});}
 await page.getByRole('button',{name:'Summary',exact:true}).click();await expect(cell(page,0,0)).toHaveText('16386');
});

test('professional number formats persist and roundtrip XLSX without changing formulas',async({page})=>{
 await ready(page);
 await edit(page,0,0,'-1234.5');await edit(page,1,0,'1234.5');await edit(page,2,0,'1.5');await edit(page,3,0,'=A2/100');
 await ribbon(page,'Format');
 for(const [r,kind,value] of [[0,'5','($1,234.50)'],[1,'6','1.23E+03'],[2,'7','12:00:00'],[3,'23','12.345']]){
  await cell(page,r,0).click();await page.getByLabel('Number format',{exact:true}).selectOption(kind);
  await expect(cell(page,r,0)).toHaveText(value);
 }
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
 await page.reload();await expect(cell(page,0,0)).toHaveText('($1,234.50)');
 await ribbon(page,'File');const pending=page.waitForEvent('download');await page.getByRole('button',{name:'Download XLSX'}).click();
 await page.locator('#xlsx-import').setInputFiles(await (await pending).path());
 await expect(page.locator('#result')).toContainText('Imported');
 await expect(cell(page,0,0)).toHaveText('($1,234.50)');await expect(cell(page,1,0)).toHaveText('1.23E+03');await expect(cell(page,2,0)).toHaveText('12:00:00');await expect(cell(page,3,0)).toHaveText('12.345');
 await cell(page,3,0).click();await expect(page.getByLabel('Cell input or formula')).toHaveValue('=A2/100');
});

test('workbook-wide finding follows sheet order and replace undoes across sheets',async({page})=>{
 await ready(page);await edit(page,0,0,'Cat');
 await page.getByLabel('Worksheet name').fill('Other');await page.getByRole('button',{name:'Add sheet'}).click();
 await edit(page,1,1,'cathedral');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await cell(page,0,0).click();
 await ribbon(page,'Data');await page.getByLabel('All worksheets').check();await page.locator('#data-find').fill('cat');
 await page.getByRole('button',{name:'Find next'}).click();await expect(cell(page,1,1)).toHaveAttribute('data-active','');
 await expect(page.getByRole('button',{name:'Other',exact:true})).toHaveAttribute('aria-pressed','true');
 await page.locator('#data-replace').fill('dog');await page.getByRole('button',{name:'Replace all'}).click();
 await expect(page.locator('#result')).toContainText('Replaced in 2 cell(s)');
 await expect(cell(page,1,1)).toHaveText('doghedral');
 await page.getByRole('button',{name:'Sheet1',exact:true}).click();await expect(cell(page,0,0)).toHaveText('dog');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,0,0)).toHaveText('Cat');
 await page.getByRole('button',{name:'Other',exact:true}).click();await expect(cell(page,1,1)).toHaveText('cathedral');
});

test('trace precedents across sheets and evaluate actual lazy formula steps',async({page})=>{
 await ready(page);await edit(page,0,0,'2');
 await page.getByLabel('Worksheet name').fill('Other');await page.getByRole('button',{name:'Add sheet'}).click();
 await edit(page,1,1,'=IF(Sheet1!A1>0,Sheet1!A1+3*4,1/0)');
 await expect(cell(page,1,1)).toHaveText('14');
 await ribbon(page,'Data');await page.getByRole('button',{name:'Evaluate formula'}).click();
 await expect(page.locator('#evaluate-summary')).toContainText('B2 = 14');
 await expect(page.locator('#evaluate-steps')).toContainText('3*4 → 12');
 await expect(page.locator('#evaluate-steps').getByText('1/0 → #DIV/0!',{exact:true})).toHaveCount(0);
 await page.getByRole('button',{name:'Close',exact:true}).click();
 await page.getByRole('button',{name:'Trace precedents'}).click();
 await expect(page.locator('#formula-hint')).toContainText('direct lexical precedent');
 await page.locator('#formula-refs button').first().click();
 await expect(page.getByRole('button',{name:'Sheet1',exact:true})).toHaveAttribute('aria-pressed','true');
 await expect(cell(page,0,0)).toHaveAttribute('data-active','');
});

test('cell notes and safe links follow copy and persist with sheet protection in XLSX',async({page})=>{
 await ready(page);await edit(page,0,0,'Visit');await edit(page,1,1,'Target');
 await cell(page,0,0).click();await ribbon(page,'Edit');await page.getByRole('button',{name:'Note / link'}).click();
 await page.getByLabel('Cell note',{exact:true}).fill('A real note');
 await page.getByLabel('Hyperlink',{exact:true}).fill('javascript:bad');
 await page.getByRole('button',{name:'Save note / link'}).click();await expect(page.locator('#annotation-status')).toContainText('Invalid note');
 await page.getByLabel('Hyperlink',{exact:true}).fill('#B2');
 await page.getByRole('button',{name:'Save note / link'}).click();
 await expect(cell(page,0,0)).toHaveAttribute('data-note','');await expect(cell(page,0,0)).toHaveAttribute('data-link','');
 await page.getByRole('button',{name:'Copy range',exact:true}).click();await cell(page,0,2).click();
 await page.getByRole('button',{name:'Paste copied range',exact:true}).click();await expect(cell(page,0,2)).toHaveAttribute('data-note','');
 await page.getByRole('button',{name:'Note / link'}).click();await expect(page.getByLabel('Cell note',{exact:true})).toHaveValue('A real note');
 await page.getByRole('button',{name:'Open saved link'}).click();await expect(cell(page,1,1)).toHaveAttribute('data-active','');
 await page.getByRole('button',{name:'Protect sheet',exact:true}).click();await expect(cell(page,1,1)).toHaveAttribute('aria-readonly','true');
 await page.getByRole('button',{name:'Apply',exact:true}).click();await expect(page.locator('#result')).toContainText('Worksheet protected');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
 await page.reload();await expect(page.getByRole('button',{name:'Unprotect sheet'})).toBeVisible();
 await ribbon(page,'File');const pending=page.waitForEvent('download');await page.getByRole('button',{name:'Download XLSX'}).click();
 await page.locator('#xlsx-import').setInputFiles(await (await pending).path());await expect(page.locator('#result')).toContainText('Imported');
 await expect(page.getByRole('button',{name:'Unprotect sheet'})).toBeVisible();await expect(cell(page,0,2)).toHaveAttribute('data-note','');
 await cell(page,0,2).click();await ribbon(page,'Edit');await page.getByRole('button',{name:'Note / link'}).click();await expect(page.getByLabel('Cell note',{exact:true})).toHaveValue('A real note');
 await expect(page.getByRole('button',{name:'Save note / link'})).toBeDisabled();await page.getByRole('button',{name:'Close',exact:true}).click();
 await page.getByRole('button',{name:'Unprotect sheet'}).click();await edit(page,0,2,'Edited');await expect(cell(page,0,2)).toHaveText('Edited');
});

test('goal seek previews across worksheets, cancels without a draft, accepts one undo and compares scenarios',async({page,context})=>{
 await ready(page);await edit(page,1,1,'7');await page.getByLabel('Worksheet name').fill('Forecast');await page.getByRole('button',{name:'Add sheet'}).click();await edit(page,1,1,'=Sheet1!B2*12');await expect(cell(page,1,1)).toHaveText('84');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');
 await ribbon(page,'Data');await page.getByRole('button',{name:'What-if analysis'}).click();await page.getByLabel('Changing worksheet',{exact:true}).selectOption({label:'Sheet1'});await page.getByLabel('Changing cell',{exact:true}).fill('B2');await page.getByLabel('Desired result',{exact:true}).fill('120');
 await page.getByRole('button',{name:'Preview goal'}).click();await expect(page.locator('#goal-status')).toContainText('10');await expect(page.locator('#goal-status')).toContainText('120');
 await page.getByRole('button',{name:'Cancel analysis'}).click();await expect(cell(page,1,1)).toHaveText('84');
 await page.waitForTimeout(700);
 const draft=await page.evaluate(()=>new Promise((resolve,reject)=>{const req=indexedDB.open('cellweave-workbooks',1);req.onerror=reject;req.onsuccess=()=>{const db=req.result;const tx=db.transaction('workbooks','readonly');const get=tx.objectStore('workbooks').get(document.body.dataset.base.replace(/\/?$/,'/'));get.onsuccess=()=>resolve(get.result.draft??null);tx.oncomplete=()=>db.close();};}));expect(draft).toBeNull();
 await page.getByRole('button',{name:'What-if analysis'}).click();await page.getByLabel('Changing worksheet',{exact:true}).selectOption({label:'Sheet1'});await page.getByLabel('Changing cell',{exact:true}).fill('B2');await page.getByLabel('Scenario values',{exact:true}).fill('5,10,20');await page.getByRole('button',{name:'Compare scenarios'}).click();await expect(page.locator('#scenario-results')).toContainText('240');await expect(page.locator('#scenario-results')).toContainText('60');
 await page.getByLabel('Desired result',{exact:true}).fill('120');await page.getByRole('button',{name:'Preview goal'}).click();await page.getByRole('button',{name:'Accept goal'}).click();await expect(cell(page,1,1)).toHaveText('120');
 await page.getByRole('button',{name:'Undo',exact:true}).click();await expect(cell(page,1,1)).toHaveText('84');await page.getByRole('button',{name:'Redo',exact:true}).click();await expect(cell(page,1,1)).toHaveText('120');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await expect(page.locator('#runtime')).toHaveText('Offline ready',{timeout:20000});await context.setOffline(true);await page.reload();await page.getByRole('button',{name:'Forecast',exact:true}).click();await expect(cell(page,1,1)).toHaveText('120');
});

test('multi-axis pivot weighted subtotals and selectable slicers survive local save',async({page})=>{
 await ready(page);
 const rows=[['Region','Product','Year','Month','Channel','Sales'],['East','A','2026','Jan','Online','10'],['East','A','2026','Jan','Store','20'],['East','B','2026','Feb','Online','90'],['West','A','2027','Jan','Online','100']];
 for(const [r,row] of rows.entries())for(const [c,v] of row.entries())await edit(page,r,c,v);
 await page.getByLabel('Go to cell').fill('A1:F5');await page.getByRole('button',{name:'Go',exact:true}).click();await page.locator('#pivot-workspace summary').click();await page.locator('#pivot-use-selection').click();
 await page.getByLabel('Pivot name').fill('Analysis');await page.getByLabel('Column group (optional)').fill('C');await page.getByLabel('Additional row groups').fill('B');await page.getByLabel('Additional column groups').fill('D');await page.getByLabel('Subtotals',{exact:true}).check();await page.locator('#pivot-aggregate').selectOption('2');await page.locator('#pivot-save').click();await expect(page.locator('#pivot-result tfoot')).toContainText('55');await expect(page.locator('#pivot-result tbody .pivot-subtotal').first()).toContainText('40');
 await page.getByRole('button',{name:'Add slicer'}).click();await page.getByLabel('Slicer 1 column').fill('E');await page.getByRole('button',{name:'Load slicer values'}).click();await page.getByLabel('Slicer 1 Online').check();await page.getByRole('button',{name:'Add slicer'}).click();await page.getByLabel('Slicer 2 column').fill('C');await page.getByRole('button',{name:'Load slicer values'}).nth(1).click();await page.getByLabel('Slicer 2 2026').check();await page.locator('#pivot-save').click();await expect(page.locator('#pivot-result tfoot')).toContainText('50');await expect(page.locator('#pivot-result tbody')).not.toContainText('West');
 await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await page.locator('#pivot-workspace summary').click();await expect(page.locator('#pivot-result tfoot')).toContainText('50');await expect(page.getByLabel('Slicer 1 Online')).toBeChecked();await expect(page.getByLabel('Slicer 2 2026')).toBeChecked();const snap=await savedSnapshot(page);expect(snap.version).toBe(7);
});

test('advanced chart visuals include combo secondary axes trendline histogram and inline sparkline',async({page})=>{
 await ready(page);for(const [r,row] of [['Month','Revenue','Margin'],['Jan','100','0.1'],['Feb','200','0.2'],['Mar','300','0.3'],['Apr','400','0.4']].entries())for(const [c,v] of row.entries())await edit(page,r,c,v);
 for(const [kind,range,name] of [['8','A1:C5','Combo'],['9','A1:B5','Trend'],['10','A1:B5','Histogram'],['11','A1:B5','Sparkline']]){await page.locator('#chart-selected').selectOption('-1');await page.locator('#chart-range').fill(range);await page.locator('#chart-kind').selectOption(kind);await page.locator('#chart-title').fill(name);await page.locator('#chart-add').click();}
 await expect(page.locator('.chart-card[data-kind="8"] [data-secondary-line]')).toBeVisible();await expect(page.locator('.chart-card[data-kind="9"] [data-trendline]')).toBeVisible();await expect(page.locator('.chart-card[data-kind="10"] rect[data-value]')).toHaveCount(2);
 // Sparkline target C1 is occupied; it must not hide the existing header.
 await expect(cell(page,0,2)).toHaveText('Margin');await page.locator('#chart-selected').selectOption('3');await page.locator('#chart-range').fill('D1:E5');await edit(page,0,3,'Period');await edit(page,0,4,'Trend');for(const [r,v] of [[1,'3'],[2,'5'],[3,'4'],[4,'8']])await edit(page,r,4,v);await page.locator('#chart-range').fill('D1:E5');await page.locator('#chart-update').click();await expect(cell(page,0,5).locator('[data-sparkline]')).toBeVisible();await page.getByRole('button',{name:'Save locally'}).click();await expect(page.locator('#result')).toContainText('saved locally');await page.reload();await ready(page);await expect(cell(page,0,5).locator('[data-sparkline]')).toBeVisible();
});

test('Juniper Works financial forecast illustrates the new analysis features',async({page})=>{
 await ready(page);await ribbon(page,'File');await page.getByRole('button',{name:'Templates',exact:true}).click();await page.getByRole('button',{name:'Use financial forecast'}).click();await expect(page.getByRole('button',{name:'Forecast',exact:true})).toBeVisible();await page.getByRole('button',{name:'Forecast',exact:true}).click();await expect(cell(page,1,1)).toHaveText('118600');await expect(page.locator('.chart-card[data-kind="8"] [data-secondary-line]')).toBeVisible();await expect(page.locator('.chart-card[data-kind="9"] [data-trendline]')).toBeVisible();await page.getByLabel('Go to cell').fill('L6');await page.getByRole('button',{name:'Go',exact:true}).click();await expect(cell(page,5,11).locator('[data-sparkline]')).toBeVisible();await page.getByRole('button',{name:'Returns',exact:true}).click();await expect(cell(page,7,1)).toContainText('0.124176');await expect(cell(page,8,1)).toContainText('17.798469');await page.getByRole('button',{name:'Sales detail',exact:true}).click();await page.locator('#pivot-workspace summary').click();await expect(page.locator('#pivot-result tfoot')).toContainText('98600');
});
