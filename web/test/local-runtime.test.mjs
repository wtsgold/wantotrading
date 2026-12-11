// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,rmSync,readFileSync} from 'node:fs';
import {join,resolve} from 'node:path';
import {tmpdir} from 'node:os';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {fileURLToPath} from 'node:url';
import {startLocal} from '../local.mjs';
const mongo=process.env.WANTO_TEST_MONGO,terminal=process.env.WANTO_TEST_TERMINAL;
test('ordinary local account: explicit grant, PC frames, unchanged role and restart/revoke',{skip:!mongo||!terminal,timeout:240000},async()=>{
 const dir=mkdtempSync(join(tmpdir(),'wanto-runtime-test-')),password='Synthetic-local-access-2026!';let app;
 const options={dataDir:dir,mongoBinary:mongo,worker:process.execPath,terminalBinary:terminal,port:0};
 const webOptions={marketClient:{call:async()=>({read_only:true}),close:async()=>{}},intelligence:{close(){}}};
 const owner={},member={},other={};
 async function send(path,{who,method='GET',data}={}){
  const response=await fetch(app.url+path,{method,headers:{...(who?.cookie?{cookie:who.cookie}:{}),...(method!=='GET'?{origin:app.url,'content-type':'application/json'}:{})},body:data===undefined?undefined:JSON.stringify(data)});
  if(who){const cookies=response.headers.getSetCookie();if(cookies.length)who.cookie=cookies.map(value=>value.split(';')[0]).join('; ');}
  return {status:response.status,value:await response.json()};
 }
 async function access(action,id){await promisify(execFile)(process.execPath,[fileURLToPath(new URL('../local-access.mjs',import.meta.url)),dir,action,id]);}
 try{
  app=await startLocal(options,{webOptions});
  for(const [who,name]of [[owner,'owner'],[member,'member'],[other,'other']])assert.equal((await send('/api/auth/sign-up/email',{who,method:'POST',data:{email:name+'@example.test',password,name}})).status,200);
  const before=(await send('/api/me',{who:member})).value;assert.equal(before.user.role,'user');assert.equal(before.features.fullTerminal,false);
  assert.equal((await send('/api/terminal/open',{who:member,method:'POST',data:{}})).status,403);
  await access('grant',before.user.id);
  const secrets=readFileSync(join(dir,'local-secrets.json'),'utf8');
  await app.close();app=await startLocal(options,{webOptions});
  assert.equal(readFileSync(join(dir,'local-secrets.json'),'utf8'),secrets);
  const after=(await send('/api/me',{who:member})).value;assert.equal(after.user.role,'user');assert.equal(after.features.fullTerminal,true);
  assert.equal((await send('/api/admin/users',{who:member})).status,403);
  assert.equal((await send('/api/terminal/open',{who:other,method:'POST',data:{}})).status,403);
  const opened=await send('/api/terminal/open',{who:member,method:'POST',data:{}});assert.equal(opened.status,200,JSON.stringify(opened.value));
  const frame=await send('/api/terminal/frame',{who:member,method:'POST',data:{id:opened.value.id,width:1000,height:800,events:[]}});
  assert.equal(frame.status,200,JSON.stringify(frame.value));assert.ok(frame.value.meshes.length>0);assert.ok(frame.value.rail.some(row=>row.key==='WorldMonitor'));
  assert.equal((await send('/api/terminal/frame',{who:other,method:'POST',data:{id:opened.value.id,width:1000,height:800,events:[]}})).status,403);
  await send('/api/terminal/close',{who:member,method:'POST',data:{id:opened.value.id}});
  await access('revoke',before.user.id);await app.close();app=await startLocal(options,{webOptions});
  assert.equal((await send('/api/me',{who:member})).value.features.fullTerminal,false);
  assert.equal((await send('/api/terminal/open',{who:member,method:'POST',data:{}})).status,403);
 }finally{await app?.close();assert.ok(resolve(dir).startsWith(resolve(tmpdir())));rmSync(dir,{recursive:true,force:true});}
});
