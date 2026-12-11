// SPDX-License-Identifier: AGPL-3.0-only
import test from 'node:test';import assert from 'node:assert/strict';
import {preferences,marketRequest,defaults} from '../model.mjs';
import {seriesIndicators} from '../public/chart.mjs';
import {startLocal} from '../local.mjs';
import {mkdtempSync,writeFileSync,readFileSync,existsSync,rmSync} from 'node:fs';import {tmpdir} from 'node:os';import {join} from 'node:path';
test('user settings are bounded, typed, timezone-aware and cannot carry identities or scripts',()=>{
 assert.equal(defaults().panels[0].symbol,'BINANCE:BTCUSDT');assert.equal(preferences({timezone:'America/Los_Angeles'}).timezone,'America/Los_Angeles');
 for(const value of [{userId:'other'},{timezone:'invalid/timezone'},{layout:9},{panels:[{symbol:'BTC',tf:'5s'}]},{indicators:['eval(code)']},{watchlist:Array(101).fill('BTC')}])assert.throws(()=>preferences(value));
});
test('lightweight drawings accept bounded finite chart anchors only',()=>{
 const line={tool:'trend',points:[{time:1,price:12},{time:2,price:13}]};
 assert.deepEqual(preferences({drawings:{'BINANCE:BTCUSDT':[line]}}).drawings['BINANCE:BTCUSDT'],[line]);
 for(const row of [{tool:'exec',points:[]},{...line,path:'private'},{tool:'horizontal',points:line.points},{tool:'trend',points:[{time:1,price:NaN},{time:2,price:1}]},{tool:'trend',points:[{time:Infinity,price:1},{time:2,price:1}]}])assert.throws(()=>preferences({drawings:{BTC:[row]}}));
 assert.throws(()=>preferences({drawings:{BTC:Array(101).fill(line)}}));
});
test('public market requests cannot run scripts, fetch destinations or unbounded scans',()=>{
 assert.equal(marketRequest({method:'bars',symbol:'NASDAQ:AAPL'}).count,500);
 for(const value of [{method:'exec'},{method:'bars',count:3001},{method:'corporate'},{method:'bars',path:'workspace.db'},{method:'bars',url:'http://localhost/private'},{method:'bars',tf:'5s'}])assert.throws(()=>marketRequest(value));
});
test('SMA and Wilder RSI retain missing warmup and edge-case results',()=>{
 const bars=values=>values.map(close=>({close}));const up=seriesIndicators(bars(Array.from({length:30},(_,i)=>i+1)));
 assert.equal(up.ma20[18],null);assert.equal(up.ma20[19],10.5);assert.equal(up.ma20[29],20.5);assert.equal(up.rsi14[13],null);assert.equal(up.rsi14[29],100);
 assert.equal(seriesIndicators(bars(Array(30).fill(10))).rsi14[29],50);
 assert.equal(seriesIndicators(bars(Array.from({length:30},(_,i)=>30-i))).rsi14[29],0);
 assert.equal(up.ma50[29],null);
});
test('a pre-existing unrelated folder is refused before any database or secret is created',async()=>{
 const dir=mkdtempSync(join(tmpdir(),'wanto-web-isolation-'));try{writeFileSync(join(dir,'existing.txt'),'unchanged');await assert.rejects(startLocal({dataDir:dir,mongoBinary:process.execPath,worker:process.execPath,port:0}),/independent web data directory/);assert.equal(readFileSync(join(dir,'existing.txt'),'utf8'),'unchanged');assert.equal(existsSync(join(dir,'local-secrets.json')),false);}finally{rmSync(dir,{recursive:true,force:true});}
});
