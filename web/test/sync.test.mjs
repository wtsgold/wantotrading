// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test';import assert from 'node:assert/strict';
import {startLocal} from '../local.mjs';import {mergeSync,cleanSync,createSync} from '../sync.mjs';import {createAgent} from '../agent.mjs';
import {mkdtempSync,rmSync} from 'node:fs';import {tmpdir} from 'node:os';import {join} from 'node:path';
test('three-way sync merges independent devices, deletions and conflicts without accepting machine paths',()=>{
 const base={scripts:{'a.pine':'A','b.pine':'B'},settings:{language:'en'}};const local={scripts:{'b.pine':'B'},settings:{language:'en'}};const remote={scripts:{...base.scripts,'c.pine':'C'},settings:{language:'zh-Hans'}};
 const result=mergeSync(base,local,remote);assert.deepEqual(result.data,{scripts:{'b.pine':'B','c.pine':'C'},settings:{language:'zh-Hans'}});assert.equal(result.conflicts.length,0);
 assert.equal(mergeSync({settings:{theme:'old'}},{settings:{theme:'local'}},{settings:{theme:'remote'}}).conflicts.length,1);
 const lists=names=>({watchlists:{lists:[{id:1,name:'Main',json:JSON.stringify(names.map(id=>({Symbol:{id}})))}]}});
 const both=mergeSync(lists(['A']),lists(['A','B']),lists(['A','C']));assert.equal(both.conflicts.length,0);assert.deepEqual(JSON.parse(both.data.watchlists.lists[0].json).map(x=>x.Symbol.id).sort(),['A','B','C']);
 assert.throws(()=>cleanSync({settings:{scripts_dir:'C:/private'}}));assert.throws(()=>cleanSync({scripts:{'../x.py':'bad'}}));assert.throws(()=>cleanSync({settings:{api_key:'bad'}}));
});
test('real device login, shared account sync, revocation and API-agent authorization', {skip:!process.env.WANTO_TEST_MONGO},async t=>{
 const dir=mkdtempSync(join(tmpdir(),'wanto-sync-test-'));let app;
 try{
  const market={async call(){return {bars:[]};},async close(){}};app=await startLocal({dataDir:dir,mongoBinary:process.env.WANTO_TEST_MONGO,worker:process.env.WANTO_TEST_MONGO,port:0},{webOptions:{marketClient:market,intelligence:{news:async()=>({}),close(){}}}});
  const browser={},other={};async function call(path,{who=browser,method='GET',data,token}={}){const r=await fetch(app.url+path,{method,headers:{origin:app.url,...(who.cookie?{cookie:who.cookie}:{}),...(token?{authorization:'Bearer '+token}:{}),...(data?{'content-type':'application/json'}:{})},body:data?JSON.stringify(data):undefined});for(const c of r.headers.getSetCookie())who.cookie=c.split(';')[0];return {status:r.status,data:await r.json()};}
  const password='Synthetic-device-password-2026!';for(const[who,email]of [[browser,'sync-owner@example.test'],[other,'sync-other@example.test']])assert.equal((await call('/api/auth/sign-up/email',{who,method:'POST',data:{name:'Sync QA',email,password}})).status,200);
  const signed=await call('/api/devices/sign-in',{who:{},method:'POST',data:{email:'sync-owner@example.test',password}});assert.equal(signed.status,200,JSON.stringify(signed.data));const token=signed.data.token;assert.match(token,/^[a-f0-9]{96}$/);
  await t.test('desktop and browser share only their verified account data',async()=>{
   assert.equal((await call('/api/sync',{who:{}})).status,401);const first=await call('/api/sync',{who:{},token,method:'POST',data:{version:0,base:{},data:{scripts:{'PC/中文.pine':'//@version=6\nindicator("顶")\nplot(close)'},settings:{language:'zh-Hans'}}}});assert.equal(first.status,200,JSON.stringify(first.data));const web=(await call('/api/sync')).data;assert.equal(web.data.scripts['PC/中文.pine'].includes('顶'),true);
   const next=structuredClone(web.data);next.settings.theme='Tern Light';assert.equal((await call('/api/sync',{method:'POST',data:{version:web.version,base:web.data,data:next}})).status,200);
   const desktop=(await call('/api/sync',{who:{},token,method:'POST',data:{version:first.data.version,base:first.data.data,data:first.data.data}})).data;assert.equal(desktop.data.settings.theme,'Tern Light');assert.deepEqual((await call('/api/sync',{who:other})).data.data,{});assert.equal((await call('/api/admin/users',{who:{},token})).status,403);
   assert.equal((await call('/api/sync',{who:{},token,method:'POST',data:{version:0,data:{settings:{scripts_dir:'elsewhere'}}}})).status,400);
  });
  await t.test('API assistant keys are scoped, encrypted and never returned',async()=>{
   const owner=(await call('/api/me')).data.user.id,member=(await call('/api/me',{who:other})).data.user.id;let requests=0;const sync=createSync({db:app.db}),agent=createAgent({db:app.db,secret:'synthetic-agent-private-secret-2026',sync,fetcher:async(url,options)=>{requests++;assert.equal(url,'https://api.openai.com/v1/chat/completions');assert.equal(options.headers.authorization,'Bearer synthetic-api-key');return new Response(JSON.stringify({choices:[{message:{content:'Synthetic answer 顶 / 底'}}]}),{status:200});}});
   async function run(userId,path,method,input){let out;await agent.handle({userId,path,method,body:async()=>input,json:(status,data)=>out={status,data}});return out;}
   await run(owner,'/api/agent/config','PUT',{provider:'openai',model:'synthetic-model',key:'synthetic-api-key'});const config=await run(owner,'/api/agent/config','GET');assert(config.data.configured);assert(!JSON.stringify(config).includes('synthetic-api-key'));assert(!(await run(member,'/api/agent/config','GET')).data.configured);assert.notEqual((await app.db.collection('web_agent_config').findOne({_id:owner})).key,'synthetic-api-key');
   const reply=await run(owner,'/api/agent/send','POST',{message:'Synthetic only'});assert.equal(reply.data.reply,'Synthetic answer 顶 / 底');assert.equal(requests,1);assert.equal((await run(member,'/api/agent/messages','GET')).data.messages.length,0);
   await run(owner,'/api/agent/script','POST',{path:'AI/测试.pine',source:'//@version=6\nindicator("test")\nplot(close)'});assert((await sync.current(owner)).data.scripts['AI/测试.pine']);
  });
  await t.test('signing out a desktop revokes its token without logging out the browser',async()=>{assert.equal((await call('/api/devices/sign-out',{who:{},token,method:'POST',data:{}})).status,200);assert.equal((await call('/api/sync',{who:{},token})).status,401);assert.equal((await call('/api/me')).status,200);});
 }finally{await app?.close();if(dir.startsWith(join(tmpdir(),'wanto-sync-test-')))rmSync(dir,{recursive:true,force:true});}
});
