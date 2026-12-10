// SPDX-License-Identifier: AGPL-3.0-only
import {createCipheriv,createDecipheriv,createHash,randomBytes} from 'node:crypto';
import {ObjectId} from 'mongodb';
import {fail,marketRequest} from './model.mjs';

export function secretVault(secret){
 const key=createHash('sha256').update('wantotrading-user-secrets\0'+secret).digest();
 return {seal(value,userId){const iv=randomBytes(12),c=createCipheriv('aes-256-gcm',key,iv);c.setAAD(Buffer.from(userId));return Buffer.concat([iv,c.update(value),c.final(),c.getAuthTag()]).toString('base64');},
  open(value,userId){const data=Buffer.from(value,'base64'),d=createDecipheriv('aes-256-gcm',key,data.subarray(0,12));d.setAAD(Buffer.from(userId));d.setAuthTag(data.subarray(-16));return Buffer.concat([d.update(data.subarray(12,-16)),d.final()]).toString('utf8');}};
}
const safeAlert=a=>({...a,telegram:!!a.telegram,token:undefined,userId:undefined});
export async function sendTelegram({token,chatId,message}){
 const clean=token.trim().replace(/^bot/,'');if(!/^\d{5,16}:[A-Za-z0-9_-]{20,100}$/.test(clean))return {channel:'telegram',status:'failed',error:'机器人令牌格式无效'};
 try{const r=await fetch('https://api.telegram.org/bot'+clean+'/sendMessage',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({chat_id:chatId,text:message.slice(0,4000)}),redirect:'error',signal:AbortSignal.timeout(15000)});const body=await r.json().catch(()=>({}));if(r.ok&&body.ok)return {channel:'telegram',status:'success'};return {channel:'telegram',status:'failed',error:'Telegram HTTP '+r.status+({400:'：聊天ID或消息无效',401:'：机器人令牌无效',403:'：机器人被屏蔽或没有发言权限',404:'：机器人令牌或接口无效',429:'：发送过于频繁'}[r.status]||'：服务暂时不可用')};}catch{return {channel:'telegram',status:'failed',error:'无法连接 Telegram 或请求超时'};}
}
export async function createAlerts({db,analysis,market,secret,deliver=sendTelegram,pollMs=15000,native}){
 const vault=secretVault(secret);let closed=false,busy=false,current;
 await db.collection('web_alerts').createIndex({userId:1,createdAt:-1});
 await db.collection('web_alert_events').createIndex({userId:1,createdAt:-1});await db.collection('web_alert_events').createIndex({userId:1,read:1});
 await db.collection('web_alert_events').createIndex({alertId:1,key:1},{unique:true});
 async function occurrence(alert,key,barTime,message,error){
  let inserted;try{inserted=await db.collection('web_alert_events').insertOne({userId:alert.userId,alertId:String(alert._id),name:alert.name,symbol:alert.symbol,tf:alert.tf,key,barTime,message,read:false,createdAt:new Date(),receipts:error?[{channel:'engine',status:'failed',error}]:[{channel:'inApp',status:'success'}],status:error?'failed':'pending'});}catch(e){if(e.code===11000)return;throw e;}
  const receipts=error?[{channel:'engine',status:'failed',error}]:[{channel:'inApp',status:'success'}];
  if(!error&&alert.telegram){try{receipts.push(await deliver({token:vault.open(alert.telegram,alert.userId),chatId:alert.chatId,message}));}catch{receipts.push({channel:'telegram',status:'failed',error:'通知配置无法读取，请重新保存'});}}
  await db.collection('web_alert_events').updateOne({_id:inserted.insertedId},{$set:{receipts,status:receipts.every(r=>r.status==='success')?'success':receipts.some(r=>r.status==='success')?'partial':'failed',finishedAt:new Date()}});
  if(alert.frequency==='once'&&!error)await db.collection('web_alerts').updateOne({_id:alert._id},{$set:{enabled:false}});
  const excess=await db.collection('web_alert_events').find({userId:alert.userId}).sort({createdAt:-1}).skip(2000).project({_id:1}).toArray();if(excess.length)await db.collection('web_alert_events').deleteMany({_id:{$in:excess.map(r=>r._id)}});
 }
 async function evaluate(alert){
  const user=await db.collection('user').findOne({_id:new ObjectId(alert.userId),banned:{$ne:true}});if(!user)return;
  let time,events=[];
  if(alert.kind==='script'){
   const data=await analysis.execute(alert.userId,{scriptId:alert.scriptId,symbol:alert.symbol,tf:alert.tf,count:500,closedOnly:true});const last=data.bars.at(-1);time=last.time;events=data.alerts.filter(a=>a.bar===data.bars.length-1&&(!alert.signal||a.title===alert.signal||a.message.includes(alert.signal))).map(a=>a.message||alert.message||a.title);
  }else{
   const data=await market.call({method:'bars',symbol:alert.symbol,tf:alert.tf,count:3});const last=data.bars.at(-1);time=last.time;const before=alert.lastPrice,price=last.close,level=alert.level;
   const hit=alert.op==='above'?price>level:alert.op==='below'?price<level:alert.op==='crossUp'?before!==undefined&&before<=level&&price>level:before!==undefined&&before>=level&&price<level;
   if(hit)events=[(alert.message||'{{ticker}} {{interval}} 价格 {{close}}').replaceAll('{{ticker}}',alert.symbol).replaceAll('{{interval}}',alert.tf).replaceAll('{{close}}',String(price)).replaceAll('{{time}}',new Date().toISOString())];
   await db.collection('web_alerts').updateOne({_id:alert._id},{$set:{lastPrice:price}});
  }
  // Seed on first evaluation; do not replay pre-arming or disconnected history.
  if(alert.cursor===undefined){await db.collection('web_alerts').updateOne({_id:alert._id},{$set:{cursor:time,lastError:null}});return;}
  if(time<alert.cursor)return;
  if(alert.kind==='script'&&time<=alert.cursor)return;
  for(const message of events.slice(0,alert.frequency==='every'?20:1)){
   const key=String(time)+(alert.frequency==='every'?':'+createHash('sha256').update(message).digest('hex').slice(0,16):'');await occurrence(alert,key,time,message);
  }
  await db.collection('web_alerts').updateOne({_id:alert._id},{$set:{cursor:time,lastCheckedAt:new Date(),lastError:null}});
 }
 async function cycle(){if(closed||busy)return;busy=true;try{const alerts=await db.collection('web_alerts').find({enabled:true}).limit(1000).toArray();for(const alert of alerts){if(closed)break;try{await evaluate(alert);}catch(e){if(e.status===429)continue;if(alert.lastError!==e.message){await occurrence(alert,'error:'+Date.now()+':'+createHash('sha256').update(e.message).digest('hex'),Date.now(),'警报计算失败',e.message);await db.collection('web_alerts').updateOne({_id:alert._id},{$set:{lastError:e.message}});}}}}finally{busy=false;}}
 function tick(){if(closed)return Promise.resolve();return current??=(cycle().finally(()=>current=null));}
 const timer=setInterval(()=>tick().catch(()=>{}),pollMs);timer.unref();
 return {tick,
  async handle({userId,path,method,body,json}){
   if(path==='/api/alerts'&&method==='GET')return json(200,{alerts:[...(await db.collection('web_alerts').find({userId}).sort({createdAt:-1}).toArray()).map(safeAlert),...await native?.nativeAlerts(userId)||[]]});
   if(path==='/api/alerts'&&method==='POST'){
    const q=await body();if(Object.keys(q).some(k=>!['name','kind','scriptId','symbol','tf','signal','frequency','message','level','op','enabled','telegramToken','chatId'].includes(k))||!['price','script'].includes(q.kind)||typeof q.name!=='string'||!q.name.trim()||q.name.length>100||!['once','bar','every'].includes(q.frequency)||typeof q.enabled!=='boolean'||typeof q.message!=='string'||q.message.length>4000||q.signal&&q.signal.length>160)throw fail(400,'警报配置无效');
    marketRequest({method:'bars',symbol:q.symbol,tf:q.tf});if(q.kind==='price'&&(!Number.isFinite(q.level)||!['above','below','crossUp','crossDown'].includes(q.op)))throw fail(400,'价格条件无效');
    if(q.kind==='script'&&(!ObjectId.isValid(q.scriptId)||!await db.collection('web_scripts').findOne({_id:new ObjectId(q.scriptId),userId})))throw fail(400,'请选择自己的指标文件');
    if(await db.collection('web_alerts').countDocuments({userId})>=50)throw fail(400,'每个账号最多50条警报');
    const row={...q,userId,createdAt:new Date()};delete row.telegramToken;if(q.telegramToken){if(typeof q.telegramToken!=='string'||!/^\d{5,16}:[A-Za-z0-9_-]{20,100}$/.test(q.telegramToken.trim().replace(/^bot/,''))||!/^(-?\d{4,20})$/.test(q.chatId||''))throw fail(400,'Telegram 令牌或聊天ID格式无效');row.telegram=vault.seal(q.telegramToken.trim().replace(/^bot/,''),userId);}
    const added=await db.collection('web_alerts').insertOne(row);return json(201,{id:added.insertedId});
   }
   const nativeAlert=path.match(/^\/api\/alerts\/native-(\d+)$/);if(nativeAlert&&native&&['PATCH','DELETE'].includes(method)){if(method==='DELETE')return json(200,await native.control(userId,Number(nativeAlert[1]),{action:'delete'}));const q=await body();if(Object.keys(q).length!==1||typeof q.enabled!=='boolean')throw fail(400,'警报状态无效');return json(200,await native.control(userId,Number(nativeAlert[1]),{enabled:q.enabled}));}
   const alert=path.match(/^\/api\/alerts\/([a-f0-9]{24})$/i);if(alert){const query={_id:new ObjectId(alert[1]),userId};if(method==='DELETE'){await db.collection('web_alerts').deleteOne(query);return json(200,{ok:true});}if(method==='PATCH'){const q=await body();if(Object.keys(q).length!==1||typeof q.enabled!=='boolean')throw fail(400,'警报状态无效');await db.collection('web_alerts').updateOne(query,{$set:{enabled:q.enabled},$unset:{cursor:1}});return json(200,{ok:true});}}
   if(path==='/api/alert-events/count'&&method==='GET')return json(200,{unread:await db.collection('web_alert_events').countDocuments({userId,read:false})});
   if(path==='/api/alert-events'&&method==='GET'){const [events,unread]=await Promise.all([db.collection('web_alert_events').find({userId}).sort({createdAt:-1}).limit(200).toArray(),db.collection('web_alert_events').countDocuments({userId,read:false})]);return json(200,{events,unread});}
   if(path==='/api/alert-events/read'&&method==='POST'){const q=await body();if(Object.keys(q).length!==1||q.id!=='all'&&!ObjectId.isValid(q.id))throw fail(400,'消息标识无效');await db.collection('web_alert_events').updateMany({userId,...(q.id==='all'?{}:{_id:new ObjectId(q.id)})},{$set:{read:true}});return json(200,{ok:true});}
   return false;
  },async close(){closed=true;clearInterval(timer);await current;},
 };
}
