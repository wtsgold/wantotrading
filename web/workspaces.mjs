// SPDX-License-Identifier: AGPL-3.0-only
import {runtimeAccess} from './runtime-access.mjs';
import {runtimeNetwork} from "./runtime-network.mjs";
import {createServer,request} from 'node:http';
import {spawn,execFile} from 'node:child_process';
import {promisify} from 'node:util';
const runFile=promisify(execFile);
import {randomBytes,createHash} from 'node:crypto';
import {readFileSync,writeFileSync,mkdirSync,copyFileSync,existsSync} from 'node:fs';
import {join,dirname,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {ObjectId} from 'mongodb';

const here=dirname(fileURLToPath(import.meta.url));
const hash=s=>createHash('sha256').update(s).digest('hex');
const names={world:'全球动态',intel:'情报中心',research:'股票研究',markets:'市场热力图'};
const apps={world:'world-monitor',intel:'osiris',research:'tick-stock-panel',markets:'openstock'};
const pause=ms=>new Promise(ok=>setTimeout(ok,ms));
const cookie=(req,name)=>(req.headers.cookie||'').split(';').map(x=>x.trim()).find(x=>x.startsWith(name+'='))?.slice(name.length+1);

export async function createWorkspaces({db,state,mainOrigin,descriptors={},marketBinary,mongoBinary,publicDeployment=false,localUsers=[]}) {
 const gates=new Map(),running=new Map(),starting=new Map();let closed=false;
 await db.collection('web_workspace_grants').createIndex({expiresAt:1},{expireAfterSeconds:0});
 await db.collection('web_workspace_tickets').createIndex({expiresAt:1},{expireAfterSeconds:0});
 async function identity(sessionId,userId){
  if(typeof userId!=='string'||!ObjectId.isValid(userId))return null;
  const [session,user]=await Promise.all([db.collection('session').findOne({_id:sessionId,expiresAt:{$gt:new Date()}}),db.collection('user').findOne({_id:new ObjectId(userId)})]);
  return session&&String(session.userId)===userId&&user&&!user.banned?user:null;
 }
 async function stop(key){const row=running.get(key);if(!row)return;running.delete(key);row.child.stdin.end();await Promise.race([new Promise(ok=>row.child.once('exit',ok)),pause(12000)]);if(row.child.exitCode===null){if(row.container)await runFile('docker',['stop','--time','10',row.container],{windowsHide:true}).catch(()=>{});row.child.kill();}}
 async function launchProcess(key,userId,descriptor,account){
  if(running.has(key)){running.get(key).last=Date.now();return running.get(key);}
  if(starting.has(key))return starting.get(key);
  if(running.size+starting.size>=Number(descriptor.maxInstances||12))throw Error('工作台容量已满，请稍后再试');
  const job=(async()=>{
   const dir=join(state,'users',hash(userId),'modules',descriptor.key);mkdirSync(dir,{recursive:true,mode:0o700});
   const config={...descriptor,identity:account?{id:userId,name:account.name,email:account.email}:undefined,application:apps[descriptor.key],state:dir,port:0,marketBinary,mongo:descriptor.mongo||mongoBinary};
   if(descriptor.archive&&!descriptor.image){const name=descriptor.key==='world'?'worldmonitor-source.zip':'source.zip';if(!existsSync(join(dir,name)))copyFileSync(descriptor.archive,join(dir,name));}
   if(descriptor.key==='research')config.server=resolve(here,'../integrations/stock-panels/server.mjs');
   else if(descriptor.key==='markets')config.server=resolve(here,'../integrations/stock-panels/server.mjs');
   else config.server=resolve(here,'../integrations',apps[descriptor.key],'server.mjs');
   if(descriptor.image){config.root='/module';config.state='/data';config.port=8787;config.bindHost='0.0.0.0';config.mongo='/usr/bin/mongod';config.python='/module/backend/.venv/bin/python';config.marketBinary='/app/bin/wanto-market-worker';config.server='/app/integrations/'+(descriptor.key==='research'||descriptor.key==='markets'?'stock-panels':apps[descriptor.key])+'/server.mjs';}const controlDir=join(state,'controls');mkdirSync(controlDir,{recursive:true,mode:0o700});const path=join(controlDir,hash(key)+'.json');writeFileSync(path,JSON.stringify(config),{mode:0o600});
   if(publicDeployment&&!descriptor.image)throw Error('工作台公开部署需要独立隔离镜像');
   if(descriptor.image&&!/^[a-z0-9][a-z0-9./:_@-]{1,200}$/i.test(descriptor.image))throw Error('工作台镜像无效');
   const network=descriptor.image?await runtimeNetwork():null;const container=descriptor.image?'wanto-module-'+hash(key).slice(0,12)+'-'+randomBytes(4).toString('hex'):null;
   const child=container?spawn('docker',['run','--rm','--init','-i','--network',network,'--dns','1.1.1.1','--dns','8.8.8.8','--name',container,'--memory=2048m','--cpus=2','--pids-limit=256','--cap-drop=ALL','--security-opt=no-new-privileges','--read-only','--tmpfs','/tmp:rw,nosuid,size=256m','--publish','127.0.0.1::8787','--mount','type=bind,source='+dir+',target=/data','--mount','type=bind,source='+path+',target=/run/wanto-runtime.json,readonly',descriptor.image,'node','/app/web/module-worker.mjs','/run/wanto-runtime.json'],{windowsHide:true,stdio:['pipe','pipe','pipe']}):spawn(process.execPath,[join(here,'module-worker.mjs'),path],{windowsHide:true,stdio:['pipe','pipe','pipe'],env:{PATH:process.env.PATH,SYSTEMROOT:process.env.SYSTEMROOT,TEMP:process.env.TEMP,TMP:process.env.TMP,HOME:dir,USERPROFILE:dir,APPDATA:join(dir,'appdata'),LOCALAPPDATA:join(dir,'localappdata'),NEXT_TELEMETRY_DISABLED:'1',NODE_OPTIONS:'--max-old-space-size=1536'}});
   // No private upstream diagnostics are sent to clients or source archives.
   child.stderr.on('data',()=>{});let buffer='';
   try{
    const ready=await new Promise((ok,no)=>{const timer=setTimeout(()=>no(Error('工作台启动超时')),120000);const fail=()=>{clearTimeout(timer);no(Error('工作台启动失败'));};child.once('error',fail);child.once('exit',fail);child.stdout.on('data',chunk=>{buffer+=chunk;if(buffer.length>16384)return fail();const nl=buffer.indexOf('\n');if(nl<0)return;try{const value=JSON.parse(buffer.slice(0,nl));if(!/^http:\/\/127\.0\.0\.1:\d+$/.test(value.url)||! /^[a-f0-9]{64}$/.test(value.token))throw Error();clearTimeout(timer);ok(value);}catch{fail();}});});
    const internalUrl=ready.url;if(container){const {stdout}=await runFile('docker',['port',container,'8787/tcp'],{windowsHide:true,timeout:10000});const match=stdout.trim().match(/^127\.0\.0\.1:(\d+)$/);if(!match)throw Error('工作台网络映射失败');ready.url='http://127.0.0.1:'+match[1];}const jar=new Map();const claim=await fetch(ready.url+'/dashboard?lang=zh-CN&_opentern_token='+ready.token,{redirect:'manual',headers:{host:new URL(internalUrl).host},signal:AbortSignal.timeout(45000)});
    for(const item of claim.headers.getSetCookie()){const pair=item.split(';')[0],at=pair.indexOf('=');jar.set(pair.slice(0,at),pair.slice(at+1));}
    if(claim.status!==303)throw Error('工作台初始化失败');
    const row={child,container,url:ready.url,internalUrl,jar,last:Date.now(),entry:claim.headers.get('location')||'/dashboard',userId};running.set(key,row);child.once('exit',()=>{if(container)runFile('docker',['rm','--force',container],{windowsHide:true}).catch(()=>{});if(running.get(key)===row)running.delete(key);});return row;
   }catch(e){child.stdin.end();if(container)await runFile('docker',['stop','--time','10',container],{windowsHide:true}).catch(()=>{});if(child.exitCode===null)child.kill();throw e;}
  })().finally(()=>starting.delete(key));starting.set(key,job);return job;
 }
 for(const [key,descriptor] of Object.entries(descriptors)){
  if(!apps[key]||!descriptor.image&&(!descriptor.root||!existsSync(descriptor.root)))throw Error('Invalid integrated workspace configuration');
  const d={...descriptor,key};let origin;
  const host=createServer(async(req,res)=>{
   const deny=(status,text)=>{res.writeHead(status,{'content-type':'text/plain; charset=utf-8','cache-control':'no-store'});res.end(text);};
   res.setHeader('referrer-policy','no-referrer');res.setHeader('x-content-type-options','nosniff');res.setHeader('cache-control','no-store');
   try{
    if(closed||req.headers.host!==new URL(origin).host)return deny(403,'访问地址无效');
    if(req.headers.origin&&req.headers.origin!==origin)return deny(403,'不允许跨站操作');
    if(!['GET','HEAD','OPTIONS'].includes(req.method)&&req.headers.origin!==origin&&req.headers['sec-fetch-site']!=='same-origin')return deny(403,'需要同源操作');
    const url=new URL(req.url,origin),cookieName='wanto_workspace_'+key;
    if(url.pathname==='/_wanto/claim'){
     if(req.method!=='GET'||!['same-origin','same-site'].includes(req.headers['sec-fetch-site']))return deny(403,'请从已登录的主工作台打开此页面');
     const ticket=url.searchParams.get('ticket');if(!/^[a-f0-9]{64}$/.test(ticket||''))return deny(401,'请从主工作台重新打开');
     const grant=await db.collection('web_workspace_tickets').findOneAndDelete({_id:hash(ticket),module:key,expiresAt:{$gt:new Date()}});
     if(!grant||!await identity(grant.sessionId,grant.userId))return deny(401,'登录已失效，请从主工作台重新打开');
     const token=randomBytes(32).toString('hex');await db.collection('web_workspace_grants').insertOne({_id:hash(token),module:key,userId:grant.userId,sessionId:grant.sessionId,expiresAt:grant.sessionExpires});
     res.writeHead(303,{location:key==='research'?'/global-research':'/dashboard','set-cookie':`${cookieName}=${token}; Path=/; HttpOnly; SameSite=Lax${origin.startsWith('https:')?'; Secure':''}`});return res.end();
    }
    const token=cookie(req,cookieName);if(!/^[a-f0-9]{64}$/.test(token||''))return deny(401,'请先登录 wantotrading，再打开此工作台');
    const grant=await db.collection('web_workspace_grants').findOne({_id:hash(token),module:key,expiresAt:{$gt:new Date()}});
    const account=grant?await identity(grant.sessionId,grant.userId):null;if(!account)return deny(401,'登录已失效，请回到主工作台登录');
    if(!runtimeAccess({user:account,image:descriptor.image,publicDeployment,localUsers}))return deny(403,'此账号尚未获准在本机运行工作台');
    if(url.pathname==='/_wanto/language'&&req.method==='POST'){
     if(req.headers.origin!==origin)return deny(403,'Invalid origin');let text='';for await(const chunk of req){text+=chunk;if(text.length>1024)return deny(413,'Too large');}let data;try{data=JSON.parse(text);}catch{return deny(400,'Invalid language');}if(!['en','zh'].includes(data.language))return deny(400,'Invalid language');const row=await launchProcess(grant.userId+':'+key,grant.userId,{...descriptor,key},account);row.jar.set('NEXT_LOCALE',data.language);res.writeHead(200,{'content-type':'application/json'});return res.end('{"ok":true}');
    }
    if(url.pathname==='/_wanto/storage.js'){
     res.writeHead(200,{'content-type':'text/javascript; charset=utf-8'});
     const saved=await db.collection('web_module_preferences').findOne({_id:grant.userId+':'+key});return res.end(storageBootstrap(hash(grant.userId).slice(0,24),mainOrigin,saved?.values||{}));
    }
    if(url.pathname==='/_wanto/preferences'&&req.method==='POST'){
     let data='',size=0;for await(const chunk of req){size+=chunk.length;if(size>1048576)return deny(413,'设置过大');data+=chunk;}let value;try{value=JSON.parse(data);}catch{return deny(400,'设置格式无效');}
     if(!value||typeof value!=='object'||Array.isArray(value)||Object.keys(value).length>200||Object.entries(value).some(([k,v])=>k.length>160||/(?:secret|token|password|api.?key|auth)/i.test(k)||v!==null&&(typeof v!=='string'||v.length>65536)))return deny(400,'设置格式无效');
     await db.collection('web_module_preferences').updateOne({_id:grant.userId+':'+key},{$set:{userId:grant.userId,module:key,values:value,updatedAt:new Date()}},{upsert:true});res.writeHead(200,{'content-type':'application/json'});return res.end('{"ok":true}');
    }
    // Credentials/account changes are owned by the single main identity service.
    if(/^\/api\/auth\/(sign-up|sign-in|sign-out|change|update|delete|reset|forget|admin)/.test(url.pathname))return deny(403,'请在主工作台管理账号');
    const row=await launchProcess(grant.userId+':'+key,grant.userId,d,account);row.last=Date.now();
    const upstream=new URL(row.url),internal=new URL(row.internalUrl),headers={...req.headers,host:internal.host,'accept-encoding':'identity',cookie:[...row.jar].map(([k,v])=>k+'='+v).join('; ')};
    delete headers['x-forwarded-for'];delete headers['x-real-ip'];delete headers['x-wanto-market-token'];if(req.headers.origin)headers.origin=internal.origin;
    if(req.headers.referer?.startsWith(origin))headers.referer=row.internalUrl+new URL(req.headers.referer).pathname;
    const path=url.pathname==='/dashboard'&&key==='research'?'/global-research'+url.search:url.pathname+url.search;
    const proxy=request({hostname:'127.0.0.1',port:upstream.port,path,method:req.method,headers,timeout:120000},up=>{
     const out={...up.headers};delete out['set-cookie'];delete out['content-security-policy'];delete out['x-frame-options'];delete out['content-length'];delete out['transfer-encoding'];
     out['content-security-policy']=`frame-ancestors ${mainOrigin}; object-src 'none'; base-uri 'self'`;
     out['referrer-policy']='no-referrer';out['cache-control']='no-store';
     for(const item of up.headers['set-cookie']||[]){const pair=item.split(';')[0],at=pair.indexOf('=');row.jar.set(pair.slice(0,at),pair.slice(at+1));}
     if(out.location?.startsWith(row.internalUrl))out.location=out.location.replace(row.internalUrl,origin);
     if(String(out['content-type']).includes('text/html')){
      const chunks=[];let size=0;up.on('data',c=>{size+=c.length;if(size>12*1024*1024){proxy.destroy();return;}chunks.push(c);});
      up.on('end',()=>{if(res.destroyed)return;let html=Buffer.concat(chunks).toString('utf8');html=html.replace(/<head([^>]*)>/i,'<head$1><script src="/_wanto/storage.js"></script>');res.writeHead(up.statusCode,out);res.end(html);});
     }else{res.writeHead(up.statusCode,out);up.pipe(res);}
    });proxy.on('timeout',()=>proxy.destroy());proxy.on('error',()=>{if(!res.headersSent)deny(502,'工作台暂时不可用，请重试');else res.end();});req.pipe(proxy);res.once('close',()=>proxy.destroy());
   }catch(e){if(!res.headersSent)deny(503,e.message?.startsWith('工作台')?e.message:'工作台暂时不可用，请重试');else res.end();}
  });
  host.requestTimeout=150000;await new Promise((ok,no)=>{host.once('error',no);host.listen(descriptor.port??0,'127.0.0.1',ok);});
  origin=descriptor.publicUrl||'http://127.0.0.1:'+host.address().port;const parsed=new URL(origin);
  if(parsed.origin!==origin||!['http:','https:'].includes(parsed.protocol)||parsed.protocol==='http:'&&parsed.hostname!=='127.0.0.1')throw Error('Workspace public URLs must be HTTPS origins');
  gates.set(key,{host,origin,d});
 }
 const timer=setInterval(()=>{for(const[key,row]of running)if(Date.now()-row.last>20*60000)stop(key).catch(()=>{});},60000);timer.unref();
 return {
  origins:[...gates.values()].map(g=>g.origin),
  list(){return Object.entries(names).map(([key,name])=>({key,name,available:gates.has(key)}));},
  async claim(key,session,userId){const gate=gates.get(key);if(!gate)throw Error('此完整工作台尚未安装');const account=await identity(session._id,userId);if(!runtimeAccess({user:account,image:gate.d.image,publicDeployment,localUsers}))throw Object.assign(Error('此账号尚未获准在本机运行工作台'),{status:403});const raw=randomBytes(32).toString('hex');await db.collection('web_workspace_tickets').insertOne({_id:hash(raw),module:key,userId,sessionId:session._id,sessionExpires:session.expiresAt,expiresAt:new Date(Date.now()+60000)});return {url:gate.origin+'/_wanto/claim?ticket='+raw,origin:gate.origin};},
  async close(){closed=true;clearInterval(timer);for(const g of gates.values()){g.host.closeAllConnections();await new Promise(ok=>g.host.close(ok));}await Promise.allSettled([...starting.values()]);await Promise.allSettled([...running.keys()].map(stop));},
 };
}

export function storageBootstrap(namespace,parent,snapshot={}){
 // Separate all persistent browser storage between identities, even after logout
 // and another person's login in the same browser. Upstream APIs are also isolated.
 return `(()=>{const prefix=${JSON.stringify('wanto:'+namespace+':')},saved=${JSON.stringify(snapshot)};for(const[k,v]of Object.entries(saved))localStorage.setItem(prefix+k,v);localStorage.setItem(prefix+'opendevsociety-donate-popup-dismissed',String(Date.now()));if(!localStorage.getItem(prefix+'worldmonitor-theme'))localStorage.setItem(prefix+'worldmonitor-theme','dark');let timer;const sync=()=>{clearTimeout(timer);timer=setTimeout(()=>{const value={};for(const k of Object.keys(localStorage))if(!/(secret|token|password|api.?key|auth)/i.test(k)){const v=localStorage.getItem(k);if(v?.length<=65536)value[k]=v;}fetch('/_wanto/preferences',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(value)}).catch(()=>{});},500);};for(const name of ['localStorage','sessionStorage']){const store=window[name],api={getItem:k=>store.getItem(prefix+k),setItem:(k,v)=>{store.setItem(prefix+k,v);if(name==='localStorage')sync();},removeItem:k=>{store.removeItem(prefix+k);if(name==='localStorage')sync();},clear:()=>{for(const k of Object.keys(store))if(k.startsWith(prefix))store.removeItem(k)},key:i=>Object.keys(store).filter(k=>k.startsWith(prefix))[i]?.slice(prefix.length)||null};Object.defineProperty(api,'length',{configurable:true,get:()=>Object.keys(store).filter(k=>k.startsWith(prefix)).length});Object.defineProperty(window,name,{value:new Proxy(api,{get:(o,k)=>typeof k==='symbol'?Reflect.get(o,k):k in o?o[k]:api.getItem(k),set:(o,k,v)=>(api.setItem(k,v),true),ownKeys:()=>Object.keys(store).filter(k=>k.startsWith(prefix)).map(k=>k.slice(prefix.length)),getOwnPropertyDescriptor:()=>({configurable:true,enumerable:true})})});}const open=indexedDB.open.bind(indexedDB),drop=indexedDB.deleteDatabase.bind(indexedDB);indexedDB.open=(n,v)=>open(prefix+n,v);indexedDB.deleteDatabase=n=>drop(prefix+n);if('serviceWorker'in navigator)navigator.serviceWorker.register=()=>Promise.reject(Error('Managed by wantotrading'));window.addEventListener('message',e=>{if(e.origin===${JSON.stringify(parent)}&&e.data?.type==='wanto-signout')location.replace('about:blank')});})();`;
}
