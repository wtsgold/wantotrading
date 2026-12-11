// SPDX-License-Identifier: AGPL-3.0-only
export const fail=(status,message)=>Object.assign(new Error(message),{status});
const exact=(object,keys)=>object&&typeof object==='object'&&!Array.isArray(object)&&Object.keys(object).every(k=>keys.includes(k));
export function preferences(input){
 if(!exact(input,['watchlist','panels','timezone','layout','indicators','newsMarket','drawings']))throw fail(400,'设置格式无效');
 const id=s=>typeof s==='string'&&s.length>0&&s.length<=64&&/^[A-Z0-9:^._=!-]+$/i.test(s);
 const list=input.watchlist??[];
 if(!Array.isArray(list)||list.length>100||!list.every(id))throw fail(400,'自选最多保存100个代码');
 const panels=input.panels??[{symbol:'BINANCE:BTCUSDT',tf:'1D'}];
 if(!Array.isArray(panels)||panels.length<1||panels.length>4||!panels.every(p=>exact(p,['symbol','tf','studies'])&&id(p.symbol)&&['1m','3m','5m','15m','30m','1h','4h','1D','1W'].includes(p.tf)))throw fail(400,'图表设置无效');
 for(const p of panels)if(p.studies!==undefined&&(!Array.isArray(p.studies)||p.studies.length>8||!p.studies.every(s=>exact(s,['scriptId','builtin','inputs'])&&(typeof s.scriptId==='string'&&/^[a-f0-9]{24}$/.test(s.scriptId)||typeof s.builtin==='string'&&/^[a-z0-9_-]{1,80}$/i.test(s.builtin))&&(!s.inputs||typeof s.inputs==='object'&&!Array.isArray(s.inputs)&&JSON.stringify(s.inputs).length<16000))))throw fail(400,'图表指标配置无效');
 const timezone=input.timezone||'UTC';try{new Intl.DateTimeFormat('en',{timeZone:timezone});}catch{throw fail(400,'时区无效');}
 const indicators=input.indicators||['ma20','ma50'];
 if(!Array.isArray(indicators)||!indicators.every(v=>['ma20','ma50','ema12','ema26','rsi14'].includes(v)))throw fail(400,'指标选项无效');
 const layout=input.layout||1;if(![1,2,4].includes(layout))throw fail(400,'布局无效');
 const newsMarket=input.newsMarket||'all';if(!['all','crypto','stocks','energy'].includes(newsMarket))throw fail(400,'新闻市场无效');
 const drawings=input.drawings||{};
 if(!drawings||typeof drawings!=='object'||Array.isArray(drawings)||Object.keys(drawings).length>100||JSON.stringify(drawings).length>262144)throw fail(400,'画线数量超过限制');
 for(const[symbol,rows]of Object.entries(drawings))if(!id(symbol)||['__proto__','constructor','prototype'].includes(symbol)||!Array.isArray(rows)||rows.length>100||!rows.every(r=>exact(r,['tool','points'])&&['trend','horizontal'].includes(r.tool)&&Array.isArray(r.points)&&r.points.length===(r.tool==='trend'?2:1)&&r.points.every(p=>exact(p,['time','price'])&&Number.isFinite(p.time)&&Math.abs(p.time)<=8640000000000000&&Number.isFinite(p.price))))throw fail(400,'画线数据无效');
 return {watchlist:[...new Set(list)],panels,timezone,layout,indicators:[...new Set(indicators)],newsMarket,drawings};
}
export function marketRequest(input){
 if(!exact(input,['method','symbol','symbols','market','exchange','query','tf','count']))throw fail(400,'行情请求格式无效');
 if(!['status','catalog','search','bars','quotes','news','fundamentals','depth'].includes(input.method))throw fail(400,'未开放此操作');
 if(input.count!==undefined&&(!Number.isInteger(input.count)||input.count<1||input.count>3000))throw fail(400,'单次最多读取3000根K线');
 const validSymbol=s=>typeof s==='string'&&s.length<=64&&/^[A-Z0-9:^._=!-]+$/i.test(s);if(input.symbol!==undefined&&!validSymbol(input.symbol)||input.symbols!==undefined&&(!Array.isArray(input.symbols)||!input.symbols.every(validSymbol)))throw fail(400,'标的代码无效');if(input.market!==undefined&&!['us','cn','india','crypto'].includes(input.market)||input.exchange!==undefined&&!['BINANCE','GATE','OKX'].includes(input.exchange))throw fail(400,'市场无效');
 if(input.query!==undefined&&(typeof input.query!=='string'||input.query.length>80))throw fail(400,'搜索内容过长');
 if(input.symbols!==undefined&&(!Array.isArray(input.symbols)||input.symbols.length>100))throw fail(400,'单次最多查询100个代码');
 if(input.tf!==undefined&&!['1m','3m','5m','15m','30m','1h','4h','1D','1W'].includes(input.tf))throw fail(400,'周期无效');
 if(input.method==='bars'&&!input.count)input={...input,count:500};
 return input;
}
export const defaults=()=>preferences({watchlist:['BINANCE:BTCUSDT','NASDAQ:AAPL'],timezone:'UTC'});
