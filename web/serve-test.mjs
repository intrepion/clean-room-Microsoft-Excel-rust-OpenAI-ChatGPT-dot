import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { resolve, extname, sep } from 'node:path';
const root=resolve('dist'), base=process.env.CELLWEAVE_BASE||'/';
const types={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.wasm':'application/wasm','.css':'text/css'};
createServer(async(req,res)=>{
  try{
    const url=new URL(req.url,'http://127.0.0.1');
    if(!url.pathname.startsWith(base)){res.writeHead(404).end();return;}
    const name=decodeURIComponent(url.pathname.slice(base.length))||'index.html';
    const file=resolve(root,name);
    if(!file.startsWith(root+sep)){res.writeHead(404).end();return;}
    const bytes=await readFile(file);
    res.writeHead(200,{'Content-Type':types[extname(file)]||'application/octet-stream'}).end(bytes);
  }catch{res.writeHead(404).end();}
}).listen(4189,'127.0.0.1');
