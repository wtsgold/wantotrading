// SPDX-License-Identifier: AGPL-3.0-only
// Local web preview owns an independent Mongo process and independent data.
import {spawn} from 'node:child_process';
import {createServer} from 'node:net';
import {randomBytes} from 'node:crypto';
import {mkdirSync,readFileSync,writeFileSync,existsSync,readdirSync,unlinkSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {MongoClient} from 'mongodb';
import {startWeb} from './server.mjs';
import {localRuntimeUsers} from './runtime-access.mjs';
const pause=ms=>new Promise(ok=>setTimeout(ok,ms));
export async function startLocal({dataDir,mongoBinary,worker,port=8787,sourceCommit,analysisBinary,terminalBinary,pythonBinary},{webOptions={}}={}){
 const state=resolve(dataDir);if(!existsSync(mongoBinary)||!existsSync(worker))throw Error('Provide existing MongoDB and market worker executables');
 const marker=join(state,'.wantotrading-web-state');
 if(existsSync(state)&&!existsSync(marker)&&readdirSync(state).length)throw Error('Use an empty, independent web data directory; existing files were preserved');
 mkdirSync(state,{recursive:true,mode:0o700});if(!existsSync(marker))writeFileSync(marker,'wantotrading-web-state-v1\n',{flag:'wx',mode:0o600});
 if(readFileSync(marker,'utf8')!=='wantotrading-web-state-v1\n')throw Error('Unrecognized web data directory');
 mkdirSync(join(state,'database'),{recursive:true});const secretPath=join(state,'local-secrets.json');
 const secrets=existsSync(secretPath)?JSON.parse(readFileSync(secretPath,'utf8')):{rootPassword:randomBytes(32).toString('hex'),appPassword:randomBytes(32).toString('hex'),authSecret:randomBytes(48).toString('hex')};
 writeFileSync(secretPath,JSON.stringify(secrets),{mode:0o600});
 const probe=createServer();await new Promise(ok=>probe.listen(0,'127.0.0.1',ok));const dbPort=probe.address().port;await new Promise(ok=>probe.close(ok));
 const child=spawn(mongoBinary,['--bind_ip','127.0.0.1','--port',String(dbPort),'--dbpath',join(state,'database'),'--auth','--wiredTigerCacheSizeGB','0.25','--logpath',join(state,'database.log')],{windowsHide:true,stdio:['ignore','ignore','ignore']});let startError=false;child.on('error',()=>startError=true);
 const rootUri=`mongodb://webroot:${secrets.rootPassword}@127.0.0.1:${dbPort}/admin?authSource=admin`;
 const appUri=`mongodb://wantoweb:${secrets.appPassword}@127.0.0.1:${dbPort}/wantotrading_web?authSource=wantotrading_web`;
 let root,web;
 try{
  let ready=false;for(let i=0;i<100;i++){
   if(startError||child.exitCode!==null)throw Error('Independent web database could not start');
   try{
    root=new MongoClient(rootUri,{serverSelectionTimeoutMS:500});
    try{await root.connect();}catch(error){await root.close();if(existsSync(join(state,'database-initialized')))throw error;const init=new MongoClient(`mongodb://127.0.0.1:${dbPort}`,{serverSelectionTimeoutMS:500});try{await init.db('admin').command({createUser:'webroot',pwd:secrets.rootPassword,roles:['root']});}finally{await init.close();}root=new MongoClient(rootUri,{serverSelectionTimeoutMS:500});await root.connect();}
    if(!existsSync(join(state,'database-initialized'))){const users=await root.db('wantotrading_web').command({usersInfo:'wantoweb'});if(!users.users.length)await root.db('wantotrading_web').command({createUser:'wantoweb',pwd:secrets.appPassword,roles:[{role:'readWrite',db:'wantotrading_web'}]});writeFileSync(join(state,'database-initialized'),'1');}
    ready=true;break;
   }catch{await root?.close();root=null;await pause(250);}
  }
  if(!ready)throw Error('Independent web database startup timed out');
  const localUsers=join(state,'local-runtime-users.json');
  const config={localRuntimeUsers:localRuntimeUsers(existsSync(localUsers)?JSON.parse(readFileSync(localUsers,'utf8')):[]),host:'127.0.0.1',port,mongoUri:appUri,database:'wantotrading_web',worker:resolve(worker),dataDir:state,authSecret:secrets.authSecret,localFirstOwner:true,sourceCommit,mongoBinary,analysisBinary,terminalBinary,pythonBinary,workspaces:existsSync(join(state,'workspaces.json'))?JSON.parse(readFileSync(join(state,'workspaces.json'),'utf8')):{}};
  writeFileSync(join(state,'runtime-private.json'),JSON.stringify(config),{mode:0o600});
  web=await startWeb(config,webOptions);let stopping=false;
  return {...web,async close(){if(stopping)return;stopping=true;await web.close();try{await root.db('admin').command({shutdown:1,force:false});}catch{}await root.close();if(child.exitCode===null)await Promise.race([new Promise(ok=>child.once('exit',ok)),pause(10000)]);if(child.exitCode===null)child.kill();}};
 }catch(error){await web?.close();try{await root?.db('admin').command({shutdown:1,force:false});}catch{}await root?.close();if(child.exitCode===null)child.kill();throw error;}
}
if(process.argv[1]&&pathToFileURL(resolve(process.argv[1])).href===import.meta.url){
 const args=process.argv.slice(2),get=key=>{const i=args.indexOf(key);return i<0?undefined:args[i+1];};
 const options={dataDir:get('--data-dir'),mongoBinary:get('--mongo'),worker:get('--worker'),port:Number(get('--port')||8787),sourceCommit:get('--source-commit'),analysisBinary:get('--analysis'),terminalBinary:get('--terminal'),pythonBinary:get('--python')};
 if(!options.dataDir||!options.mongoBinary||!options.worker){process.stderr.write('Use --data-dir <independent-directory> --mongo <executable> --worker <executable> [--port 8787]\n');process.exit(2);}
 try{
  const web=await startLocal(options),runId=randomBytes(16).toString('hex'),control=join(resolve(options.dataDir),'run-control.json'),stopFile=join(resolve(options.dataDir),'stop-request.json');let stopping=false;
  writeFileSync(control,JSON.stringify({pid:process.pid,runId,url:web.url}),{mode:0o600});
  const stop=async()=>{if(stopping)return;stopping=true;clearInterval(timer);await web.close();for(const file of[control,stopFile])try{if(JSON.parse(readFileSync(file,'utf8')).runId===runId)unlinkSync(file);}catch{}process.exit(0);};
  const timer=setInterval(()=>{try{if(JSON.parse(readFileSync(stopFile,'utf8')).runId===runId)stop();}catch{}},500);timer.unref();
  process.stdout.write('wantotrading Web: '+web.url+'\n本机首个注册账号成为站点管理员。\n');for(const signal of ['SIGINT','SIGTERM'])process.once(signal,stop);if(args.includes('--parent-stdio')){process.stdin.resume();process.stdin.once('end',stop);}
 }
 catch{process.stderr.write('Local web startup failed. Check paths and the private runtime log.\n');process.exitCode=1;}
}
