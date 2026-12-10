// SPDX-License-Identifier: AGPL-3.0-only
// Account-scoped state exchanged with the isolated native application. Treat the
// subprocess protocol as untrusted input; it never controls identities or paths.
export async function nativeState(db,userId){
 const meta=await db.collection('web_native_workspaces').findOne({_id:userId});
 const textures=new Map(),seen=new Map(),acknowledged=new Set(),acks=new Map();let cursor=meta?.lastNativeId||0,lastRead=0,summaryKey='',active=false;
 const short=(s,n=4000)=>typeof s==='string'?s.slice(0,n):'';
 const validId=n=>Number.isSafeInteger(n)&&n>0;
 const status=s=>['success','failed','partial','pending','unknown','skipped'].includes(String(s).toLowerCase())?String(s).toLowerCase():'unknown';
 return {
  get cursor(){return cursor;},get active(){return active;},
  acknowledgements(){const result=[...acks].map(([id,version])=>({id,version}));acks.clear();return result;},
  async reads(){if(Date.now()-lastRead<1000)return [];lastRead=Date.now();const rows=await db.collection('web_alert_events').find({userId,source:'native',read:true},{projection:{nativeId:1}}).limit(2000).toArray();const ids=rows.map(r=>r.nativeId).filter(id=>validId(id)&&!acknowledged.has(id));for(const id of ids)acknowledged.add(id);return ids;},
  async consume(result){
   for(const image of (Array.isArray(result.textures)?result.textures:[]).slice(0,256)){
    if(!Number.isInteger(image.width)||!Number.isInteger(image.height)||image.width<1||image.height<1||image.width>8192||image.height>8192||image.width*image.height>16777216||typeof image.pixels!=='string')throw Error('Invalid native texture');
    const data=Buffer.from(image.pixels,'base64');if(data.length!==image.width*image.height*4)throw Error('Invalid native texture data');
    const id=String(image.id);if(image.position){const old=textures.get(id),[x,y]=image.position;if(!old||!Number.isInteger(x)||!Number.isInteger(y)||x<0||y<0||x+image.width>old.width||y+image.height>old.height)throw Error('Invalid native texture update');for(let row=0;row<image.height;row++)data.copy(old.data,((y+row)*old.width+x)*4,row*image.width*4,(row+1)*image.width*4);}else textures.set(id,{width:image.width,height:image.height,data});
   }
   for(const id of result.free||[])textures.delete(String(id));
   let size=0;for(const image of textures.values())size+=image.data.length;if(size>96*1024*1024)throw Error('Native texture limit exceeded');
   active=Number.isInteger(result.activeAlerts)&&result.activeAlerts>0;
   const alerts=(Array.isArray(result.nativeAlerts)?result.nativeAlerts:[]).slice(0,1000).filter(a=>validId(a.id)&&typeof a.enabled==='boolean').map(a=>({_id:'native-'+a.id,name:short(a.name,100),symbol:short(a.symbol,64),tf:short(a.tf,16),enabled:a.enabled,source:'native'}));
   const summary=JSON.stringify([alerts,active]);if(summary!==summaryKey){await db.collection('web_native_workspaces').updateOne({_id:userId},{$set:{alerts,active,updatedAt:new Date()}},{upsert:true});summaryKey=summary;}
   const events=Array.isArray(result.nativeEvents)?result.nativeEvents.slice(0,2000):[];let newest=cursor;const operations=[],committed=[];
   for(const event of events){
    if(!validId(event.id)||!validId(event.alertId)||(!Number.isFinite(event.time)||Math.abs(event.time)>8640000000000000))continue;
    const key=String(event.id),fingerprint=JSON.stringify([event.status,event.receipts,event.read]);if(seen.get(key)===fingerprint){if(/^[a-f0-9]{64}$/.test(event.version||''))acks.set(event.id,event.version);continue;}committed.push({key,fingerprint,id:event.id,version:event.version});
    const receipts=(Array.isArray(event.receipts)?event.receipts:[]).slice(0,8).map(r=>({channel:short(r.channel,100),status:status(r.status),...(r.reason?{error:short(r.reason,2000)}:{})}));
    const update={$set:{receipts,status:status(event.status),finishedAt:Number.isFinite(event.completed)?new Date(event.completed):null},$setOnInsert:{userId,source:'native',nativeId:event.id,name:short(event.name,100),symbol:short(event.symbol,64),tf:short(event.tf,16),message:short(event.message,16000),barTime:event.time,createdAt:new Date(event.time)}};
    if(event.read===true)update.$set.read=true;else update.$setOnInsert.read=false;
    const query={userId,alertId:'native:'+userId+':'+event.alertId,key};
    if(event.id>cursor)operations.push({updateOne:{filter:query,update,upsert:true}});else{delete update.$setOnInsert;operations.push({updateOne:{filter:query,update}});}
    newest=Math.max(newest,event.id);
   }
   if(operations.length)await db.collection('web_alert_events').bulkWrite(operations,{ordered:false});for(const e of committed){seen.set(e.key,e.fingerprint);if(/^[a-f0-9]{64}$/.test(e.version||''))acks.set(e.id,e.version);}
   if(newest!==cursor){cursor=newest;await db.collection('web_native_workspaces').updateOne({_id:userId},{$set:{lastNativeId:cursor}},{upsert:true});}
   if(seen.size>4000)for(const key of [...seen.keys()].slice(0,seen.size-3000))seen.delete(key);
   delete result.nativeEvents;delete result.nativeAlerts;delete result.activeAlerts;
  },
  fullTextures(){return [...textures].map(([id,t])=>({id,width:t.width,height:t.height,position:null,pixels:t.data.toString('base64')}));},
 };
}
