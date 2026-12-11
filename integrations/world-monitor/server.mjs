// SPDX-License-Identifier: AGPL-3.0-only
// Local web host for the independently licensed World Monitor application.
// The native Opentern host communicates with it through HTTP only.
import {localeClient,localeResponse} from "../shared/locale.mjs";
import { createServer, request as httpRequest } from 'node:http';
import { randomBytes, timingSafeEqual } from 'node:crypto';
import { createReadStream, existsSync, readFileSync, writeFileSync, realpathSync, statSync } from 'node:fs';
import { dirname, extname, isAbsolute, join, relative, resolve } from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { pipeline } from 'node:stream/promises';
import { createTransportService, REGIONS } from './transport.mjs';
import { createTranslator } from './translation.mjs';
import { createAisMonitor } from './ais.mjs';
import { createRequire } from 'node:module';
import { createDwellTracker } from './ships.mjs';
import { createWhaleService } from './whales.mjs';
import { createSocialService } from './social.mjs';
import { createPredictionService } from './polymarket.mjs';
import { createOpenAis } from './open-ais.mjs';

// Capture Node's fetch before the upstream sidecar installs its own SSRF guard.
// These calls use fixed provider URLs, never a browser-supplied destination.
const outboundFetch = globalThis.fetch.bind(globalThis);
async function providerJson(url,options={}) {
  const response = await outboundFetch(url, { headers: { 'user-agent': 'Opentern-LocalDashboard/1.0', accept: 'application/json',...options.headers }, signal: AbortSignal.timeout(20_000), redirect: 'error' });
  if (!response.ok) throw Object.assign(new Error('Data provider unavailable'), { status: [401,403,429].includes(response.status) ? response.status : 502, retryAfterMs:Math.min(3600_000,Math.max(60_000,(Number(response.headers.get('retry-after'))||60)*1000)) });
  const reader = response.body.getReader(); let size = 0; const parts = [];
  try { for (;;) { const {value, done} = await reader.read(); if (done) break; size += value.byteLength; if (size > 10*1024*1024) throw new Error('Provider response too large'); parts.push(Buffer.from(value)); } }
  finally { await reader.cancel().catch(()=>{}); }
  return JSON.parse(Buffer.concat(parts).toString('utf8'));
}
async function rankingHtml(){
  const response=await outboundFetch('https://companiesmarketcap.com/',{headers:{'user-agent':'Opentern-LocalDashboard/1.0',accept:'text/html'},signal:AbortSignal.timeout(15000),redirect:'error'});
  if(!response.ok)throw new Error('Ranking unavailable');
  const reader=response.body.getReader();let size=0;const chunks=[];try{for(;;){const {done,value}=await reader.read();if(done)break;size+=value.byteLength;if(size>3*1024*1024)throw new Error('Ranking too large');chunks.push(Buffer.from(value));}}finally{await reader.cancel().catch(()=>{});}return Buffer.concat(chunks).toString('utf8');
}

async function requestJson(req,max=8192) {
  if (!req.headers['content-type']?.startsWith('application/json')) throw Object.assign(new Error('JSON required'), { status: 415 });
  if (req.headers['transfer-encoding'] || Number(req.headers['content-length'] || 0) > max) throw Object.assign(new Error('Request too large'), { status: 413 });
  let size = 0; const chunks = [];
  for await (const chunk of req) { size += chunk.length; if (size > max) throw Object.assign(new Error('Request too large'), { status: 413 }); chunks.push(chunk); }
  try { return JSON.parse(Buffer.concat(chunks).toString('utf8')); } catch { throw Object.assign(new Error('Invalid JSON'), { status: 400 }); }
}

const MIME = { '.html':'text/html; charset=utf-8', '.js':'text/javascript; charset=utf-8', '.mjs':'text/javascript; charset=utf-8', '.css':'text/css; charset=utf-8', '.json':'application/json', '.svg':'image/svg+xml', '.png':'image/png', '.jpg':'image/jpeg', '.webp':'image/webp', '.ico':'image/x-icon', '.woff2':'font/woff2', '.woff':'font/woff', '.ttf':'font/ttf', '.wasm':'application/wasm', '.zip':'application/zip', '.txt':'text/plain; charset=utf-8' };

