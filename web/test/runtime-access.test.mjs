// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test';
import assert from 'node:assert/strict';
import {runtimeAccess,localRuntimeUsers} from '../runtime-access.mjs';
import {createTerminals} from '../terminal.mjs';
const id='0123456789abcdef01234567',member={_id:id,role:'user'},admin={_id:'123456789abcdef012345678',role:'admin'};
test('local execution grants are distinct from roles and never enable public native execution',()=>{
 assert.equal(runtimeAccess({user:member}),false);
 assert.equal(runtimeAccess({user:member,localUsers:[id]}),true);
 assert.equal(member.role,'user');
 assert.equal(runtimeAccess({user:admin}),true);
 for(const user of [member,admin]){
  assert.equal(runtimeAccess({user,localUsers:[id],publicDeployment:true}),false);
  assert.equal(runtimeAccess({user,image:'wanto/terminal:v1',publicDeployment:true}),true);
  assert.equal(runtimeAccess({user:{...user,banned:true},localUsers:[id],image:'wanto/terminal:v1'}),false);
 }
 assert.equal(runtimeAccess({user:{...member,_id:admin._id},localUsers:[id]}),false);
 assert.equal(runtimeAccess({user:null,image:'wanto/terminal:v1'}),false);
 assert.deepEqual(localRuntimeUsers([id,id]),[id]);
 for(const value of [null,{},['user@example.test'],Array(129).fill(id)])assert.throws(()=>localRuntimeUsers(value));
});
test('terminal HTTP, background control and snapshots all enforce the same runtime policy',async()=>{
 for(const publicDeployment of [false,true]){
  const db={collection:()=>({findOne:async()=>member,find:()=>({limit:()=>({toArray:async()=>[]})})})};
  const terminal=createTerminals({db,state:'unused',publicDeployment,localUsers:publicDeployment?[id]:[],secret:'test'.repeat(16)});
  try{
   await assert.rejects(terminal.handle({userId:id,user:member,path:'/api/terminal/open',method:'POST'}),{status:403});
   await assert.rejects(terminal.control(id,1,{enabled:false}),{status:403});
   await assert.rejects(terminal.snapshot(id),{status:403});
   assert.equal(await terminal.wake(id),undefined);
  }finally{await terminal.close();}
 }
});
