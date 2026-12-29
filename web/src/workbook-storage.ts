// One transaction owns the baseline and recovery draft for this app scope.
// The original localStorage snapshots are never deleted by migration.
export type Snapshot={saved:string|null,draft:string|null};
const EMPTY:Snapshot={saved:null,draft:null};
const database='cellweave-workbooks';
const store='workbooks';
function open():Promise<IDBDatabase>{
 return new Promise((resolve,reject)=>{
  const req=indexedDB.open(database,1);
  req.onupgradeneeded=()=>req.result.createObjectStore(store);
  req.onerror=()=>reject(req.error);
  req.onblocked=()=>reject(Error('Workbook storage is blocked by another tab.'));
  req.onsuccess=()=>resolve(req.result);
 });
}
function normalize(value:unknown):Snapshot{
 if(value===undefined)return {...EMPTY};
 if(!value||typeof value!=='object')throw Error('Invalid local workbook snapshot.');
 const {saved,draft}=value as Snapshot;
 if((saved!==null&&typeof saved!=='string')||(draft!==null&&typeof draft!=='string'))throw Error('Invalid local workbook snapshot.');
 return {saved,draft};
}
export async function readSnapshot(scope:string):Promise<Snapshot>{
 const db=await open();
 try{return await new Promise((resolve,reject)=>{
  const tx=db.transaction(store,'readonly'), req=tx.objectStore(store).get(scope);
  let value:Snapshot;
  req.onsuccess=()=>{try{value=normalize(req.result);}catch(error){reject(error);}};
  tx.oncomplete=()=>resolve(value);
  tx.onabort=()=>reject(tx.error??Error('Workbook storage read aborted.'));
  tx.onerror=()=>reject(tx.error);
 });}finally{db.close();}
}
export async function writeSnapshot(scope:string,expected:Snapshot,next:Snapshot):Promise<void>{
 const db=await open();
 try{await new Promise<void>((resolve,reject)=>{
  const tx=db.transaction(store,'readwrite'), records=tx.objectStore(store), req=records.get(scope);
  let reason:unknown;
  req.onsuccess=()=>{
   try{
    const actual=normalize(req.result);
    if(actual.saved!==expected.saved||actual.draft!==expected.draft)throw Error('Another tab changed the local workbook. Download your current workbook before reloading.');
    records.put(next,scope);
   }catch(error){reason=error;tx.abort();}
  };
  tx.oncomplete=()=>resolve();
  tx.onabort=()=>reject(reason??tx.error??Error('Workbook save aborted.'));
  tx.onerror=()=>reject(reason??tx.error);
 });}finally{db.close();}
}
