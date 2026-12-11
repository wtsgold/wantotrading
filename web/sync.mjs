// SPDX-License-Identifier: AGPL-3.0-only
import {createHash,randomBytes} from 'node:crypto';
import {fail} from './model.mjs';
const scopes=new Set(['watchlists','layouts','drawings','templates','favorites','alerts','scripts','settings']);
const stable=v=>v===undefined?'undefined':JSON.stringify(v,(_,value)=>value&&typeof value==='object'&&!Array.isArray(value)?Object.fromEntries(Object.entries(value).sort(([a],[b])=>a.localeCompare(b))):value);
const equal=(a,b)=>stable(a)===stable(b);
const setting=k=>['theme','font','check_updates','language','display_timezone','numbers','intervals','shortcuts','symbol_logos','alerts_background','ui_preferences','telegram_chat_id'].includes(k)||k.startsWith('symbol_indicators:')||k.startsWith('strategy_props:');
export function cleanSync(value){
 if(!value||typeof value!=='object'||Array.isArray(value)||Object.keys(value).some(k=>!scopes.has(k))||Buffer.byteLength(JSON.stringify(value))>4*1024*1024)throw fail(400,'同步数据格式无效或超过4MB');
 let count=0;function check(v,depth=0){if(depth>32||++count>100000)throw fail(400,'同步数据过于复杂');if(v&&typeof v==='object')for(const[k,x]of Object.entries(v)){if(['__proto__','prototype','constructor'].includes(k))throw fail(400,'同步数据字段无效');check(x,depth+1);}}check(value);
 for(const [scope,group]of Object.entries(value)){
  if(scope==='scripts'){if(!group||typeof group!=='object'||Array.isArray(group)||Object.keys(group).length>200)throw fail(400,'指标文件无效');for(const[path,source]of Object.entries(group))if(!path||path.length>180||path.startsWith('/')||path.includes('\\')||path.split('/').some(p=>!p||p==='.'||p==='..'||/[\x00-\x1f:]/.test(p))||! /\.(pine|py|lua|luau|js|ts)$/.test(path)||typeof source!=='string'||Buffer.byteLength(source)>262144)throw fail(400,'指标文件路径或内容无效');}
  if(scope==='settings'&&(!group||typeof group!=='object'||Array.isArray(group)||Object.keys(group).length>2000||Object.entries(group).some(([k,v])=>!setting(k)||typeof v!=='string'||v.length>262144)))throw fail(400,'同步设置包含本机路径或凭据字段');
 }
 return structuredClone(value);
}
function mergeValue(base,local,remote,path,conflicts){
 if(equal(local,base))return remote;if(equal(remote,base)||equal(local,remote))return local;
 if(path.endsWith('/json')&&typeof local==='string'&&typeof remote==='string'){
  try{const a=JSON.parse(local),b=JSON.parse(remote),c=typeof base==='string'?JSON.parse(base):undefined;if(a&&b&&typeof a==='object'&&typeof b==='object')return JSON.stringify(mergeValue(c,a,b,path+'/contents',conflicts));}catch{}
 }
 if(local&&remote&&typeof local==='object'&&typeof remote==='object'&&!Array.isArray(local)&&!Array.isArray(remote)){
  const out={};for(const key of new Set([...Object.keys(base||{}),...Object.keys(local),...Object.keys(remote)])){const v=mergeValue(base?.[key],local[key],remote[key],path+'/'+key,conflicts);if(v!==undefined)out[key]=v;}return out;
 }
 // Named entries merge independently; arrays of primitive settings remain atomic.
 if(Array.isArray(local)&&Array.isArray(remote)&&[...local,...remote].every(v=>v&&typeof v==='object')){
  const identity=v=>v.Symbol?.id?'symbol:'+v.Symbol.id:v.name!==undefined?String(v.kind||'')+':'+v.name:v.symbol!==undefined?'symbol:'+v.symbol:v.study!==undefined?'study:'+v.study:v.id!==undefined?'id:'+v.id:v.key!==undefined?String(v.kind||'')+':'+v.key:stable(v);
  const map=a=>Object.fromEntries((Array.isArray(a)?a:[]).map(v=>[identity(v),v]));const merged=mergeValue(map(base),map(local),map(remote),path,conflicts);return Object.values(merged);
 }
 conflicts.push(path);return remote;
}
export function mergeSync(base,local,remote){const conflicts=[];const data=structuredClone(mergeValue(base,local,remote,'',conflicts));const ids=new Set();for(const alert of data.alerts?.rows||[]){if(ids.has(alert.id)){do{alert.id=Date.now()*1000+randomBytes(2).readUInt16LE()%1000;}while(ids.has(alert.id));}ids.add(alert.id);}return {data:cleanSync(data),conflicts};}
export function createSync({db}){
 const publish=async(userId,data)=>{
  const choice=(()=>{try{return JSON.parse(data.settings?.display_timezone);}catch{return null;}})(),timezone=choice?.Zone|| (choice==='Utc'?'UTC':null);
  if(timezone){try{new Intl.DateTimeFormat('en',{timeZone:timezone});const existing=await db.collection('web_preferences').findOne({_id:userId});if(existing&&existing.data.timezone!==timezone)await db.collection('web_preferences').updateOne({_id:userId,version:existing.version},{$set:{'data.timezone':timezone,updatedAt:new Date()},$inc:{version:1}});}catch{}}
  if(!data.scripts)return;const old=await db.collection('web_scripts').find({userId,path:/\.pine$/}).toArray(),paths=new Set();const ops=[];
  for(const[path,source]of Object.entries(data.scripts)){if(!path.endsWith('.pine'))continue;paths.add(path);const previous=old.find(r=>r.path===path);if(previous?.source!==source)ops.push({updateOne:{filter:{userId,path},update:{$set:{source,updatedAt:new Date()},$setOnInsert:{userId,path,createdAt:new Date()}},upsert:true}});}
  for(const row of old)if(!paths.has(row.path))ops.push({deleteOne:{filter:{_id:row._id,userId}}});if(ops.length)await db.collection('web_scripts').bulkWrite(ops);
 };
 return {
  async current(userId){const row=await db.collection('web_account_sync').findOne({_id:userId});return {version:row?.version||0,data:row?.data||{}};},
  async exchange(userId,input){
   if(!input||!Number.isInteger(input.version)||input.version<0)throw fail(400,'同步版本无效');const base=cleanSync(input.base||{}),local=cleanSync(input.data);
   for(let retry=0;retry<5;retry++){
    const remote=await this.current(userId),merged=mergeSync(base,local,remote.data);
    if(merged.conflicts.length){const id=userId+':'+deviceHash(stable({local,remote:remote.data}));await db.collection('web_sync_conflicts').updateOne({_id:id},{$setOnInsert:{userId,paths:merged.conflicts,local,at:new Date()}},{upsert:true});const excess=await db.collection('web_sync_conflicts').find({userId}).sort({at:-1}).skip(5).project({_id:1}).toArray();if(excess.length)await db.collection('web_sync_conflicts').deleteMany({_id:{$in:excess.map(r=>r._id)}});}
    if(equal(merged.data,remote.data)){await publish(userId,remote.data);return {...remote,conflicts:merged.conflicts};}
    const next={_id:userId,version:remote.version+1,data:merged.data,updatedAt:new Date()};
    if(!remote.version){try{await db.collection('web_account_sync').insertOne(next);await publish(userId,next.data);return {version:1,data:next.data,conflicts:merged.conflicts};}catch(e){if(e.code===11000)continue;throw e;}}
    else if((await db.collection('web_account_sync').replaceOne({_id:userId,version:remote.version},next)).modifiedCount){await publish(userId,next.data);return {version:next.version,data:next.data,conflicts:merged.conflicts};}
   }throw fail(409,'其他设备正在同步，请稍后重试');
  },
 };
}
export const deviceHash=token=>createHash('sha256').update(token).digest('hex');
export async function deviceLogin({auth,db,origin,input,headers}){
 if(!input||Object.keys(input).some(k=>!['email','password'].includes(k))||typeof input.email!=='string'||typeof input.password!=='string')throw fail(400,'登录信息无效');
 const reply=await auth.api.signInEmail({body:input,headers,asResponse:true});if(!reply.ok)throw fail(401,'邮箱或密码不正确');
 const cookie=reply.headers.getSetCookie().map(c=>c.split(';')[0]).join('; ');const session=await auth.api.getSession({headers:new Headers({cookie,origin}),query:{disableCookieCache:true}});if(!session?.user)throw fail(401,'设备登录未完成');
 const token=randomBytes(48).toString('hex');await db.collection('web_device_sessions').insertOne({_id:deviceHash(token),userId:String(session.user.id),sessionId:String(session.session.id),expiresAt:new Date(session.session.expiresAt)});
 return {token,user:{id:session.user.id,name:session.user.name,email:session.user.email},expiresAt:session.session.expiresAt};
}
export async function nativeSync({sync,db,userId,fresh,diagnostic=()=>{}}){
 const peer=await db.collection('web_account_peers').findOne({_id:userId+':native'});let base=peer?.base||{},version=peer?.version||0,next=0,pending=null;
 if(fresh){const current=await sync.current(userId);if(current.version)pending={remote:current,expected:null};}
 const commit=async remote=>{await db.collection('web_account_peers').updateOne({_id:userId+':native'},{$set:{base:remote.data,version:remote.version}},{upsert:true});base=remote.data;version=remote.version;};
 return {
  prepare(input){if(pending){input.syncData=pending.remote.data;input.syncExpected=pending.expected;input.syncExport=true;}else if(Date.now()>=next){input.syncExport=true;next=Date.now()+5000;}},
  async consume(result){
   if(pending&&typeof result.syncApplied==='boolean'){if(result.syncApplied)await commit(pending.remote);else {next=0;diagnostic('Account sync deferred: '+Object.keys(result.syncSnapshot||{}).filter(k=>!equal(result.syncSnapshot[k],pending.expected?.[k])).join(', ')+'\n');}pending=null;}
   if(result.syncSnapshot){const data=cleanSync(result.syncSnapshot),remote=await sync.exchange(userId,{version,base,data});if(equal(data,remote.data))await commit(remote);else pending={remote,expected:data};}
   delete result.syncSnapshot;delete result.syncApplied;
  },
 };
}
