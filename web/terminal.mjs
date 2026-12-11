// SPDX-License-Identifier: AGPL-3.0-only
import {runtimeAccess} from './runtime-access.mjs';
import {nativeState} from "./native-state.mjs";
import {nativeSync} from './sync.mjs';
import {ObjectId} from "mongodb";
import {runtimeNetwork} from "./runtime-network.mjs";
import {spawn,execFile} from 'node:child_process';import {promisify} from 'node:util';const runFile=promisify(execFile);
import {randomBytes,createHash,createHmac} from 'node:crypto';
import {mkdirSync,writeFileSync,existsSync,readdirSync,readFileSync,realpathSync,statSync,lstatSync,rmSync} from 'node:fs';
import {join,resolve,relative,isAbsolute} from 'node:path';
import {fail} from './model.mjs';
const within=(root,path)=>{const rel=relative(realpathSync(root),realpathSync(path));return !rel.startsWith('..')&&!isAbsolute(rel);};
const ensureDir=(root,path)=>{const rel=relative(root,path);if(rel.startsWith('..')||isAbsolute(rel))throw fail(400,'目录无效');let current=root;for(const part of rel.split(/[\\/]/).filter(Boolean)){current=join(current,part);if(existsSync(current)){if(lstatSync(current).isSymbolicLink()||!statSync(current).isDirectory())throw fail(400,'目录无效');}else mkdirSync(current,{mode:0o700});}};
const digest=s=>createHash('sha256').update(s).digest('hex');
export function createTerminals({db,state,binary,containerImage,publicDeployment=false,localUsers=[],maxInstances=6,secret,pythonBinary,diagnostic=()=>{},sync,guest=false}){
 const allowedRuntime=user=>runtimeAccess({user,image:containerImage,publicDeployment,localUsers});
 const sessions=new Map(),starting=new Map();let closed=false;
 const owned=userId=>join(state,'users',digest(userId),'terminal');
 async function stop(userId){const row=sessions.get(userId);if(!row)return;sessions.delete(userId);row.child.stdin.end();await Promise.race([new Promise(ok=>row.child.once('exit',ok)),new Promise(ok=>setTimeout(ok,8000))]);if(row.child.exitCode===null){if(row.container)await runFile('docker',['stop','--time','10',row.container],{windowsHide:true}).catch(()=>{});row.child.kill();}}
 async function start(userId){
  if(!guest&&!allowedRuntime(await db.collection('user').findOne({_id:new ObjectId(userId)})))throw fail(403,'此账号尚未获准运行工作台');
  const existing=sessions.get(userId);if(existing){existing.detached=false;existing.fullTextures=true;existing.last=Date.now();return existing;}
  if(starting.has(userId))return starting.get(userId);
  const pending=(async()=>{
   await stop(userId);if(sessions.size>=maxInstances)throw fail(503,'完整工作台容量已满，请稍后再试');if(closed)throw fail(503,'服务正在关闭');
   const dir=owned(userId),fresh=!existsSync(join(dir,'opentern.db')),scripts=join(dir,'scripts');mkdirSync(dir,{recursive:true,mode:0o700});if(existsSync(scripts)&&!within(dir,scripts))throw fail(400,'指标文件夹路径无效');mkdirSync(scripts,{recursive:true,mode:0o700});
   for(const script of await db.collection('web_scripts').find({userId}).toArray()){const path=resolve(scripts,script.path),rel=relative(scripts,path);if(rel.startsWith('..')||isAbsolute(rel))continue;ensureDir(dir,resolve(path,'..'));if(!within(dir,resolve(path,'..'))||existsSync(path)&&(!within(dir,path)||lstatSync(path).isSymbolicLink()))throw fail(400,'指标文件路径无效');if(existsSync(path)&&statSync(path).mtimeMs>=new Date(script.updatedAt).getTime())continue;writeFileSync(path,script.source,{mode:0o600});}
   const prefs=await db.collection('web_preferences').findOne({_id:userId});const timezone=prefs?.data?.timezone||'UTC';const accountKey=createHmac('sha256',secret).update('native-workspace:'+userId).digest('hex');const env={WANTO_BROWSER_LANG:prefs?.data?.language,WANTO_BROWSER_GUEST:guest?'1':undefined,WANTO_SECRET_KEY:accountKey,OPENTERN_PYTHON:pythonBinary,CODEX_HOME:join(dir,'codex-home'),CLAUDE_CONFIG_DIR:join(dir,'claude-home'),WANTO_BROWSER_TZ:timezone,PATH:process.env.PATH,SYSTEMROOT:process.env.SYSTEMROOT,TEMP:process.env.TEMP,TMP:process.env.TMP,HOME:dir,USERPROFILE:dir,APPDATA:join(dir,'appdata'),LOCALAPPDATA:join(dir,'localappdata'),XDG_CONFIG_HOME:join(dir,'config'),XDG_DATA_HOME:join(dir,'share'),XDG_CACHE_HOME:join(dir,'cache'),WANTO_BROWSER_WORKER:'1',OPENTERN_HEADLESS:'1',RAYON_NUM_THREADS:'2'};
   let child,container;
   if(containerImage){
    if(!/^[a-z0-9][a-z0-9./:_@-]{1,200}$/i.test(containerImage))throw fail(503,'隔离工作台镜像无效');
    const network=await runtimeNetwork();container='wanto-'+digest(userId).slice(0,16)+'-'+randomBytes(4).toString('hex');child=spawn('docker',['run','--rm','--init','-i','--network',network,'--dns','1.1.1.1','--dns','8.8.8.8','--name',container,'--env','WANTO_SECRET_KEY','--env','WANTO_BROWSER_GUEST='+(guest?'1':'0'),'--env','WANTO_BROWSER_TZ='+timezone,'--memory=1536m','--cpus=2','--pids-limit=128','--cap-drop=ALL','--security-opt=no-new-privileges','--read-only','--tmpfs','/tmp:rw,noexec,nosuid,size=256m','--mount','type=bind,source='+dir+',target=/data',containerImage,'--browser-worker','/data'],{windowsHide:true,stdio:['pipe','pipe','pipe'],env:{PATH:process.env.PATH,SYSTEMROOT:process.env.SYSTEMROOT,WANTO_SECRET_KEY:accountKey}});
   }else{
    if(publicDeployment)throw fail(503,'公开部署须配置隔离工作台镜像');if(!binary||!existsSync(binary))throw fail(503,'完整交易工作台引擎尚未安装');
    child=spawn(binary,['--browser-worker',dir],{windowsHide:true,stdio:['pipe','pipe','pipe'],env});
   }
   child.stdout.setEncoding('utf8');child.stderr.on('data',chunk=>diagnostic(chunk.toString('utf8')));child.stdin.on('error',()=>{});
  const row={child,container,id:randomBytes(24).toString('hex'),last:Date.now(),buffer:'',bufferBytes:0,pending:null,frames:0,width:1400,height:900,detached:false,fullTextures:false,controls:[],sequence:Promise.resolve(),native:await nativeState(db,userId),downloads:new Map(),pickers:new Set(),pickerResults:new Map()};sessions.set(userId,row);
   child.on('error',()=>{row.pending?.reject(fail(503,'工作台引擎无法启动'));row.pending=null;});
   child.stdout.on('data',chunk=>{row.buffer+=chunk;row.bufferBytes+=Buffer.byteLength(chunk,'utf8');if(row.bufferBytes>48*1024*1024){row.pending?.reject(fail(503,'界面输出过大'));row.pending=null;child.kill();return;}let nl;while((nl=row.buffer.indexOf('\n'))>=0){const line=row.buffer.slice(0,nl);row.buffer=row.buffer.slice(nl+1);row.bufferBytes=Buffer.byteLength(row.buffer,'utf8');const pending=row.pending;row.pending=null;try{pending?.resolve(JSON.parse(line));}catch{pending?.reject(fail(503,'界面输出无效'));}}});
   child.on('exit',()=>{if(container)runFile('docker',['rm','--force',container],{windowsHide:true}).catch(()=>{});if(sessions.get(userId)===row)sessions.delete(userId);row.pending?.reject(fail(503,'工作台已关闭，请重新打开'));row.pending=null;});
   if(sync)row.sync=await nativeSync({sync,db,userId,fresh,diagnostic});
   return row;
  })().finally(()=>starting.delete(userId));starting.set(userId,pending);return pending;
 }
 async function frame(userId,row,input){
  const work=row.sequence.catch(()=>{}).then(async()=>{
   if(closed||sessions.get(userId)!==row)throw fail(503,'工作台已关闭');
   input.nativeCursor=row.native.cursor;input.nativeAcks=row.native.acknowledgements();input.readEvents=await row.native.reads();input.alertControls=row.controls.splice(0,100);
   row.sync?.prepare(input);
   const result=await new Promise((resolve,reject)=>{const timeout=setTimeout(()=>{row.pending=null;reject(fail(503,'工作台计算超时，请重新打开'));stop(userId).catch(()=>{});},45000);row.pending={resolve:value=>{clearTimeout(timeout);resolve(value);},reject:e=>{clearTimeout(timeout);reject(e);}};row.child.stdin.write(JSON.stringify(input)+'\n');});
   await row.sync?.consume(result);await row.native.consume(result);if(row.fullTextures){result.textures=row.native.fullTextures();row.fullTextures=false;}return result;
  });row.sequence=work;return work;
 }
 let ticking=false;
 const timer=setInterval(async()=>{if(ticking||closed)return;ticking=true;try{
  for(const[user,row]of sessions){
   if(closed)break;
   if(Date.now()>(row.retryAt||0)&&Date.now()-row.last>1500&&row.native.active&&!row.pending){
    const allowed=await db.collection('user').findOne({_id:new ObjectId(user),banned:{$ne:true}});if(!allowedRuntime(allowed)){await stop(user);continue;}
    try{await frame(user,row,{width:row.width,height:row.height,events:[]});}catch(error){if(String(error.name).startsWith('Mongo'))row.retryAt=Date.now()+5000;else await stop(user);}
   }else if(Date.now()-row.last>120000&&!row.native.active)await stop(user);
  }
 }catch{}finally{ticking=false;}},1000);timer.unref();
 // Resume only already-enabled native background alerts, never create or rearm.
 const resume=db.collection('web_native_workspaces').find({active:true}).limit(maxInstances).toArray().then(async rows=>{for(const row of rows){if(closed)break;const user=await db.collection('user').findOne({_id:new ObjectId(row._id),banned:{$ne:true}});if(!allowedRuntime(user))continue;try{const runtime=await start(row._id);runtime.detached=true;runtime.last=0;await frame(row._id,runtime,{width:1400,height:900,events:[]});}catch{}}}).catch(()=>{});
 return {
  async handle({userId,user,path,method,body,json,file}){
   if(!path.startsWith('/api/terminal/'))return false;
   if(!guest&&!allowedRuntime(user))throw fail(403,'此账号尚未获准在本机运行工作台，请由本机所有者开通测试权限');
   if(guest&&!['/api/terminal/open','/api/terminal/frame','/api/terminal/close'].includes(path))throw fail(401,'登录后才能保存、上传或下载个人文件');
   if(path==='/api/terminal/open'&&method==='POST'){if(guest){const input=await body();const timezone=typeof input.timezone==='string'&&input.timezone.length<80?input.timezone:'UTC';try{new Intl.DateTimeFormat('en',{timeZone:timezone});}catch{throw fail(400,'时区无效');}await db.collection('web_preferences').updateOne({_id:userId},{$set:{data:{timezone,language:["en","zh-Hans"].includes(input.language)?input.language:"zh-Hans"}}},{upsert:true});}const row=await start(userId);return json(200,{id:row.id,isolated:!!containerImage,guest});}
   if(path==='/api/terminal/close'&&method==='POST'){const q=await body();const row=sessions.get(userId);if(row?.id===q.id){row.detached=true;row.last=0;if(!row.native.active)await stop(userId);}return json(200,{ok:true});}
   const download=path.match(/^\/api\/terminal\/download\/([a-f0-9]{48})\/([a-f0-9]{32})$/);if(download&&method==='GET'){const row=sessions.get(userId),target=row?.downloads.get(download[2]);if(!row||row.id!==download[1]||!target)throw fail(404,'下载文件已失效');return file(target);}
   if(path==='/api/terminal/upload'&&method==='POST'){
    const q=await body(),row=sessions.get(userId);if(!row||row.id!==q.id||!row.pickers.has(q.picker))throw fail(409,'文件选择已失效');
    if(!Array.isArray(q.files)||q.files.length>200||q.files.some(f=>typeof f.path!=='string'||f.path.length>180||f.path.startsWith('/')||f.path.includes('\\')||f.path.split('/').some(p=>!p||p==='.'||p==='..'||/[\x00-\x1f:]/.test(p))||typeof f.data!=='string'||f.data.length>12*1024*1024))throw fail(400,'上传文件无效');
    const nonce=randomBytes(12).toString('hex'),folder=containerImage?join(state,'staging',nonce):join(owned(userId),'uploads',nonce);if(!containerImage){const parent=resolve(folder,'..');if(existsSync(parent)&&!within(owned(userId),parent))throw fail(400,'上传目录无效');}mkdirSync(folder,{recursive:true,mode:0o700});const paths=[];let total=0;
    for(const f of q.files){const data=Buffer.from(f.data,'base64');total+=data.length;if(total>16*1024*1024)throw fail(400,'单次最多上传16MB');const file=join(folder,f.path);mkdirSync(resolve(file,'..'),{recursive:true});writeFileSync(file,data,{mode:0o600});paths.push(file);}
    if(containerImage){await runFile('docker',['exec',row.container,'mkdir','-p','/data/uploads/'+nonce],{windowsHide:true});await runFile('docker',['cp',folder+'/.',row.container+':/data/uploads/'+nonce],{windowsHide:true,timeout:30000});row.pickerResults.set(q.picker,q.folder?['/data/uploads/'+nonce]:q.files.map(f=>'/data/uploads/'+nonce+'/'+f.path));}else row.pickerResults.set(q.picker,q.folder?[folder]:paths);return json(200,{ok:true});
   }
   if(path==='/api/terminal/frame'&&method==='POST'){
    const q=await body();const row=sessions.get(userId);if(!row||row.id!==q.id)throw fail(409,'此完整工作台已在其他窗口打开，请重新进入');
    if(guest&&(q.navigate&&!['home'].includes(q.navigate)||q.railAction&&!['home','theme','language','lang:en','lang:zh-Hans','account','Watchlist','ObjectTree'].includes(q.railAction)))throw fail(401,'请登录后使用此功能');
    if(!Number.isFinite(q.width)||q.width<640||q.width>2560||!Number.isFinite(q.height)||q.height<480||q.height>1600||!Array.isArray(q.events)||q.events.length>256||JSON.stringify(q.events).length>524288||q.screenshot&&(typeof q.screenshot!=='string'||q.screenshot.length>12*1024*1024))throw fail(400,'界面输入无效');
    if(row.frames&&Date.now()-row.last<40)throw fail(429,'界面请求过于频繁');row.last=Date.now();row.frames++;row.width=q.width;row.height=q.height;
    if(q.navigate!==undefined&&!['home','world','intel','research','markets','agent','alerts','scanner','scripts'].includes(q.navigate))throw fail(400,'导航目标无效');
    if(q.railAction!==undefined&&!['home','theme','shortcuts','account','language','lang:en','lang:zh-Hans','Watchlist','Alerts','ObjectTree','Hotlists','Dom','Calendar','News','Notifications','Claude','MarketScan','WorldMonitor','Osiris','TickStock','OpenStock'].includes(q.railAction))throw fail(400,'导航目标无效');
    const input={width:q.width,height:q.height,events:q.events,screenshot:q.screenshot,navigate:q.navigate,railAction:q.railAction};const chosen=row.pickerResults.entries().next().value;if(chosen){row.pickerResults.delete(chosen[0]);row.pickers.delete(chosen[0]);input.picker={id:chosen[0],paths:chosen[1]};}
    const result=await frame(userId,row,input);
    for(const command of result.commands||[]){if(command.type==='picker')row.pickers.add(command.id);if(command.type==='download'){
     if(containerImage){const path=command.path;delete command.path;if(typeof path==='string'&&path.startsWith('/data/')&&!path.includes('\0')&&!path.split('/').includes('..')){const name=randomBytes(16).toString('hex');row.downloads.set(name,{container:row.container,path,name:path.split('/').at(-1)});command.url='/api/terminal/download/'+row.id+'/'+name;command.name=path.split('/').at(-1);}continue;}
     const file=command.path;delete command.path;
     if(typeof file==='string'&&existsSync(file)){const real=realpathSync(file),rel=relative(owned(userId),real);if(!rel.startsWith('..')&&!isAbsolute(rel)&&statSync(real).isFile()&&statSync(real).size<=64*1024*1024){const name=randomBytes(16).toString('hex');row.downloads.set(name,real);command.url='/api/terminal/download/'+row.id+'/'+name;command.name=rel.split(/[\\/]/).at(-1);}}
    }}return json(200,result);
   }
   if(path==='/api/terminal/files'&&method==='GET'){
    if(containerImage){const row=sessions.get(userId);if(!row)throw fail(409,'请先打开完整工作台');const script="import pathlib,json\nr=pathlib.Path('/data/scripts');files=[];total=0\nfor p in r.rglob('*'):\n if len(files)>=200 or total>8000000: break\n if p.is_file() and p.resolve().is_relative_to(r.resolve()) and p.suffix in ['.pine','.py','.lua','.luau','.js','.ts'] and p.stat().st_size<=262144:\n  s=p.read_text(encoding='utf-8');total+=len(s);files.append({'path':str(p.relative_to(r)),'source':s})\nprint(json.dumps({'files':files},ensure_ascii=False))";const {stdout}=await runFile('docker',['exec',row.container,'/usr/bin/python3','-I','-c',script],{windowsHide:true,timeout:15000,maxBuffer:12*1024*1024,encoding:'utf8'});return json(200,JSON.parse(stdout));}
    const dir=join(owned(userId),'scripts'),files=[];
    function walk(folder,depth=0){if(depth>6||files.length>200||!existsSync(folder))return;for(const name of readdirSync(folder)){const path=join(folder,name),real=realpathSync(path),rel=relative(dir,real);if(rel.startsWith('..')||isAbsolute(rel))continue;const stat=statSync(real);if(stat.isDirectory())walk(path,depth+1);else if(stat.size<=262144&&/\.(pine|py|lua|luau|js|ts)$/.test(name))files.push({path:relative(dir,path).replaceAll('\\','/'),source:readFileSync(real,'utf8')});}}
    walk(dir);return json(200,{files});
   }
   return false;
  },
  async nativeAlerts(userId){return (await db.collection('web_native_workspaces').findOne({_id:userId}))?.alerts||[];},
  async snapshot(userId){const row=await start(userId);const result=await frame(userId,row,{width:row.width,height:row.height,events:[],syncExport:true});return result.syncSnapshot;},
  async release(userId){await stop(userId);if(guest){const root=join(state,'users'),dir=join(root,digest(userId));if(existsSync(dir)&&!lstatSync(dir).isSymbolicLink()&&within(root,dir))try{rmSync(dir,{recursive:true,force:true,maxRetries:3,retryDelay:100});}catch{}}},
  async pruneGuests(ids){if(!guest)return;const keep=new Set(ids.map(digest)),root=join(state,'users');for(const id of sessions.keys())if(!keep.has(digest(id)))await stop(id);if(!existsSync(root))return;for(const name of readdirSync(root)){if(!/^[a-f0-9]{64}$/.test(name)||keep.has(name))continue;const dir=join(root,name);if(!lstatSync(dir).isSymbolicLink()&&statSync(dir).isDirectory()&&within(root,dir)&&Date.now()-statSync(dir).mtimeMs>12*3600000)try{rmSync(dir,{recursive:true,force:true,maxRetries:3,retryDelay:100});}catch{}}},
  async wake(userId){const user=await db.collection('user').findOne({_id:new ObjectId(userId),banned:{$ne:true}});if(!allowedRuntime(user))return;const row=await start(userId);row.last=0;await frame(userId,row,{width:row.width,height:row.height,events:[]});},
  async control(userId,id,change){const account=await db.collection('user').findOne({_id:new ObjectId(userId),banned:{$ne:true}});if(!allowedRuntime(account))throw fail(403,'此账号尚未获准在本机运行工作台，请由本机所有者开通测试权限');if(!Number.isSafeInteger(id)||id<=0)throw fail(400,'警报标识无效');const row=await start(userId);row.controls.push({id,...change});if(!row.pending){await frame(userId,row,{width:row.width,height:row.height,events:[]});}return {ok:true};},
  async close(){closed=true;clearInterval(timer);await resume;await Promise.allSettled([...starting.values()]);await Promise.allSettled([...sessions.keys()].map(stop));},
 };
}