export function safeFile(root, pathname) {
  let decoded;
  try { decoded = decodeURIComponent(pathname); } catch { return null; }
  if (decoded.includes('\0') || decoded.includes('\\') || decoded.split('/').includes('..')) return null;
  const full = resolve(root, '.' + decoded);
  const rel = relative(root, full);
  if (rel.startsWith('..') || isAbsolute(rel)) return null;
  if (!existsSync(full)) return null;
  const real = realpathSync(full);
  const realRel = relative(root, real);
  if (realRel.startsWith('..') || isAbsolute(realRel) || !statSync(real).isFile()) return null;
  return real;
}

function sameToken(left, right) {
  return typeof left === 'string' && /^[a-f0-9]{64}$/.test(left) && left.length === right.length && timingSafeEqual(Buffer.from(left), Buffer.from(right));
}

export async function startHost({root, state, port = 0, bindHost = '127.0.0.1', parentInput = process.stdin, apiFactory, fetchJson = providerJson, createAisSocket, fetchRanking=rankingHtml}) {
  const token = randomBytes(32).toString('hex');
  const apiToken = randomBytes(32).toString('hex');
  const signingKey=join(state,'session-secret');
  if(!existsSync(signingKey)) writeFileSync(signingKey,randomBytes(32).toString('hex'),{mode:0o600,flag:'wx'});
  process.env.WM_SESSION_SECRET=readFileSync(signingKey,'utf8');
  process.env.LOCAL_API_TOKEN = apiToken;
  process.env.MCP_TELEMETRY = 'false';
  process.env.USAGE_TELEMETRY = 'false';
  const createLocalApiServer = apiFactory ?? (await import(pathToFileURL(join(root,'src-tauri/sidecar/local-api-server.mjs')).href)).createLocalApiServer;
  const api = await createLocalApiServer({port:0, resourceDir:root, dataDir:state, cloudFallback:true, logger:{log(){},warn(){},error(){}}});
  const {port: apiPort} = await api.start();
  const localJson = path => new Promise((ok,no) => {
    const request = httpRequest({hostname:'127.0.0.1',port:apiPort,path,headers:{'x-worldmonitor-local-token':apiToken},timeout:10000}, response => {
      const chunks=[]; let size=0;
      response.on('data',chunk=>{size+=chunk.length; if(size>2*1024*1024) request.destroy(new Error('Response too large')); else chunks.push(chunk);});
      response.on('end',()=>{try{if(response.statusCode!==200)throw new Error('Unavailable');ok(JSON.parse(Buffer.concat(chunks).toString('utf8')));}catch{no(new Error('Local dataset unavailable'));}});
      response.on('error',no);
    });
    request.on('timeout',()=>request.destroy(new Error('Timeout'))); request.on('error',no); request.end();
  });
  const socketFactory=createAisSocket ?? (url=>{
    const WebSocket=createRequire(join(root,'package.json'))('ws');
    return new WebSocket(url,{perMessageDeflate:true,handshakeTimeout:10000,maxPayload:1024*1024});
  });
  const dwell=createDwellTracker();
  const ais=createAisMonitor({createSocket:socketFactory,onPosition:ship=>{if(dwell.snapshot().source==='iran')dwell.observe([ship]);}});
  const transport = createTransportService({fetchJson,
    snapshot:async()=>{
      if(ais.status()!=='not_configured')return ais.snapshot();
      // Global snapshots intentionally cap tanker samples. Query each bounded
      // region instead; never interpret an empty global sample as no ships.
      const results=await Promise.allSettled(REGIONS.map(({bounds:[w,s,e,n]})=>localJson('/api/maritime/v1/get-vessel-snapshot?'+new URLSearchParams({include_tankers:'true',sw_lat:s,sw_lon:w,ne_lat:n,ne_lon:e}))));
      const snapshots=results.filter(r=>r.status==='fulfilled' && r.value.dataAvailable && r.value.snapshot).map(r=>r.value.snapshot);
      return {dataAvailable:snapshots.length>0,snapshot:{snapshotAt:Math.max(0,...snapshots.map(s=>s.snapshotAt)),tankerReports:snapshots.flatMap(s=>s.tankerReports ?? [])}};
    },
    aviation:()=>localJson('/api/aviation/v1/list-airport-delays')});
  const translate = createTranslator({fetchJson});
  const registry=JSON.parse(readFileSync(join(dirname(fileURLToPath(import.meta.url)),'voices.json'),'utf8'));
  const panelTitles=readFileSync(join(dirname(fileURLToPath(import.meta.url)),'panel-titles.json'),'utf8');
  const profileFile=join(state,'market-watchlist.json');let initialProfiles;
  try{initialProfiles=JSON.parse(readFileSync(profileFile,'utf8'));}catch{}
  const whales=createWhaleService({fetchJson,createSocket:socketFactory});
  const social=createSocialService({fetchJson,ranking:fetchRanking,news:()=>localJson('/api/news/v1/list-feed-digest?variant=finance&lang=en'),registry,initialProfiles,onProfiles:profiles=>writeFileSync(profileFile,JSON.stringify(profiles),{mode:0o600})});
  const predictionFile=join(state,'prediction-watch.json');let initialWatch=[];try{initialWatch=JSON.parse(readFileSync(predictionFile,'utf8'));if(!Array.isArray(initialWatch))initialWatch=[];}catch{}
  const predictions=createPredictionService({fetchJson,initialWatch,onWatch:ids=>writeFileSync(predictionFile,JSON.stringify(ids),{mode:0o600})});
  const openAis=createOpenAis({fetchJson});
  async function collectShips(){
    if(dwell.snapshot().source==='baltic'){const data=await openAis();dwell.observe(data.ships);return {...dwell.snapshot(),provider:{...data,ships:undefined}};}
    const data=await transport();
    dwell.observe(data.tankers?.regions?.flatMap(region=>region.vessels ?? []) ?? []);
    return dwell.snapshot();
  }
  const poll=setInterval(()=>{
    if(dwell.snapshot().enabled)collectShips().catch(()=>{});
    whales.poll().catch(()=>{});social.poll().catch(()=>{});if(predictions.isActive())predictions().catch(()=>{});
  },60_000);poll.unref();
  const dist = realpathSync(join(root,'dist'));
  let ownOrigin = '';
  const fail = (res, status, text) => { if (!res.headersSent) res.writeHead(status, {'content-type':'text/plain; charset=utf-8','cache-control':'no-store'}); res.end(text); };
  const host = createServer(async (req,res) => {
    try {
      if (req.headers.host !== new URL(ownOrigin).host) return fail(res,403,'Invalid host');
      if (req.headers.origin && req.headers.origin !== ownOrigin) return fail(res,403,'Invalid origin');
      const url = new URL(req.url,ownOrigin);
      const claim = url.searchParams.get('_opentern_token');
      if (claim && sameToken(claim,token)) {
        url.searchParams.delete('_opentern_token');
        res.writeHead(303, {'location':url.pathname+url.search,'set-cookie':`opentern_world_monitor=${token}; HttpOnly; SameSite=Strict; Path=/`,'cache-control':'no-store','referrer-policy':'no-referrer'});
        return res.end();
      }
      const cookie = (req.headers.cookie ?? '').split(';').map(s=>s.trim()).find(s=>s.startsWith('opentern_world_monitor='))?.slice(23);
      if (!sameToken(cookie,token) && !sameToken(req.headers['x-opentern-world-monitor'],token)) return fail(res,403,'Open World Monitor from Opentern');
      res.setHeader('referrer-policy','no-referrer');
      res.setHeader('x-content-type-options','nosniff');
      if (url.pathname.startsWith('/opentern-api/')) {
        try {
          let data;
          if (url.pathname === '/opentern-api/transport' && req.method === 'GET') data = {...await transport(),aisStatus:ais.status()};
          else if (url.pathname === '/opentern-api/translate' && req.method === 'POST') data = await translate(await requestJson(req));
          else if (url.pathname === '/opentern-api/ais-key' && req.method === 'POST') { const {key}=await requestJson(req);if(key==='')ais.close();else ais.connect(key);transport.invalidate();data={status:ais.status()}; }
          else if (url.pathname === '/opentern-api/ships' && req.method === 'GET') data=dwell.snapshot().enabled?await collectShips():dwell.snapshot();
          else if (url.pathname === '/opentern-api/ships' && req.method === 'POST') {dwell.configure(await requestJson(req));data=dwell.snapshot();}
          else if (url.pathname === '/opentern-api/whales' && req.method === 'GET') {await whales.poll();data=whales.snapshot();}
          else if (url.pathname === '/opentern-api/whales' && req.method === 'POST') {whales.configure(await requestJson(req,65536));data=whales.snapshot();}
          else if (url.pathname === '/opentern-api/social' && req.method === 'GET') {await Promise.allSettled([social.poll(),social.pollNews()]);data=social.snapshot();}
          else if (url.pathname === '/opentern-api/social' && req.method === 'POST') {social.configure(await requestJson(req,65536));data=social.snapshot();}
          else if (url.pathname === '/opentern-api/polymarket' && req.method === 'GET') data=await predictions();
          else if (url.pathname === '/opentern-api/polymarket' && req.method === 'POST') data=predictions.configure(await requestJson(req));
          else return fail(res,405,'Method not allowed');
          res.writeHead(200,{'content-type':'application/json; charset=utf-8','cache-control':'no-store'});
          return res.end(JSON.stringify(data));
        } catch(error) { return fail(res,error.status || 502,error.status===429?'Provider quota or request limit reached':'Local data request failed'); }
      }
      if (url.pathname.startsWith('/api/')) {
        if (/^\/api\/(local-|selfhost-key|register-interest)/.test(url.pathname)) return fail(res,403,'Local administration is not exposed by this host');
        if (!['GET','HEAD','POST','OPTIONS'].includes(req.method)) return fail(res,405,'Method not allowed');
        const length = Number(req.headers['content-length'] || 0);
        if (!Number.isFinite(length) || length > 2*1024*1024 || req.headers['transfer-encoding']) return fail(res,413,'Request too large');
        const headers = {'x-worldmonitor-local-token':apiToken};
        for (const name of ['accept','content-type','content-length','authorization','x-worldmonitor-key']) if (req.headers[name]) headers[name]=req.headers[name];
        const browserCookies=(req.headers.cookie ?? '').split(';').map(s=>s.trim()).filter(s=>['wm-session=','__Host-wm-pro-key=','__Host-wm-widget-key='].some(prefix=>s.startsWith(prefix)));
        if(browserCookies.length) headers.cookie=browserCookies.join('; ');
        const proxy = httpRequest({hostname:'127.0.0.1',port:apiPort,path:url.pathname+url.search,method:req.method,headers,timeout:30000}, upstream=>{
          const out = {'cache-control':'no-store','referrer-policy':'no-referrer'};
          for (const name of ['content-type','content-length']) if(upstream.headers[name]) out[name]=upstream.headers[name];
          if(upstream.headers['set-cookie']) out['set-cookie']=upstream.headers['set-cookie'];
          res.writeHead(upstream.statusCode || 502,out);
          upstream.pipe(res);
        });
        proxy.on('timeout',()=>proxy.destroy(new Error('API timeout')));
        proxy.on('error',()=>fail(res,502,'World Monitor data service unavailable'));
        res.on('close',()=>proxy.destroy());
        req.pipe(proxy);
        return;
      }
      if (!['GET','HEAD'].includes(req.method)) return fail(res,405,'Method not allowed');
      if(url.pathname==='/opentern-panel-titles'){res.writeHead(200,{'content-type':'application/json; charset=utf-8','cache-control':'no-cache'});return res.end(req.method==='HEAD'?'':panelTitles);}
      if(url.pathname==='/wanto-global-language.mjs'){res.writeHead(200,{'content-type':'text/javascript; charset=utf-8','cache-control':'no-store'});return res.end(localeClient());}
      localeResponse(req,res,'world');
      const addons = {'/opentern-addon.mjs':'addon.mjs','/opentern-addon.css':'addon.css','/opentern-markets.mjs':'market-panels.mjs','/opentern-ships.mjs':'map-ships.mjs','/opentern-ui.mjs':'ui.mjs','/opentern-news-filter.mjs':'market-news.mjs','/opentern-panel-titles.mjs':'panel-titles.mjs','/opentern-read-state.mjs':'read-state.mjs'};
      if (addons[url.pathname]) {
        const file=join(dirname(fileURLToPath(import.meta.url)),addons[url.pathname]);
        res.writeHead(200,{'content-type':MIME[extname(file)],'cache-control':'no-cache'});
        return res.end(req.method==='HEAD'?'':readFileSync(file));
      }
      if (url.pathname === '/opentern-source') {
        const source = join(state,'worldmonitor-source.zip');
        if (!existsSync(source)) return fail(res,404,'Source archive not installed');
        res.writeHead(200,{'content-type':'application/zip','content-disposition':'attachment; filename="worldmonitor-source.zip"'});
        return req.method === 'HEAD' ? res.end() : await pipeline(createReadStream(source),res);
      }
      if (url.pathname === '/opentern-host-source') {
        res.writeHead(200,{'content-type':'text/plain; charset=utf-8'});
        return res.end(readFileSync(fileURLToPath(import.meta.url)));
      }
      const path = ['/','/dashboard'].includes(url.pathname) ? '/dashboard.html' : url.pathname;
      const file = safeFile(dist,path);
      if (!file) return fail(res,404,'Not found');
      if(extname(file)==='.html') {
        // Public bootstrap fetches intentionally omit cookies. Authenticate
        // same-origin fetches explicitly, never adding the token to remote
        // data providers, article links or redirects.
        const script=`(()=>{try{if(!sessionStorage.getItem('ot-finance-default-v1')){localStorage.setItem('worldmonitor-variant','finance');sessionStorage.setItem('ot-finance-default-v1','1');}const saved=localStorage.getItem('wm-locale-explicit');if(saved){const u=new URL(location.href);u.searchParams.delete('lang');history.replaceState(history.state,'',u);}}catch{}navigator.serviceWorker?.getRegistrations().then(rs=>rs.forEach(r=>r.unregister())).catch(()=>{});const original=window.fetch.bind(window),origin=location.origin,token=${JSON.stringify(token)};window.fetch=(input,init)=>{const url=new URL(input instanceof Request?input.url:String(input),location.href);if(url.origin!==origin)return original(input,init);const headers=new Headers(init?.headers ?? (input instanceof Request?input.headers:undefined));headers.set('x-opentern-world-monitor',token);return original(input,{...init,headers});};})();`;
        const html=readFileSync(file,'utf8').replaceAll('World Monitor','wantotrading').replace('<head>','<head><script nonce="wm-static-bootstrap">'+script+'</script><link rel="stylesheet" href="/opentern-addon.css"><script type="module" nonce="wm-static-bootstrap" src="/opentern-addon.mjs"></script>');
        res.writeHead(200,{'content-type':'text/html; charset=utf-8','cache-control':'no-store'});
        return res.end(req.method==='HEAD'?'':html);
      }
      res.writeHead(200,{'content-type':MIME[extname(file)] || 'application/octet-stream','content-length':statSync(file).size,'cache-control':path.startsWith('/assets/')?'public, max-age=31536000, immutable':'no-cache'});
      if(req.method === 'HEAD') return res.end();
      await pipeline(createReadStream(file),res);
    } catch { fail(res,500,'World Monitor local host error'); }
  });
  host.requestTimeout=35000;
  host.headersTimeout=10000;
  host.maxConnections=64;
  await new Promise((ok,no)=>{host.once('error',no);host.listen(port,bindHost,ok);});
  ownOrigin=`http://127.0.0.1:${host.address().port}`;
  let closed=false;
  const close=async()=>{if(closed)return;closed=true;clearInterval(poll);ais.close();whales.close();social.close();host.closeAllConnections();await new Promise(ok=>host.close(ok));await api.close();};
  if (parentInput) {
    const finish=()=>{close().finally(()=>process.exit(0));setTimeout(()=>process.exit(0),1500).unref();};
    parentInput.resume(); parentInput.once('end',finish); parentInput.once('data',finish);
  }
  return {url:ownOrigin,token,close};
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  console.log=(...args)=>console.error(...args);
  console.info=console.log;
  try {
    const config=JSON.parse(readFileSync(process.argv[2],'utf8'));
    const host=await startHost({root:config.root,state:dirname(process.argv[2]),port:config.port || 0});
    process.stdout.write(JSON.stringify({url:host.url,token:host.token})+'\n');
  } catch { process.stderr.write('World Monitor local startup failed\n'); process.exitCode=1; }
}
