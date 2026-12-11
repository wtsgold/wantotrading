// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test';import assert from 'node:assert/strict';
import {mkdtempSync,rmSync} from 'node:fs';import {join,resolve} from 'node:path';import {tmpdir} from 'node:os';
import {startLocal} from '../local.mjs';import {defaults} from '../model.mjs';
const mongo=process.env.WANTO_TEST_MONGO;
test('real authentication, role enforcement, user isolation, CSRF, revocation and restart persistence',{skip:!mongo,timeout:120000},async t=>{
 const dir=mkdtempSync(join(tmpdir(),'wanto-web-test-')),password='Synthetic-fixture-password-2026!';let app;
 const options={dataDir:dir,mongoBinary:mongo,worker:process.execPath,port:0};
 const webOptions={marketClient:{call:async()=>({read_only:true}),close:async()=>{}},intelligence:{news:async()=>({categories:{}}),heatmap:async()=>({rows:[]}),close(){}}};
 const jar=()=>({cookie:''}),owner=jar(),member=jar();
 async function send(path,{who,method='GET',data,origin}={}){const headers={...(who?.cookie?{cookie:who.cookie}:{}),...(method!=='GET'?{origin:origin||app.url,'content-type':'application/json'}:{})};const response=await fetch(app.url+path,{method,headers,body:data===undefined?undefined:JSON.stringify(data)});if(who){const cookies=response.headers.getSetCookie().map(v=>v.split(';')[0]);if(cookies.length)who.cookie=cookies.join('; ');}const value=await response.json();return {status:response.status,value};}
 try{
  app=await startLocal(options,{webOptions});
  await t.test('anonymous chart access is public, bounded and separate from private account APIs',async()=>{assert.equal((await send('/api/preferences')).status,401);assert.equal((await send('/api/market',{method:'POST',data:{method:'status'}})).status,401);assert.equal((await send('/api/guest/market',{method:'POST',data:{method:'bars',symbol:'BINANCE:BTCUSDT',count:500}})).status,200);for(const query of [{method:'bars',count:1001},{method:'fundamentals'},{method:'exec'}])assert.notEqual((await send('/api/guest/market',{method:'POST',data:query})).status,200);assert.equal((await send('/api/guest/market',{method:'POST',data:{method:'status'},origin:'https://foreign.example'})).status,403);});
  const a=await send('/api/auth/sign-up/email',{who:owner,method:'POST',data:{email:'owner@example.test',password,name:'Owner'}});assert.equal(a.status,200,JSON.stringify(a.value));
  const ownerMe=(await send('/api/me',{who:owner})).value;assert.equal(ownerMe.user.role,'admin');assert.match(owner.cookie,/wantotrading-web/);
  const escalation=await send('/api/auth/sign-up/email',{who:member,method:'POST',data:{email:'member@example.test',password,name:'Member',role:'admin'}});assert.equal(escalation.status,400);
  const b=await send('/api/auth/sign-up/email',{who:member,method:'POST',data:{email:'member@example.test',password,name:'Member'}});assert.equal(b.status,200,JSON.stringify(b.value));
  const memberMe=(await send('/api/me',{who:member})).value;assert.equal(memberMe.user.role,'user');const id=memberMe.user.id;
  await t.test('a claimed admin role at signup or profile update grants no privilege',async()=>{assert.equal((await send('/api/admin/users',{who:member})).status,403);await send('/api/auth/update-user',{who:member,method:'POST',data:{role:'admin'}});assert.equal((await send('/api/me',{who:member})).value.user.role,'user');assert.equal((await send('/api/auth/admin/list-users',{who:member})).status,404);});
  await t.test('watchlists and chart settings belong to the authenticated user only',async()=>{
   const saved=await send('/api/preferences',{who:owner,method:'PUT',data:{version:0,preferences:{...defaults(),watchlist:['NASDAQ:OWNER_PRIVATE'],timezone:'America/Los_Angeles'}}});assert.equal(saved.status,200);assert.equal(saved.value.version,1);
   const other=await send('/api/preferences?userId='+ownerMe.user.id,{who:member});assert.ok(!other.value.preferences.watchlist.includes('NASDAQ:OWNER_PRIVATE'));
   assert.equal((await send('/api/preferences',{who:member,method:'PUT',data:{version:0,userId:ownerMe.user.id,preferences:defaults()}})).status,400);
   assert.equal((await send('/api/preferences',{who:owner,method:'PUT',data:{version:0,preferences:defaults()}})).status,409);
  });
  await t.test('cross-site writes and arbitrary worker actions are rejected',async()=>{
   assert.equal((await send('/api/preferences',{who:owner,method:'PUT',origin:'https://foreign.test',data:{version:1,preferences:defaults()}})).status,403);
   assert.equal((await send('/api/market',{who:owner,method:'POST',data:{method:'exec',path:'private'}})).status,400);
   assert.equal((await send('/api/market',{who:owner,method:'POST',data:{method:'status'}})).value.read_only,true);
  });
  await t.test('disabled users lose current and future access; enabling does not revive revoked sessions',async()=>{
   assert.equal((await send('/api/admin/users/'+id,{who:owner,method:'POST',data:{action:'disable'}})).status,200);
   assert.equal((await send('/api/me',{who:member})).status,401);
   assert.notEqual((await send('/api/auth/sign-in/email',{who:member,method:'POST',data:{email:'member@example.test',password}})).status,200);
   assert.equal((await send('/api/admin/users/'+id,{who:owner,method:'POST',data:{action:'enable'}})).status,200);
   assert.equal((await send('/api/me',{who:member})).status,401);
   assert.equal((await send('/api/auth/sign-in/email',{who:member,method:'POST',data:{email:'member@example.test',password}})).status,200);
  });
  await t.test('role changes revoke old sessions and the site owner cannot be locked out',async()=>{
   await send('/api/admin/users/'+id,{who:owner,method:'POST',data:{action:'makeAdmin'}});assert.equal((await send('/api/me',{who:member})).status,401);
   await send('/api/auth/sign-in/email',{who:member,method:'POST',data:{email:'member@example.test',password}});assert.equal((await send('/api/admin/users',{who:member})).status,200);
   assert.equal((await send('/api/admin/users/'+ownerMe.user.id,{who:member,method:'POST',data:{action:'disable'}})).status,400);
   await send('/api/admin/users/'+id,{who:owner,method:'POST',data:{action:'makeUser'}});assert.equal((await send('/api/me',{who:member})).status,401);
  });
  await t.test('registration controls persist and private credentials are not returned',async()=>{
   await send('/api/admin/settings',{who:owner,method:'PUT',data:{registrationOpen:false}});
   assert.equal((await send('/api/auth/sign-up/email',{method:'POST',data:{email:'closed@example.test',password,name:'Closed'}})).status,403);
   const listing=(await send('/api/admin/users',{who:owner})).value;assert.equal(listing.total,2);assert.ok(!JSON.stringify(listing).includes(password));assert.ok(listing.users.every(u=>!('password'in u)&&!('token'in u)));
   const account=await app.db.collection('account').findOne({providerId:'credential'});assert.notEqual(account.password,password);assert.ok(account.password.length>50);
  });
  await app.close();app=await startLocal(options,{webOptions});
  await t.test('restart retains users, auth secret, settings and account isolation',async()=>{assert.equal((await send('/api/me',{who:owner})).status,200);const p=(await send('/api/preferences',{who:owner})).value;assert.equal(p.preferences.timezone,'America/Los_Angeles');assert.deepEqual(p.preferences.watchlist,['NASDAQ:OWNER_PRIVATE']);assert.equal((await send('/api/bootstrap')).value.registrationOpen,false);});
  await t.test('password changes revoke other devices and logout ends the current session',async()=>{
   const otherOwner=jar();assert.equal((await send('/api/auth/sign-in/email',{who:otherOwner,method:'POST',data:{email:'owner@example.test',password}})).status,200);
   assert.equal((await send('/api/auth/change-password',{who:owner,method:'POST',data:{currentPassword:password,newPassword:password+'-changed',revokeOtherSessions:true}})).status,200);
   assert.equal((await send('/api/me',{who:otherOwner})).status,401);assert.equal((await send('/api/me',{who:owner})).status,200);
   assert.equal((await send('/api/auth/sign-out',{who:owner,method:'POST',data:{}})).status,200);assert.equal((await send('/api/me',{who:owner})).status,401);
  });
 }finally{await app?.close();const actual=resolve(dir);assert.ok(actual.startsWith(resolve(tmpdir())+requireSeparator()+'wanto-web-test-'));rmSync(actual,{recursive:true,force:true});}
});
function requireSeparator(){return process.platform==='win32'?'\\':'/';}
