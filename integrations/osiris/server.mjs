// SPDX-License-Identifier: MIT
// A separate loopback-only application, with no native command/data bridge.
import {localeClient,localeResponse} from "../shared/locale.mjs";
import {createServer} from 'node:http';import {randomBytes,timingSafeEqual} from 'node:crypto';import {readFileSync,existsSync} from 'node:fs';import {createRequire} from 'node:module';import {join} from 'node:path';import {fileURLToPath,pathToFileURL} from 'node:url';
const same=(a,b)=>typeof a==='string'&&/^[a-f0-9]{64}$/.test(a)&&timingSafeEqual(Buffer.from(a),Buffer.from(b));
export async function startHost({root,port=0,bindHost='127.0.0.1',parentInput=process.stdin,handlerFactory}){
 process.env.NEXT_TELEMETRY_DISABLED='1';process.env.SHARED_SEARCH_URL='off';
 for(const key of ['SCANNER_URL','SCANNER_KEY','GITHUB_WEBHOOK_SECRET','GITHUB_WEBHOOK_FORWARD_URL','BASEMAP_URL','BASEMAP_TILESET'])delete process.env[key];
 const token=randomBytes(32).toString('hex');let app;
 if(!handlerFactory){process.chdir(root);const buildConfig=join(root,'.next/required-server-files.json');
  // Use the already-built production config, as the market host does. Loading
  // next.config.ts again invokes SWC/npm and can download a compiler on launch.
  if(existsSync(buildConfig)){const conf=JSON.parse(readFileSync(buildConfig,'utf8')).config;if(conf){conf.distDir='.next';conf.outputFileTracingRoot=root;if(conf.turbopack)conf.turbopack.root=root;process.env.__NEXT_PRIVATE_STANDALONE_CONFIG=JSON.stringify(conf);}}
  const next=createRequire(join(root,'package.json'))('next');app=next({dev:false,dir:root,hostname:'127.0.0.1',port});await app.prepare();}
 const handle=handlerFactory?await handlerFactory():app.getRequestHandler();let origin='';
 const host=createServer(async(req,res)=>{try{
  const deny=(status,text)=>{res.writeHead(status,{'content-type':'text/plain; charset=utf-8','cache-control':'no-store'});res.end(text);};
  if(req.headers.host!==new URL(origin).host||req.headers.origin&&req.headers.origin!==origin)return deny(403,'Invalid origin');
  const url=new URL(req.url,origin),claim=url.searchParams.get('_opentern_token');if(claim&&same(claim,token)){url.searchParams.delete('_opentern_token');res.writeHead(303,{location:url.pathname+url.search,'set-cookie':`opentern_osiris=${token}; HttpOnly; SameSite=Strict; Path=/`,'referrer-policy':'no-referrer','cache-control':'no-store'});return res.end();}
  const cookie=(req.headers.cookie||'').split(';').map(x=>x.trim()).find(x=>x.startsWith('opentern_osiris='))?.slice('opentern_osiris='.length);
  if(!same(cookie,token))return deny(403,'Open OSIRIS from Opentern');
  res.setHeader('referrer-policy','no-referrer');res.setHeader('x-content-type-options','nosniff');
  if(/^\/api\/(github-webhook|scanner|mcp|sdk)(\/|$)/.test(url.pathname))return deny(403,'Not enabled in this local integration');
  if(url.pathname==='/opentern-health'){res.writeHead(200,{'content-type':'application/json'});return res.end('{"application":"osiris","local":true}');}
  if(url.pathname==='/opentern-locale.mjs'){res.writeHead(200,{'content-type':'text/javascript; charset=utf-8','cache-control':'no-store'});return res.end(readFileSync(new URL('./locale.mjs',import.meta.url)));}
  if(url.pathname==='/opentern-addon.mjs'){res.writeHead(200,{'content-type':'text/javascript; charset=utf-8'});return res.end(readFileSync(new URL('./addon.mjs',import.meta.url)));}
  if(url.pathname==='/opentern-license'){res.writeHead(200,{'content-type':'text/plain; charset=utf-8'});return res.end(readFileSync(join(root,'LICENSE')));}
  if(url.pathname==='/wanto-global-language.mjs'){res.writeHead(200,{'content-type':'text/javascript; charset=utf-8','cache-control':'no-store'});return res.end(localeClient());}
  localeResponse(req,res,'intel');
  await handle(req,res);
 }catch{if(!res.headersSent)res.writeHead(502);res.end('Local application request failed');}});
 await new Promise((ok,no)=>{host.once('error',no);host.listen(port,bindHost,ok);});origin='http://127.0.0.1:'+host.address().port;
 const close=async()=>{host.closeAllConnections();await new Promise(ok=>host.close(ok));await app?.close();};
 if(parentInput){parentInput.resume();parentInput.once('end',()=>close().finally(()=>process.exit(0)));}
 return {url:origin,token,close};
}
if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){const emit=process.stdout.write.bind(process.stdout);process.stdout.write=process.stderr.write.bind(process.stderr);const config=JSON.parse(readFileSync(process.argv[2],'utf8'));const host=await startHost(config);emit(JSON.stringify({url:host.url,token:host.token})+'\n');}
