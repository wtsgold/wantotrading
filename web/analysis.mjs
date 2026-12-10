// SPDX-License-Identifier: AGPL-3.0-only
import {spawn} from 'node:child_process';
import {existsSync} from 'node:fs';
import {ObjectId} from 'mongodb';
import {fail,marketRequest} from './model.mjs';

const tfObject=tf=>{const m=tf.match(/^(\d+)(m|h|D|W)$/);if(!m)throw fail(400,'不支持的周期');return {count:Number(m[1]),unit:{m:'Minute',h:'Hour',D:'Day',W:'Week'}[m[2]]};};
const tfLabel=tf=>tf.count+({Second:'s',Minute:'m',Hour:'h',Day:'D',Week:'W',Month:'M'}[tf.unit]||'');
const duration=tf=>{const t=tfObject(tf);return t.count*({Minute:60000,Hour:3600000,Day:86400000,Week:604800000}[t.unit]);};
const pathOK=p=>typeof p==='string'&&p.length<=160&&p.endsWith('.pine')&&!p.startsWith('/')&&!p.includes('\\')&&!p.split('/').some(s=>!s||s==='.'||s==='..'||/[\x00-\x1f:]/.test(s));
export function engineJob(binary,input,{timeout=25000}={}){
 return new Promise((ok,no)=>{
  if(!binary||!existsSync(binary))return no(fail(503,'指标引擎尚未安装'));
  const child=spawn(binary,[],{windowsHide:true,stdio:['pipe','pipe','pipe'],env:{PATH:process.env.PATH,SYSTEMROOT:process.env.SYSTEMROOT,TEMP:process.env.TEMP,TMP:process.env.TMP,RAYON_NUM_THREADS:'2'}});
  let bytes=0,done=false;const chunks=[];
  const finish=(error,value)=>{if(done)return;done=true;clearTimeout(timer);if(child.exitCode===null)child.kill();error?no(error):ok(value);};
  const timer=setTimeout(()=>finish(fail(422,'计算超时，请缩短历史或检查脚本循环')),timeout);
  child.on('error',()=>finish(fail(503,'指标引擎无法启动')));child.stdin.on('error',()=>{});child.stderr.on('data',()=>{});
  child.stdout.on('data',chunk=>{bytes+=chunk.length;if(bytes>32*1024*1024)return finish(fail(422,'脚本输出过大'));chunks.push(chunk);});
  child.on('close',()=>{try{const r=JSON.parse(Buffer.concat(chunks).toString('utf8'));if(!r.ok)return finish(fail(422,r.error||'脚本计算失败'));finish(null,r.data);}catch{finish(fail(422,'脚本运行中止'));}});
  child.stdin.end(JSON.stringify(input));
 });
}

