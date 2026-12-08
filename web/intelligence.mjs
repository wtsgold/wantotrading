// SPDX-License-Identifier: AGPL-3.0-only
// The public intelligence adapters are shared with the desktop integration.
import {createWhaleService} from '../integrations/world-monitor/whales.mjs';
import {createPredictionService} from '../integrations/world-monitor/polymarket.mjs';
import {createSocialService} from '../integrations/world-monitor/social.mjs';
import {readFileSync} from 'node:fs';
import WebSocket from 'ws';
export async function providerJson(url,options={}){
 const response=await fetch(url,{headers:{accept:'application/json','user-agent':'wantotrading-web/0.1',...options.headers},signal:AbortSignal.timeout(20000),redirect:'error'});
 if(!response.ok)throw Object.assign(Error('数据源暂时不可用'),{status:response.status,retryAfterMs:Math.min(3600000,Math.max(60000,(Number(response.headers.get('retry-after'))||60)*1000))});
 const chunks=[];let size=0;for await(const part of response.body){size+=part.length;if(size>10*1024*1024)throw Error('数据响应过大');chunks.push(part);}return JSON.parse(Buffer.concat(chunks).toString('utf8'));
}
export function createIntelligence(market,{fetchJson=providerJson,createSocket=url=>new WebSocket(url,{maxPayload:1024*1024})}={}){
 const registry=JSON.parse(readFileSync(new URL('../integrations/world-monitor/voices.json',import.meta.url)));
 const whales=createWhaleService({fetchJson,createSocket}),predictions=createPredictionService({fetchJson});
 let newsCache=null,newsUntil=0,newsPending,heatCache=null,heatUntil=0,heatPending;
 const news=async()=>{
  if(newsCache&&Date.now()<newsUntil)return newsCache;if(newsPending)return newsPending;
  newsPending=(async()=>{const entries=await Promise.allSettled([['stocks','AMEX:SPY'],['crypto','BINANCE:BTCUSDT'],['energy','AMEX:USO']].map(async([category,symbol])=>({category,...await market.call({method:'news',symbol})})));
   const categories={};for(const row of entries)if(row.status==='fulfilled')categories[row.value.category]={items:(row.value.items||[]).map(n=>({title:n.title,link:n.link,publishedAt:n.time,source:n.publisher}))};
   if(!Object.keys(categories).length)return newsCache?{...newsCache,stale:true}:{categories:{},stale:true};
   newsCache={categories,fetchedAt:new Date().toISOString(),stale:entries.some(r=>r.status==='rejected')};newsUntil=Date.now()+120000;return newsCache;
  })().finally(()=>newsPending=null);return newsPending;
 };
 const social=createSocialService({fetchJson,news,registry});
 if(process.env.WANTO_X_BEARER)social.configure({enabled:true,key:process.env.WANTO_X_BEARER});
 const heatmap=async()=>{
  if(heatCache&&Date.now()<heatUntil)return heatCache;if(heatPending)return heatPending;
  heatPending=(async()=>{try{
   const data=await fetchJson('https://data-api.binance.vision/api/v3/ticker/24hr');if(!Array.isArray(data))throw Error();
   const rows=data.filter(q=>/^[A-Z0-9]+USDT$/.test(q.symbol)&&Number(q.lastPrice)>0&&Number(q.quoteVolume)>0).map(q=>({symbol:'BINANCE:'+q.symbol,price:Number(q.lastPrice),change:Number(q.priceChangePercent),turnover:Number(q.quoteVolume),time:Number(q.closeTime)})).filter(q=>Number.isFinite(q.change)&&Number.isFinite(q.turnover)).sort((a,b)=>b.turnover-a.turnover).slice(0,120);
   if(!rows.length)throw Error();heatCache={rows,source:'Binance公开24小时行情',fetchedAt:new Date().toISOString(),stale:false};heatUntil=Date.now()+60000;return heatCache;
  }catch{return heatCache?{...heatCache,stale:true}:{rows:[],stale:true,source:'Binance公开24小时行情'};}})().finally(()=>heatPending=null);return heatPending;
 };
 return {news,heatmap,predictions,
  async whales(){if(!whales.snapshot().enabled)whales.configure({enabled:true});await whales.poll();return whales.snapshot();},
  async voices(){await social.poll();await social.pollNews();return social.snapshot();},
  close(){whales.close();social.close();},
 };
}
