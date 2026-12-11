import test from 'node:test';
import assert from 'node:assert/strict';
import {bytes} from '../public/terminal-ui.mjs';

test('frame decoder preserves binary meshes, UTF-8 bytes and empty buffers',()=>{
 const input=Buffer.concat([Buffer.from(Array.from({length:256},(_,i)=>i)),Buffer.from('顶底 📈')]);
 assert.deepEqual(Buffer.from(bytes(input.toString('base64'))),input);
 assert.equal(bytes('').length,0);
});

test('older browsers decode the same frame without per-byte callbacks',()=>{
 const saved=Object.getOwnPropertyDescriptor(Uint8Array,'fromBase64');
 try{Object.defineProperty(Uint8Array,'fromBase64',{value:undefined,configurable:true});const input=Buffer.alloc(1024*1024);for(let i=0;i<input.length;i++)input[i]=i%251;assert.deepEqual(Buffer.from(bytes(input.toString('base64'))),input);}
 finally{if(saved)Object.defineProperty(Uint8Array,'fromBase64',saved);else delete Uint8Array.fromBase64;}
});