export async function createAnalysis({db,market,binary}){
 await db.collection('web_scripts').createIndex({userId:1,path:1},{unique:true});
 await db.collection('web_jobs').createIndex({userId:1,createdAt:-1});
 await db.collection('web_jobs').updateMany({type:'scan',state:{$in:['running','queued']}},{$set:{state:'interrupted',error:'服务已重启，请重新开始扫描'}});
 let active=0,closed=false;const users=new Set(),scans=new Map(),tasks=new Map(),queue=[];let catalog;
 const drain=()=>{while(active<3){const i=queue.findIndex(q=>!users.has(q.userId));if(i<0)break;const q=queue.splice(i,1)[0];active++;users.add(q.userId);q.resolve();}};
 const acquire=userId=>{if(closed)throw fail(503,'计算服务正在关闭');if(queue.length>=60)throw fail(429,'计算队列已满，请稍后再试');return new Promise((resolve,reject)=>{queue.push({userId,resolve,reject});drain();});};
 async function execute(userId,q,{sourceOverride}={}){
  await acquire(userId);
  try{
   const data=await market.call(marketRequest({method:'bars',symbol:q.symbol,tf:q.tf||'1D',count:q.count||500}));
   const bars=q.closedOnly?data.bars.filter(b=>b.time+duration(q.tf||'1D')<=Date.now()):data.bars;
   if(!bars.length)throw fail(422,'没有已收盘K线');
   let source=sourceOverride;if(!source&&q.scriptId){if(!ObjectId.isValid(q.scriptId))throw fail(400,'指标无效');const script=await db.collection('web_scripts').findOne({_id:new ObjectId(q.scriptId),userId});if(!script)throw fail(404,'指标不存在');source=script.source;}
   if(!source&&!q.builtin)throw fail(400,'请选择指标或策略');
   const input={method:'run',bars,source,builtin:q.builtin,timeframe:tfObject(q.tf||'1D'),symbol:data.symbol,kind:q.symbol?.startsWith('BINANCE:')||q.symbol?.startsWith('OKX:')||q.symbol?.startsWith('GATE:')?'crypto':'stock',inputs:q.inputs||{},properties:q.properties||{},feeds:[]};
   const libraries=await db.collection('web_scripts').find({userId,source:{$regex:'library\\s*\\('}}).limit(20).toArray();input.libraries=libraries.map(s=>({path:s.path,source:s.source}));
   let result=await engineJob(binary,input);
   for(let pass=0;pass<2&&result.wanted?.length;pass++){
    const pending=result.wanted.filter(w=>!input.feeds.some(f=>f.symbol===w.symbol&&JSON.stringify(f.timeframe)===JSON.stringify(w.timeframe))).slice(0,16-input.feeds.length);if(!pending.length)break;
    for(const w of pending){const tf=tfLabel(w.timeframe);const other=await market.call(marketRequest({method:'bars',symbol:w.symbol,tf,count:q.count||500}));input.feeds.push({symbol:w.symbol,timeframe:w.timeframe,bars:q.closedOnly?other.bars.filter(b=>b.time+duration(tf)<=Date.now()):other.bars});}
    result=await engineJob(binary,input);
   }
   return {...result,bars,symbol:data.symbol,tf:q.tf||'1D',fetchedAt:Date.now(),closedOnly:q.closedOnly===true};
  }finally{active--;users.delete(userId);drain();}
 }
 const valid=q=>{if(!q||typeof q!=='object'||Array.isArray(q)||Object.keys(q).some(k=>!['scriptId','builtin','symbol','tf','count','inputs','properties','closedOnly'].includes(k)))throw fail(400,'计算参数无效');marketRequest({method:'bars',symbol:q.symbol,tf:q.tf||'1D',count:q.count||500});if(q.inputs&&(!Object.keys(q.inputs).length&&typeof q.inputs!=='object'||JSON.stringify(q.inputs).length>16000))throw fail(400,'指标参数过长');if(q.properties&&JSON.stringify(q.properties).length>16000)throw fail(400,'策略参数过长');return q;};
 async function runScan(userId,id,q){
  const job=scans.get(id);const store=async patch=>db.collection('web_jobs').updateOne({_id:new ObjectId(id),userId},{$set:{...patch,updatedAt:new Date()}});
  try{
   const all=q.symbols||((await market.call({method:'catalog',market:'crypto',exchange:q.exchange||'BINANCE'})).symbols||[]).map(s=>s.id);
   await store({total:all.length,state:'running'});let completed=0,failed=0;const matches=[],errors=[];
   for(const symbol of all){if(closed||job.cancelled)break;if(!await db.collection('user').findOne({_id:new ObjectId(userId),banned:{$ne:true}})){job.cancelled=true;break;}const signals=[];
    try{for(const tf of q.timeframes){if(closed||job.cancelled)break;let result;for(let attempt=0;attempt<4;attempt++){try{result=await execute(userId,{scriptId:q.scriptId,symbol,tf,count:q.count||500,closedOnly:true},{sourceOverride:job.source});break;}catch(e){if(!/429|Too Many|频繁|rate.?limit/i.test(e.message)||attempt===3)throw e;job.retryAt=Date.now()+15000*2**attempt;await store({retryAt:job.retryAt});await new Promise(ok=>{job.wake=ok;job.timer=setTimeout(ok,15000*2**attempt);});if(job.cancelled||closed)break;}}if(!result)break;
     const last=result.bars.length-1;const hits=result.alerts.filter(a=>a.bar===last&&(q.signal? a.title===q.signal||a.message.includes(q.signal):true));signals.push({tf,time:result.bars[last].time,signals:hits});}
     // Exact selected signal across every latest closed bar; older bars never qualify.
     const identity=a=>a.title||(/buy|bull|long|买|涨/i.test(a.message)?'buy':/sell|bear|short|卖|跌/i.test(a.message)?'sell':a.message);const common=signals[0]?.signals.map(identity).filter(s=>signals.every(p=>p.signals.some(a=>identity(a)===s)))||[];if(signals.length===q.timeframes.length&&common.length){matches.push({symbol,signals:[...new Set(common)],periods:signals});}
    }catch(e){failed++;if(errors.length<20)errors.push({symbol,error:e.message});}
    completed++;await store({completed,failed,matches,errors,retryAt:null});await new Promise(ok=>{job.wake=ok;job.timer=setTimeout(ok,350);});
   }await store({state:job.cancelled||closed?'cancelled':'complete',matches,completed,failed,errors});
  }catch(e){await store({state:'failed',error:e.message});}finally{clearTimeout(job.timer);scans.delete(id);}
 }
 return {
  available:!!binary&&existsSync(binary),execute,
  async handle({userId,path,method,body,json}){
   if(path==='/api/studies'&&method==='GET'){catalog??=engineJob(binary,{method:'catalog'}).catch(e=>{catalog=null;throw e;});return json(200,await catalog);}
   if(path==='/api/analysis'&&method==='POST')return json(200,await execute(userId,valid(await body())));
   if(path==='/api/scripts'&&method==='GET')return json(200,{scripts:await db.collection('web_scripts').find({userId},{projection:{source:0,userId:0}}).sort({path:1}).toArray()});
   if(path==='/api/scripts'&&method==='POST'){
    const q=await body();if(Object.keys(q).some(k=>!['path','source'].includes(k))||!pathOK(q.path)||typeof q.source!=='string'||Buffer.byteLength(q.source)>262144)throw fail(400,'请输入有效的 .pine 文件和代码');
    if(await db.collection('web_scripts').countDocuments({userId})>=100&&!await db.collection('web_scripts').findOne({userId,path:q.path}))throw fail(400,'每个账号最多保存100个指标文件');
    const script=await db.collection('web_scripts').findOneAndUpdate({userId,path:q.path},{$set:{source:q.source,updatedAt:new Date()},$setOnInsert:{createdAt:new Date()}},{upsert:true,returnDocument:'after'});return json(200,{script:{_id:script._id,path:script.path,updatedAt:script.updatedAt}});
   }
   const file=path.match(/^\/api\/scripts\/([a-f0-9]{24})$/i);
   if(file){const query={_id:new ObjectId(file[1]),userId};if(method==='GET'){const script=await db.collection('web_scripts').findOne(query,{projection:{userId:0}});if(!script)throw fail(404,'指标文件不存在');return json(200,{script});}if(method==='DELETE'){await db.collection('web_scripts').deleteOne(query);return json(200,{ok:true});}}
   if(path==='/api/scans'&&method==='GET')return json(200,{jobs:await db.collection('web_jobs').find({userId,type:'scan'}).sort({createdAt:-1}).limit(20).toArray()});
   if(path==='/api/scans'&&method==='POST'){
    if([...scans.values()].some(s=>s.userId===userId))throw fail(409,'已有扫描进行中');const q=await body();
    if(Object.keys(q).some(k=>!['scriptId','exchange','timeframes','signal','symbols','count'].includes(k))||!ObjectId.isValid(q.scriptId)||!Array.isArray(q.timeframes)||q.timeframes.length<1||q.timeframes.length>8||new Set(q.timeframes).size!==q.timeframes.length||q.timeframes.some(tf=>!['1m','3m','5m','15m','30m','1h','4h','1D'].includes(tf))||q.signal&&typeof q.signal!=='string'||q.signal?.length>160||q.symbols&&(!Array.isArray(q.symbols)||q.symbols.length>3000)||!['BINANCE','GATE','OKX'].includes(q.exchange||'BINANCE')||q.count&&(!Number.isInteger(q.count)||q.count<100||q.count>3000))throw fail(400,'扫描参数无效');
    if(q.symbols)for(const symbol of q.symbols)marketRequest({method:'bars',symbol});
    const frozen=await db.collection('web_scripts').findOne({_id:new ObjectId(q.scriptId),userId});if(!frozen)throw fail(404,'指标不存在');
    const row=await db.collection('web_jobs').insertOne({userId,type:'scan',config:q,state:'queued',matches:[],completed:0,failed:0,createdAt:new Date()});const id=String(row.insertedId);scans.set(id,{userId,cancelled:false,source:frozen.source});const task=runScan(userId,id,q).finally(()=>tasks.delete(id));tasks.set(id,task);task.catch(()=>{});return json(202,{id});
   }
   const cancel=path.match(/^\/api\/scans\/([a-f0-9]{24})\/cancel$/i);if(cancel&&method==='POST'){const job=scans.get(cancel[1]);if(job&&job.userId===userId){job.cancelled=true;clearTimeout(job.timer);job.wake?.();}return json(200,{ok:true});}
   return false;
  },
  async close(){closed=true;for(const item of queue.splice(0))item.reject(fail(503,'计算服务正在关闭'));for(const job of scans.values()){job.cancelled=true;clearTimeout(job.timer);job.wake?.();}await Promise.allSettled([...tasks.values()]);},
 };
}
