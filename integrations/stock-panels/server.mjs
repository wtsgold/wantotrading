// SPDX-License-Identifier: MIT
// Independent loopback applications. The public-market worker has no workspace access.
import {localeClient,localeResponse} from "../shared/locale.mjs";
import {createServer,request} from 'node:http';
import {createServer as portProbe} from 'node:net';
import {randomBytes,timingSafeEqual} from 'node:crypto';
import {readFileSync,writeFileSync,mkdirSync,existsSync,copyFileSync,lstatSync,symlinkSync,readdirSync} from 'node:fs';
import {join,dirname} from 'node:path';
import {createRequire} from 'node:module';
import {spawn} from 'node:child_process';
import {pathToFileURL} from 'node:url';
import {createMarketClient} from './market-client.mjs';
const equal=(a,b)=>typeof a==='string'&&/^[a-f0-9]{64}$/.test(a)&&timingSafeEqual(Buffer.from(a),Buffer.from(b));
const delay=ms=>new Promise(ok=>setTimeout(ok,ms));
async function freePort(){const s=portProbe();await new Promise(ok=>s.listen(0,'127.0.0.1',ok));const p=s.address().port;await new Promise(ok=>s.close(ok));return p;}
export function copyFrontendTree(source,target){
 // Node 24's native recursive cp aborts on some Windows Unicode asset paths.
 // Keep the public-to-private seed copy explicit and never follow source links.
 const stat=lstatSync(source);if(stat.isSymbolicLink())throw Error('Frontend seed cannot contain symbolic links');
 if(stat.isDirectory()){mkdirSync(target,{recursive:true});for(const name of readdirSync(source))copyFrontendTree(join(source,name),join(target,name));}
 else if(stat.isFile())copyFileSync(source,target);
}
export async function startHost(config,{parentInput=process.stdin,handlerFactory,diagnostic=()=>{}}={}){
 const {root,application,state}=config;mkdirSync(state,{recursive:true});process.chdir(root);
 if(application==='tick-stock-panel'&&config.identity&&!config.staticDir){
  const frontend=join(state,'frontend'),base=join(root,'frontend');mkdirSync(frontend,{recursive:true});
  for(const name of ['dist','public','src']){const source=join(base,name),target=join(frontend,name);if(!existsSync(source))continue;if(!existsSync(target))copyFrontendTree(source,target);else if(name==='src')for(const child of readdirSync(source)){if(!existsSync(join(target,child)))copyFrontendTree(join(source,child),join(target,child));}}
  for(const name of readdirSync(base))if(/\.(json|js|mjs|ts|html|css|yaml)$/.test(name)&&!existsSync(join(frontend,name)))copyFrontendTree(join(base,name),join(frontend,name));
  const modules=join(base,'node_modules'),alias=join(frontend,'node_modules');if(existsSync(modules)&&!existsSync(alias))symlinkSync(modules,alias,process.platform==='win32'?'junction':'dir');config.staticDir=join(frontend,'dist');
 }

 process.env.NEXT_TELEMETRY_DISABLED='1';process.env.PYTHONUTF8='1';
 const token=randomBytes(32).toString('hex'),cookieName='wanto_'+application.replaceAll('-','_');let app,child,dbClient,handle,localAccount;
 const market=createMarketClient(config.marketBinary||process.env.WANTO_MARKET_BINARY,join(state,'market-cache'));
 const host=createServer(async(req,res)=>{try{
  const deny=(status,text)=>{res.writeHead(status,{'content-type':'text/plain; charset=utf-8','cache-control':'no-store'});res.end(text);};
  if(req.headers.host!==new URL(origin).host||req.headers.origin&&req.headers.origin!==origin)return deny(403,'Invalid origin');
  const url=new URL(req.url,origin),claim=url.searchParams.get('_opentern_token');
  if(claim&&equal(claim,token)){
   url.searchParams.delete('_opentern_token');if(application==='tick-stock-panel'&&url.pathname==='/dashboard')url.pathname='/global-research';
   const cookies=[`${cookieName}=${token}; HttpOnly; SameSite=Strict; Path=/`];
   if(application==='openstock')cookies.push(`NEXT_LOCALE=${url.searchParams.get('lang')?.startsWith('zh')?'zh':'en'}; SameSite=Strict; Path=/`);
   if(application==='openstock'&&localAccount){
    const body={email:config.identity?.email||'desktop@wantotrading.local',password:localAccount.password,name:config.identity?.name||'wantotrading 本地用户'};
    const send=method=>fetch(origin+'/api/auth/'+method,{method:'POST',headers:{'content-type':'application/json',origin,cookie:`${cookieName}=${token}`},body:JSON.stringify(body),signal:AbortSignal.timeout(15000)});
    let login=await send('sign-in/email');if(!login.ok)login=await send('sign-up/email');
    if(login.ok)cookies.push(...login.headers.getSetCookie());
    // A user-changed account password falls back to the normal sign-in screen.
   }
   res.writeHead(303,{location:url.pathname+url.search,'set-cookie':cookies,'referrer-policy':'no-referrer','cache-control':'no-store'});return res.end();
  }
  const cookie=(req.headers.cookie||'').split(';').map(x=>x.trim()).find(x=>x.startsWith(cookieName+'='))?.slice(cookieName.length+1);
  if(!equal(cookie,token)&&!(url.pathname==='/wanto-market-data'&&equal(req.headers['x-wanto-market-token'],token)))return deny(403,'Open this page from wantotrading');
  if(url.pathname==='/wanto-market-data'){
   if(req.method!=='POST')return deny(405,'POST required');
   let body='';for await(const chunk of req){body+=chunk;if(body.length>65536)return deny(413,'Market request too large');}
   let query;try{query=JSON.parse(body);}catch{return deny(400,'Invalid JSON');}
   try{const data=await market.call(query);res.writeHead(200,{'content-type':'application/json; charset=utf-8','cache-control':'no-store'});return res.end(JSON.stringify(data));}
   catch(error){res.writeHead(503,{'content-type':'application/json; charset=utf-8','retry-after':'5'});return res.end(JSON.stringify({error:error.message}));}
  }
  res.setHeader('referrer-policy','no-referrer');res.setHeader('x-content-type-options','nosniff');
  if(url.pathname==='/wanto-license'){res.writeHead(200,{'content-type':'text/plain; charset=utf-8'});return res.end(readFileSync(join(root,'LICENSE')));}
  if(url.pathname==='/wanto-source'){res.writeHead(200,{'content-type':'application/zip','content-disposition':'attachment; filename="wantotrading-source.zip"'});return res.end(readFileSync(join(state,'source.zip')));}
  if(url.pathname==='/wanto-health'){res.writeHead(200,{'content-type':'application/json'});return res.end(JSON.stringify({application,local:true}));}
  if(application==='openstock'&&url.pathname==='/wanto-settings'){
   const fields=[['FINNHUB_API_KEY','Finnhub（公司资料、新闻、财务指标）'],['ADANOS_API_KEY','Adanos（社交情绪）'],['ALPHAI_API_KEY','AlphaI（新闻评分）']];
   if(req.method==='POST'){let body='';for await(const chunk of req){body+=chunk;if(body.length>16384)return deny(413,'输入过长');}const input=new URLSearchParams(body);for(const [key]of fields){const value=input.get(key)?.trim();if(value&&value.length<=4096)process.env[key]=value;if(input.get('clear_'+key)==='on')delete process.env[key];}}
   res.writeHead(200,{'content-type':'text/html; charset=utf-8','cache-control':'no-store'});
   return res.end('<!doctype html><html lang="zh"><meta charset="utf-8"><title>wantotrading · 数据源设置</title><body style="background:#101820;color:#e5edf3;font:15px system-ui;max-width:720px;margin:50px auto;padding:20px"><h1>wantotrading · 数据源</h1><p>可选密钥仅保留到本次程序退出。留空保留现有值；行情热力图无需这些密钥。</p><form method="post">'+fields.map(([key,label])=>'<label style="display:block;margin:24px 0">'+label+(process.env[key]?' · 已配置':' · 未配置')+'<input name="'+key+'" type="password" autocomplete="off" maxlength="4096" style="display:block;width:100%;padding:10px;margin-top:8px;background:#202b35;color:#fff;border:1px solid #46545f;border-radius:6px"><input type="checkbox" name="clear_'+key+'">清除本项</label>').join('')+'<button style="padding:10px 20px">应用</button></form><p>应用后返回页面刷新。数据源失败缓存最多保留一分钟。</p><a style="color:#92dac5" href="/dashboard">返回市场</a></body></html>');
  }
  if(url.pathname==='/wanto-global-language.mjs'){res.writeHead(200,{'content-type':'text/javascript; charset=utf-8','cache-control':'no-store'});return res.end(localeClient());}
  localeResponse(req,res,application==='openstock'?'markets':'research');
  await handle(req,res);
 }catch{if(!res.headersSent)res.writeHead(502,{'content-type':'text/plain; charset=utf-8'});res.end('本地数据服务暂时不可用，请稍后重试。');}});
 // Bind before initializing Next so auth callbacks use this exact local origin.
 await new Promise((ok,no)=>{host.once('error',no);host.listen(config.port||0,config.bindHost||'127.0.0.1',ok);});const origin='http://127.0.0.1:'+host.address().port;
 try{
 if(handlerFactory){handle=await handlerFactory();}
 else if(application==='tick-stock-panel'){
  const backendPort=await freePort();
  child=spawn(config.python,[join(dirname(config.server),'tick-runner.py'),root,join(state,'data'),String(backendPort)],{windowsHide:true,stdio:['pipe','ignore','pipe'],env:{...process.env,DATA_DIR:join(state,'data'),STATIC_DIR:config.staticDir||process.env.STATIC_DIR,POLARS_MAX_THREADS:'2',NUMBA_NUM_THREADS:'2',UVICORN_PORT:String(backendPort),WANTO_MARKET_ORIGIN:origin,WANTO_MARKET_TOKEN:token}});
  child.stderr.on('data',chunk=>diagnostic(chunk.toString('utf8')));let failed=false;child.on('error',()=>{failed=true;});
  let ready=false;for(let i=0;i<120;i++){if(failed||child.exitCode!==null)throw Error('Stock research backend could not start');try{const r=await fetch(`http://127.0.0.1:${backendPort}/health`,{signal:AbortSignal.timeout(500)});if(r.ok){ready=true;break;}}catch{}await delay(500);}if(!ready)throw Error('Stock research startup timed out');
  handle=(req,res)=>new Promise(resolve=>{const p=request({hostname:'127.0.0.1',port:backendPort,path:req.url,method:req.method,headers:req.headers},up=>{res.writeHead(up.statusCode,up.headers);up.pipe(res);up.once('end',resolve);});p.on('error',()=>{if(!res.headersSent)res.writeHead(502);res.end('研究数据服务暂时不可用');resolve();});req.pipe(p);res.once('close',()=>p.destroy());});
 }else if(application==='openstock'){
  const require=createRequire(join(root,'package.json')),{MongoClient}=require('mongodb');
  const privateFile=join(state,'local-secrets.json');let secrets;
  if(existsSync(privateFile))secrets=JSON.parse(readFileSync(privateFile,'utf8'));else secrets={dbPassword:randomBytes(32).toString('hex'),authSecret:randomBytes(32).toString('hex')};
  if(!secrets.password)secrets.password=randomBytes(32).toString('hex');writeFileSync(privateFile,JSON.stringify(secrets),{mode:0o600});localAccount=secrets;
  const dbPort=await freePort();mkdirSync(join(state,'database'),{recursive:true});
  child=spawn(config.mongo,['--bind_ip','127.0.0.1','--port',String(dbPort),'--dbpath',join(state,'database'),'--auth','--wiredTigerCacheSizeGB','0.25','--logpath',join(state,'database.log')],{windowsHide:true,stdio:['ignore','ignore','ignore']});let failed=false;child.on('error',()=>{failed=true;});
  let ready=false;const uri=`mongodb://wantotrading:${secrets.dbPassword}@127.0.0.1:${dbPort}/wantotrading?authSource=admin`;
  for(let i=0;i<80;i++){if(failed||child.exitCode!==null)throw Error('Local database could not start');try{
   if(!existsSync(join(state,'database-initialized'))){const bootstrap=new MongoClient(`mongodb://127.0.0.1:${dbPort}`,{serverSelectionTimeoutMS:500});try{await bootstrap.db('admin').command({createUser:'wantotrading',pwd:secrets.dbPassword,roles:['root']});writeFileSync(join(state,'database-initialized'),'1');}finally{await bootstrap.close();}}
   dbClient=new MongoClient(uri,{serverSelectionTimeoutMS:700});await dbClient.db('admin').command({ping:1});ready=true;break;
  }catch{await dbClient?.close();}await delay(300);}if(!ready)throw Error('Local database unavailable');
  process.env.MONGODB_URI=uri;process.env.BETTER_AUTH_SECRET=secrets.authSecret;process.env.BETTER_AUTH_URL=origin;process.env.NODE_ENV='production';
  // User-supplied provider keys are session-only; never copied into archives.
  // Production builds already contain the resolved Next configuration. Loading
  // next.config.ts again invokes developer-only SWC cache/materialization rules
  // and can fail on a recipient's isolated profile. Use the built configuration.
  const buildConfig=join(root,'.next/required-server-files.json');let conf;
  if(existsSync(buildConfig)){conf=JSON.parse(readFileSync(buildConfig,'utf8')).config;if(conf){conf.distDir='.next';conf.outputFileTracingRoot=root;if(conf.turbopack)conf.turbopack.root=root;process.env.__NEXT_PRIVATE_STANDALONE_CONFIG=JSON.stringify(conf);}}
  const next=require('next');app=next({dev:false,dir:root,hostname:'127.0.0.1',port:host.address().port,...(conf?{conf}:{})});await app.prepare();handle=app.getRequestHandler();
 }else throw Error('Unknown application');
 }catch(error){host.closeAllConnections();host.close();await market.close();await Promise.resolve(app?.close()).catch(()=>{});if(dbClient){try{await dbClient.db('admin').command({shutdown:1,force:false});}catch{}await dbClient.close();}child?.stdin?.end();if(child&&child.exitCode===null)child.kill();throw error;}
 let closing=false;const close=async()=>{if(closing)return;closing=true;host.closeAllConnections();await new Promise(ok=>host.close(ok));await market.close();await app?.close();if(application==='openstock'&&dbClient){try{await dbClient.db('admin').command({shutdown:1,force:false});}catch{}await dbClient.close();}else child?.stdin?.end();if(child&&child.exitCode===null)await Promise.race([new Promise(ok=>child.once('exit',ok)),delay(10000)]);if(child&&child.exitCode===null)child.kill();};
 if(parentInput){parentInput.resume();parentInput.once('end',()=>close().finally(()=>process.exit(0)));}
 return {url:origin,token,close};
}
if(process.argv[1]&&pathToFileURL(process.argv[1]).href===import.meta.url){const emit=process.stdout.write.bind(process.stdout);process.stdout.write=process.stderr.write.bind(process.stderr);try{const config=JSON.parse(readFileSync(process.argv[2],'utf8'));const host=await startHost(config,{diagnostic:message=>process.stderr.write(message)});emit(JSON.stringify({url:host.url,token:host.token})+'\n');}catch{process.stderr.write('wantotrading stock panel startup failed\n');process.exitCode=1;}}
