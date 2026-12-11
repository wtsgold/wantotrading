// SPDX-License-Identifier: AGPL-3.0-only
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {randomBytes} from 'node:crypto';
import {readFileSync,mkdirSync,existsSync,createReadStream} from 'node:fs';
import {resolve,join,dirname} from 'node:path';
import {pathToFileURL,fileURLToPath} from 'node:url';
import {MongoClient} from 'mongodb';
import {fromNodeHeaders} from 'better-auth/node';
import {createAuth,userKey} from './auth.mjs';
import {runtimeAccess,localRuntimeUsers} from './runtime-access.mjs';
import {createWorkspaces} from './workspaces.mjs';
import {createAnalysis} from './analysis.mjs';
import {createAlerts} from './alerts.mjs';
import {createTerminals} from './terminal.mjs';
import {createSync,deviceHash,deviceLogin} from './sync.mjs';
import {createAgent} from './agent.mjs';
import {localeClient} from '../integrations/shared/locale.mjs';
import {createMarketClient} from '../integrations/stock-panels/market-client.mjs';
import {createIntelligence,providerJson} from './intelligence.mjs';
import {preferences,defaults,marketRequest,fail} from './model.mjs';

const here=dirname(fileURLToPath(import.meta.url));
const assets=new Map([['/','index.html'],['/index.html','index.html'],['/main.mjs','main.mjs'],['/chart.mjs','chart.mjs'],['/styles.css','styles.css'],['/favicon.svg','favicon.svg'],['/world.json','world.json'],['/analysis-ui.mjs','analysis-ui.mjs'],['/study-chart.mjs','study-chart.mjs'],['/study-render.mjs','study-render.mjs'],['/terminal-ui.mjs','terminal-ui.mjs'],['/agent-ui.mjs','agent-ui.mjs']]);
const mime={'.html':'text/html; charset=utf-8','.mjs':'text/javascript; charset=utf-8','.css':'text/css; charset=utf-8','.svg':'image/svg+xml','.json':'application/json'};
const oid=id=>userKey(id),uid=id=>String(id),reEscape=s=>s.replace(/[.*+?^${}()|[\]\\]/g,'\\$&');
const localIP=ip=>['127.0.0.1','::1','::ffff:127.0.0.1'].includes(ip);
const summary=u=>({id:uid(u._id),name:u.name,email:u.email,role:u.role||'user',disabled:u.banned===true,createdAt:u.createdAt,updatedAt:u.updatedAt});
async function body(req,max=32768){
 if(!req.headers['content-type']?.startsWith('application/json'))throw fail(415,'请使用JSON请求');
 const parts=[];let size=0;for await(const chunk of req){size+=chunk.length;if(size>max)throw fail(413,'请求内容过大');parts.push(chunk);}
 try{return JSON.parse(Buffer.concat(parts).toString('utf8'));}catch{throw fail(400,'请求格式无效');}
}
export async function startWeb(config,{database,marketClient,intelligence,terminalDiagnostics}={}){
 const host=config.host||'127.0.0.1',port=config.port??8787;
 const localUsers=localRuntimeUsers(config.localRuntimeUsers);
 if(typeof config.authSecret!=='string'||config.authSecret.length<32)throw Error('Configure a private auth secret before starting the web service');
 if(!database&&!config.mongoUri)throw Error('Configure the independent web database');
 if(!marketClient&&(!config.worker||!existsSync(config.worker)))throw Error('Build or configure the headless market worker first');
 const state=resolve(config.dataDir||'web-data');mkdirSync(state,{recursive:true});
 const mongo=database?null:new MongoClient(config.mongoUri,{serverSelectionTimeoutMS:10000});await mongo?.connect();const db=database||mongo.db(config.database||'wantotrading_web');
 await Promise.all([
  db.collection('user').createIndex({email:1},{unique:true}),db.collection('session').createIndex({token:1},{unique:true}),
  db.collection('session').createIndex({expiresAt:1},{expireAfterSeconds:0}),db.collection('session').createIndex({userId:1}),
  db.collection('account').createIndex({providerId:1,accountId:1},{unique:true}),db.collection('web_audit').createIndex({at:-1}),
 ]);
 const market=marketClient||createMarketClient(resolve(config.worker),join(state,'market-cache'));
 const feeds=intelligence||createIntelligence(market);
 const sync=createSync({db});
 const saveTimezone=async(userId,timezone)=>{const current=await sync.current(userId),data=structuredClone(current.data);data.settings={...data.settings,display_timezone:JSON.stringify({Zone:timezone})};await sync.exchange(userId,{version:current.version,base:current.data,data});};
 const agent=createAgent({db,secret:config.authSecret,sync,market:{call:query=>sharedMarket(query)}});
 await db.collection('web_agent_messages').createIndex({userId:1,at:-1});
 await db.collection('web_device_sessions').createIndex({expiresAt:1},{expireAfterSeconds:0});
 let auth,origin,workspaces,analysis,alerts,terminals,guests,ready=false,closing=false;const limits=new Map(),cache=new Map(),inflight=new Map();
 await db.collection('web_guests').createIndex({expiresAt:1},{expireAfterSeconds:0});
 const take=(key,max,windowMs=60000)=>{const now=Date.now();let slot=limits.get(key);if(!slot||now>=slot.until){slot={until:now+windowMs,count:0};limits.set(key,slot);}if(++slot.count>max)throw fail(429,'请求过于频繁，请稍后再试');if(limits.size>10000)for(const[k,v]of limits)if(v.until<now)limits.delete(k);};
 const sharedMarket=async query=>{const key=JSON.stringify(query),old=cache.get(key),ttl=['catalog','search'].includes(query.method)?300000:query.method==='bars'?20000:60000;if(old&&Date.now()<old.until)return old.value;if(inflight.has(key))return inflight.get(key);const job=market.call(query).then(value=>{if(cache.size>=128)cache.delete(cache.keys().next().value);cache.set(key,{value,until:Date.now()+ttl});return value;}).finally(()=>inflight.delete(key));inflight.set(key,job);return job;};
 const server=createServer(async(req,res)=>{
  const json=(status,value)=>{res.writeHead(status,{'content-type':'application/json; charset=utf-8','cache-control':'no-store'});res.end(JSON.stringify(value));};
  try{
   res.setHeader('referrer-policy','no-referrer');res.setHeader('x-content-type-options','nosniff');res.setHeader('x-frame-options','DENY');
   res.setHeader('content-security-policy',`default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-src 'self' ${workspaces?.origins.join(' ')||''}; font-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'`);
   if(!ready)return json(503,{error:'服务正在启动'});
   if(req.headers.host!==new URL(origin).host)throw fail(403,'访问地址无效');
   if(req.headers.origin&&req.headers.origin!==origin||req.headers['sec-fetch-site']==='cross-site')throw fail(403,'不允许跨站访问');
   if(!['GET','HEAD'].includes(req.method)&&req.headers.origin!==origin)throw fail(403,'此操作需要同源访问');
   // Do not trust spoofed forwarding headers. A deployment proxy is opt-in and
   // only accepted on loopback, with its app port kept private by deployment.
   const peer=req.socket.remoteAddress||'unknown';
   const trusted=(config.trustedProxyPeers||[]).includes(peer.replace(/^::ffff:/,''))||config.trustLoopbackProxy&&localIP(peer);
   const forwarded=String(req.headers['x-forwarded-for']||peer).split(',').at(-1).trim();
   const ip=trusted&&/^[a-f0-9:.]+$/i.test(forwarded)?forwarded:peer;
   req.headers['x-forwarded-for']=ip;delete req.headers['x-real-ip'];delete req.headers['cf-connecting-ip'];
   const url=new URL(req.url,origin),path=url.pathname;
   if(path==='/language.mjs'&&req.method==='GET'){res.writeHead(200,{'content-type':'text/javascript; charset=utf-8','cache-control':'no-cache'});return res.end(localeClient());}
   if(path==='/healthz')return json(200,{ready:true,service:'wantotrading-web'});
   if(path==='/api/bootstrap')return json(200,{localOwner:config.localFirstOwner===true&&host==='127.0.0.1'&&localIP(new URL(origin).hostname)&&await db.collection('user').countDocuments({role:'admin'})===0,registrationOpen:(await db.collection('web_meta').findOne({_id:'settings'}))?.registrationOpen!==false});
   if(path.startsWith('/api/auth/')){
    const operation=path.slice('/api/auth/'.length);
    const allowed=new Set(['sign-up/email','sign-in/email','sign-out','get-session','change-password','update-user','list-sessions','revoke-session','revoke-other-sessions']);
    if(!allowed.has(operation))throw fail(404,'此账号操作未开放');
    take('auth:'+ip,80);
    if(operation==='sign-up/email'&&(await db.collection('web_meta').findOne({_id:'settings'}))?.registrationOpen===false)throw fail(403,'站点暂时关闭注册');
    const headers=fromNodeHeaders(req.headers);let encoded;
    if(!['GET','HEAD'].includes(req.method)){
     const input=await body(req,16384),fields={'sign-up/email':['email','password','name','rememberMe'],'sign-in/email':['email','password','rememberMe'],'sign-out':[],'update-user':['name'],'change-password':['currentPassword','newPassword','revokeOtherSessions'],'revoke-session':['token'],'revoke-other-sessions':[]}[operation];
     if(!input||Array.isArray(input)||typeof input!=='object'||fields&&Object.keys(input).some(k=>!fields.includes(k)))throw fail(400,'账号请求包含不允许修改的字段');
     if(input.name!==undefined&&(typeof input.name!=='string'||!input.name.trim()||input.name.length>80))throw fail(400,'昵称须为1至80个字符');
     encoded=JSON.stringify(input);
    }
    const reply=await auth.handler(new Request(origin+req.url,{method:req.method,headers,body:encoded}));
    const out={};for(const[k,v]of reply.headers)if(k!=='set-cookie')out[k]=v;const cookies=reply.headers.getSetCookie();if(cookies.length)out['set-cookie']=cookies;
    res.writeHead(reply.status,out);return res.end(Buffer.from(await reply.arrayBuffer()));
   }
   if(path==='/license'){res.writeHead(200,{'content-type':'text/plain; charset=utf-8'});return res.end(readFileSync(join(here,'LICENSE')));}
   if(path==='/source'){const ref=/^[a-f0-9]{40}$/.test(config.sourceCommit||'')?config.sourceCommit:'dev/custom-indicators';res.writeHead(303,{location:'https://github.com/wtsgold/wantotrading/tree/'+ref});return res.end();}
   if(assets.has(path)){
    if(req.method!=='GET'&&req.method!=='HEAD')throw fail(405,'方法不支持');
    const file=join(here,'public',assets.get(path));if(!existsSync(file))throw fail(404,'页面资源未准备完成');
    res.writeHead(200,{'content-type':mime[file.slice(file.lastIndexOf('.'))]||'application/octet-stream','cache-control':'no-cache'});return res.end(req.method==='HEAD'?undefined:readFileSync(file));
   }
   if(path==='/model.mjs'&&req.method==='GET'){res.writeHead(200,{'content-type':'text/javascript; charset=utf-8','cache-control':'no-cache'});return res.end(readFileSync(join(here,'model.mjs')));}
   if(path==='/api/guest/market'&&req.method==='POST'){
    // Public requests share the market cache; allow several viewers behind NAT.
    take('guest-market:'+ip,360);const query=marketRequest(await body(req,16384));
    if(!['status','catalog','search','bars'].includes(query.method)||query.count>1000)throw fail(403,'访客入口仅提供基础图表行情');
    try{return json(200,await sharedMarket(query));}catch(e){res.setHeader('retry-after','10');throw fail(503,e.message||'行情服务暂时不可用');}
   }
   if(path.startsWith('/api/guest/terminal/')){
    const cookie=(req.headers.cookie||'').split(';').map(s=>s.trim()).find(s=>s.startsWith('wanto_guest='))?.slice('wanto_guest='.length);let guest=typeof cookie==='string'&&/^[a-f0-9]{96}$/.test(cookie)?await db.collection('web_guests').findOne({_id:deviceHash(cookie),expiresAt:{$gt:new Date()}}):null;
    if(!guest&&path==='/api/guest/terminal/open'&&req.method==='POST'){
     take('guest-open:'+ip,12,3600000);const token=randomBytes(48).toString('hex');guest={_id:deviceHash(token),userId:randomBytes(12).toString('hex'),expiresAt:new Date(Date.now()+12*3600000)};await db.collection('web_guests').insertOne(guest);res.setHeader('set-cookie',`wanto_guest=${token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=43200${origin.startsWith('https:')?'; Secure':''}`);
    }
    if(!guest)throw fail(401,'访客图表已过期，请重新打开');take('guest:'+guest.userId,1800);
    let handled=false;await guests.handle({userId:guest.userId,user:{role:'guest'},path:path.replace('/api/guest/terminal/','/api/terminal/'),method:req.method,body:()=>body(req,16*1024*1024),file:()=>{throw fail(401,'请登录后导出文件');},json:(status,value)=>{handled=true;json(status,value);}});if(handled)return;throw fail(404,'访客功能不存在');
   }
   if(path==='/api/devices/sign-in'&&req.method==='POST'){take('device-login:'+ip,8);return json(200,await deviceLogin({auth,db,origin,input:await body(req,16384),headers:fromNodeHeaders(req.headers)}));}
   let session;
   const bearer=req.headers.authorization?.match(/^Bearer ([a-f0-9]{96})$/)?.[1];
   if(bearer){
    if(!['/api/sync','/api/me','/api/devices/sign-out','/api/alert-events','/api/alert-events/read','/api/alert-events/count'].includes(path))throw fail(403,'此设备令牌仅用于个人数据同步');
    const device=await db.collection('web_device_sessions').findOne({_id:deviceHash(bearer),expiresAt:{$gt:new Date()}});
    const stored=device&&await db.collection('session').findOne({_id:oid(device.sessionId),expiresAt:{$gt:new Date()}});
    if(stored&&String(stored.userId)===device.userId)session={user:{id:device.userId},session:{id:device.sessionId}};
   }else session=await auth.api.getSession({headers:fromNodeHeaders(req.headers),query:{disableCookieCache:true}});
   if(!session?.user)throw fail(401,'请先登录');
   const user=await db.collection('user').findOne({_id:oid(session.user.id)});
   if(!user||user.banned===true)throw fail(401,'账号不可用，请重新登录');
   const userId=uid(user._id);take('api:'+userId+(path==='/api/terminal/frame'?':frames':''),path==='/api/terminal/frame'?1800:180);
   if(path==='/api/guest/claim'&&req.method==='POST'){
    const token=(req.headers.cookie||'').split(';').map(s=>s.trim()).find(s=>s.startsWith('wanto_guest='))?.slice('wanto_guest='.length);const guest=typeof token==='string'&&/^[a-f0-9]{96}$/.test(token)?await db.collection('web_guests').findOne({_id:deviceHash(token),expiresAt:{$gt:new Date()}}):null;
    if(guest){const data=await guests.snapshot(guest.userId);if(data){const current=await sync.current(userId);const imported={layouts:data.layouts,drawings:data.drawings,settings:{...current.data.settings}};for(const key of ['language','display_timezone'])if(!imported.settings[key]&&data.settings?.[key])imported.settings[key]=data.settings[key];await sync.exchange(userId,{version:0,base:{},data:imported});}await guests.release(guest.userId);await db.collection('web_guests').deleteOne({_id:guest._id});res.setHeader('set-cookie','wanto_guest=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0');}return json(200,{ok:true});
   }
   if(path==='/api/devices/sign-out'&&req.method==='POST'&&bearer){await db.collection('session').deleteOne({_id:oid(session.session.id)});await db.collection('web_device_sessions').deleteOne({_id:deviceHash(bearer)});return json(200,{ok:true});}
   if(path==='/api/sync/conflicts'&&req.method==='GET')return json(200,{backups:await db.collection('web_sync_conflicts').find({userId}).sort({at:-1}).limit(5).project({local:0,userId:0}).toArray()});
   if(path.startsWith('/api/sync/conflicts/')&&req.method==='GET'){const backup=await db.collection('web_sync_conflicts').findOne({_id:decodeURIComponent(path.slice('/api/sync/conflicts/'.length)),userId});if(!backup)throw fail(404,'备份不存在');res.setHeader('content-disposition','attachment; filename=sync-conflict.json');return json(200,{data:backup.local,paths:backup.paths,at:backup.at});}
   if(path==='/api/sync'){
    if(req.method==='GET')return json(200,await sync.current(userId));
    if(req.method==='POST'){const input=await body(req,9*1024*1024);if(input.readNativeIds!==undefined&&(!Array.isArray(input.readNativeIds)||input.readNativeIds.length>2000||input.readNativeIds.some(id=>!Number.isSafeInteger(id)||id<=0)))throw fail(400,'已读消息标识无效');if(input.readNativeIds?.length)await db.collection('web_alert_events').updateMany({userId,source:'native',nativeId:{$in:input.readNativeIds}},{$set:{read:true}});const result=await sync.exchange(userId,input);if(result.data.alerts?.rows?.some(a=>a.active))terminals.wake(userId).catch(()=>{});const events=await db.collection('web_alert_events').find({userId,source:'native'}).sort({createdAt:-1}).limit(200).toArray();return json(200,{...result,events});}
   }
   if(path.startsWith('/api/agent/')){take('agent:'+userId,path==='/api/agent/send'?8:90);let handled=false;await agent.handle({userId,path,method:req.method,body:()=>body(req,524288),json:(status,value)=>{handled=true;json(status,value);}});if(handled)return;}
   if(path==='/api/me'&&req.method==='GET')return json(200,{user:summary(user),features:{emailReset:false,virtualFiles:true,customPine:analysis.available,fullTerminal:!!(config.terminalImage||config.terminalBinary)&&runtimeAccess({user,image:config.terminalImage,publicDeployment:!localIP(new URL(origin).hostname),localUsers})},sourceCommit:config.sourceCommit||'development'});
   if(path.startsWith('/api/terminal/')){let handled=false;await terminals.handle({userId,user,path,method:req.method,body:()=>body(req,33554432),file:target=>{handled=true;if(typeof target==='object'){const code="import pathlib,sys\np=pathlib.Path(sys.argv[1]).resolve();assert p.is_relative_to(pathlib.Path('/data').resolve()) and p.is_file();assert p.stat().st_size<=67108864\nb=p.open('rb').read(67108865);assert len(b)<=67108864;sys.stdout.buffer.write(b)";const child=spawn('docker',['exec',target.container,'/usr/bin/python3','-I','-c',code,target.path],{windowsHide:true,stdio:['ignore','pipe','pipe']});child.stderr.on('data',()=>{});res.writeHead(200,{'content-type':'application/octet-stream','content-disposition':"attachment; filename*=UTF-8''"+encodeURIComponent(target.name),'cache-control':'no-store'});child.stdout.pipe(res);child.on('error',()=>res.destroy());child.on('exit',code=>{if(code!==0)res.destroy();});res.once('close',()=>child.kill());return;}const name=target.split(/[\\/]/).at(-1);res.writeHead(200,{'content-type':'application/octet-stream','content-disposition':"attachment; filename*=UTF-8''"+encodeURIComponent(name),'cache-control':'no-store'});const stream=createReadStream(target);stream.on('error',()=>res.destroy());res.once('close',()=>stream.destroy());stream.pipe(res);},json:(status,value)=>{handled=true;json(status,value);}});if(handled)return;}
   if(path.startsWith('/api/scripts')||path==='/api/studies'||path==='/api/analysis'||path.startsWith('/api/scans')){let output;await analysis.handle({userId,path,method:req.method,body:()=>body(req,524288),json:(status,value)=>{output={status,value};}});if(output){if(path.startsWith('/api/scripts')&&['POST','PUT','DELETE'].includes(req.method)&&output.status<300){const current=await sync.current(userId),data=structuredClone(current.data);data.scripts=Object.fromEntries(Object.entries(data.scripts||{}).filter(([path])=>!path.endsWith('.pine')));for(const script of await db.collection('web_scripts').find({userId}).toArray())data.scripts[script.path]=script.source;await sync.exchange(userId,{version:current.version,base:current.data,data});}return json(output.status,output.value);}}
   if(path.startsWith('/api/alerts')||path.startsWith('/api/alert-events')){let handled=false;await alerts.handle({userId,path,method:req.method,body:()=>body(req,32768),json:(status,value)=>{handled=true;json(status,value);}});if(handled)return;}
   if(path==='/api/workspaces'&&req.method==='GET')return json(200,{modules:workspaces.list()});
   const launch=path.match(/^\/api\/workspaces\/(world|intel|research|markets)\/launch$/);
   if(launch&&req.method==='POST'){
    take('launch:'+userId,15);const ownSession=await db.collection('session').findOne({_id:oid(session.session.id),expiresAt:{$gt:new Date()}});
    if(!ownSession)throw fail(401,'登录已失效');return json(200,await workspaces.claim(launch[1],ownSession,userId));
   }
   if(path==='/api/preferences'){
    if(req.method==='GET'){const row=await db.collection('web_preferences').findOne({_id:userId});return json(200,{version:row?.version||0,preferences:row?.data||defaults()});}
    if(req.method==='PUT'){
     const data=await body(req);if(!Number.isInteger(data.version)||data.version<0||Object.keys(data).some(k=>!['version','preferences'].includes(k)))throw fail(400,'设置版本无效');const clean=preferences(data.preferences);
     if(data.version===0){try{await db.collection('web_preferences').insertOne({_id:userId,data:clean,version:1,updatedAt:new Date()});}catch(e){if(e.code===11000)throw fail(409,'设置已在其他窗口更新，请刷新后重试');throw e;}await saveTimezone(userId,clean.timezone);return json(200,{version:1,preferences:clean});}
     const row=await db.collection('web_preferences').findOneAndUpdate({_id:userId,version:data.version},{$set:{data:clean,updatedAt:new Date()},$inc:{version:1}},{returnDocument:'after'});if(!row)throw fail(409,'设置已在其他窗口更新，请刷新后重试');await saveTimezone(userId,clean.timezone);return json(200,{version:row.version,preferences:row.data});
    }
   }
   if(path==='/api/market'&&req.method==='POST'){take('market:'+userId,60);const query=marketRequest(await body(req));try{return json(200,await sharedMarket(query));}catch(e){res.setHeader('retry-after','10');throw fail(503,e.message||'行情服务暂时不可用');}}
   if(path==='/api/news'&&req.method==='GET')return json(200,await feeds.news());
   if(path==='/api/heatmap'&&req.method==='GET')return json(200,await feeds.heatmap());
   if(path==='/api/intelligence'&&req.method==='GET'){
    take('intel:'+userId,20);const kind=url.searchParams.get('kind');
    if(kind==='whales')return json(200,await feeds.whales());if(kind==='voices')return json(200,await feeds.voices());if(kind==='predictions')return json(200,await feeds.predictions());
    if(kind==='earthquakes')return json(200,await providerJson('https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_day.geojson'));
    throw fail(400,'情报类型无效');
   }
   if(path.startsWith('/api/admin/')){
    if(user.role!=='admin')throw fail(403,'仅管理员可用');
    if(path==='/api/admin/users'&&req.method==='GET'){
     const search=(url.searchParams.get('q')||'').slice(0,80),offset=Math.min(100000,Math.max(0,Number(url.searchParams.get('offset'))||0));const filter=search?{$or:[{email:{$regex:reEscape(search),$options:'i'}},{name:{$regex:reEscape(search),$options:'i'}}]}:{};
     const [rows,total,sessions,settings]=await Promise.all([db.collection('user').find(filter).sort({createdAt:-1}).skip(offset).limit(50).toArray(),db.collection('user').countDocuments(filter),db.collection('session').countDocuments({expiresAt:{$gt:new Date()}}),db.collection('web_meta').findOne({_id:'settings'})]);return json(200,{users:rows.map(summary),total,offset,activeSessions:sessions,registrationOpen:settings?.registrationOpen!==false});
    }
    if(path==='/api/admin/settings'&&req.method==='PUT'){
     const data=await body(req);if(typeof data.registrationOpen!=='boolean'||Object.keys(data).length!==1)throw fail(400,'管理设置无效');await db.collection('web_meta').updateOne({_id:'settings'},{$set:data},{upsert:true});await db.collection('web_audit').insertOne({actor:userId,action:'registration',value:data.registrationOpen,at:new Date()});return json(200,data);
    }
    if(path==='/api/admin/audit'&&req.method==='GET'){const rows=await db.collection('web_audit').find().sort({at:-1}).limit(100).toArray();return json(200,{rows});}
    const match=path.match(/^\/api\/admin\/users\/([a-f0-9]{24})$/i);
    if(match&&req.method==='POST'){
     const target=match[1],data=await body(req);if(Object.keys(data).length!==1||!['disable','enable','revoke','makeAdmin','makeUser'].includes(data.action))throw fail(400,'管理操作无效');
     const owner=await db.collection('web_meta').findOne({_id:'owner'});
     if(target===userId||target===owner?.userId)throw fail(400,'不能在此修改自己或站点所有者');
     const change={disable:{banned:true,banReason:'站点管理员停用'},enable:{banned:false,banReason:null,banExpires:null},makeAdmin:{role:'admin'},makeUser:{role:'user'}}[data.action];
     const targetUser=await db.collection('user').findOne({_id:oid(target)});if(!targetUser)throw fail(404,'用户不存在');
     if(change)await db.collection('user').updateOne({_id:oid(target)},{$set:{...change,updatedAt:new Date()}});
     if(data.action!=='enable')await db.collection('session').deleteMany({userId:{$in:[target,oid(target)]}});
     await db.collection('web_audit').insertOne({actor:userId,target,action:data.action,at:new Date()});return json(200,{ok:true});
    }
   }
   throw fail(404,'页面或接口不存在');
  }catch(error){if(!res.headersSent){if(error.status===429)res.setHeader('retry-after','60');json(error.status||500,{error:error.status?error.message:'服务暂时不可用，请稍后重试'});}else res.end();}
 });
 server.headersTimeout=15000;server.requestTimeout=30000;
 try{await new Promise((ok,no)=>{server.once('error',no);server.listen(port,host,ok);});}catch(error){feeds.close();await market.close();await mongo?.close();throw error;}
 origin=config.publicUrl||`http://127.0.0.1:${server.address().port}`;const parsed=new URL(origin);if(parsed.origin!==origin||!['http:','https:'].includes(parsed.protocol)){server.close();await mongo?.close();throw Error('PUBLIC_URL must be an exact origin without a trailing slash');}
 if(!localIP(parsed.hostname)&&parsed.protocol!=='https:'){server.close();await mongo?.close();throw Error('Public web deployments require HTTPS');}
 try{auth=createAuth({db,origin,secret:config.authSecret,localOwner:config.localFirstOwner===true&&host==='127.0.0.1'&&localIP(parsed.hostname)});}catch(error){server.closeAllConnections();await new Promise(ok=>server.close(ok));feeds.close();await market.close();await mongo?.close();throw error;}try{workspaces=await createWorkspaces({db,state,mainOrigin:origin,descriptors:config.workspaces||{},marketBinary:config.worker,mongoBinary:config.mongoBinary,publicDeployment:!localIP(parsed.hostname),localUsers});}catch(error){server.closeAllConnections();await new Promise(ok=>server.close(ok));feeds.close();await market.close();await mongo?.close();throw error;}analysis=await createAnalysis({db,market,binary:config.analysisBinary});terminals=createTerminals({db,state,binary:config.terminalBinary,containerImage:config.terminalImage,publicDeployment:!localIP(parsed.hostname),localUsers,secret:config.authSecret,pythonBinary:config.pythonBinary,diagnostic:terminalDiagnostics,sync});alerts=await createAlerts({db,market,analysis,secret:config.authSecret,native:terminals});guests=createTerminals({db:{collection:name=>db.collection('guest_'+name)},state:join(state,'guest-runtime'),binary:config.terminalBinary,containerImage:config.terminalImage,publicDeployment:!localIP(parsed.hostname),localUsers,secret:config.authSecret,maxInstances:2,guest:true,diagnostic:terminalDiagnostics});ready=true;
 const guestCleanup=setInterval(()=>db.collection('web_guests').find({expiresAt:{$gt:new Date()}}).project({userId:1}).toArray().then(rows=>guests.pruneGuests(rows.map(r=>r.userId))).catch(()=>{}),300000);guestCleanup.unref();
 return {url:origin,server,db,auth,async close(){if(closing)return;closing=true;ready=false;clearInterval(guestCleanup);await guests?.close();await terminals?.close();await alerts?.close();await analysis?.close();await workspaces?.close();server.closeAllConnections();await new Promise(ok=>server.close(ok));feeds.close();await market.close();await mongo?.close();}};
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url){
 const config={host:process.env.WANTO_HOST||'127.0.0.1',port:Number(process.env.PORT||8787),publicUrl:process.env.PUBLIC_URL,mongoUri:process.env.MONGODB_URI||`mongodb://${encodeURIComponent(process.env.WANTO_MONGO_USER||'wantoweb')}:${encodeURIComponent(process.env.WANTO_MONGO_PASSWORD||'')}@${process.env.WANTO_MONGO_HOST||'mongo'}:27017/wantotrading_web?authSource=wantotrading_web`,database:'wantotrading_web',worker:process.env.WANTO_MARKET_BINARY,analysisBinary:process.env.WANTO_ANALYSIS_BINARY,terminalBinary:process.env.WANTO_TERMINAL_BINARY,terminalImage:process.env.WANTO_TERMINAL_IMAGE,pythonBinary:process.env.WANTO_SCRIPT_PYTHON,dataDir:process.env.WANTO_WEB_DATA||'web-data',authSecret:process.env.WANTO_AUTH_SECRET,sourceCommit:process.env.SOURCE_COMMIT,trustedProxyPeers:(process.env.TRUSTED_PROXY_PEERS||'').split(',').map(v=>v.trim()).filter(Boolean)};
 try{if(process.env.WANTO_WORKSPACES_FILE)config.workspaces=JSON.parse(readFileSync(process.env.WANTO_WORKSPACES_FILE,'utf8'));const app=await startWeb(config);process.stdout.write('wantotrading Web: '+app.url+'\n');for(const signal of ['SIGTERM','SIGINT'])process.once(signal,()=>app.close().then(()=>process.exit(0)));}catch{process.stderr.write('Web startup failed; check database, public URL, auth secret and worker settings.\n');process.exitCode=1;}
}
