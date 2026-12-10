// SPDX-License-Identifier: AGPL-3.0-only
// One independently configured process per user and integrated application.
import {readFileSync,existsSync,copyFileSync,mkdirSync,cpSync,symlinkSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {join} from 'node:path';
const config=JSON.parse(readFileSync(process.argv[2],'utf8'));
const emit=process.stdout.write.bind(process.stdout);
process.stdout.write=process.stderr.write.bind(process.stderr);
try {
 if(existsSync('/opt/wanto-source.zip'))copyFileSync('/opt/wanto-source.zip',config.state+'/'+(config.application==='world-monitor'?'worldmonitor-source.zip':'source.zip'));
 if(config.application==='tick-stock-panel'){
  const frontend=join(config.state,'frontend'),dist=join(frontend,'dist');mkdirSync(frontend,{recursive:true});if(!existsSync(dist))cpSync(join(config.root,'frontend/dist'),dist,{recursive:true});
  for(const ns of ['wantotrading','_template']){const src=join(config.root,'frontend/src/custom',ns),dest=join(frontend,'src/custom',ns);if(existsSync(src)&&!existsSync(dest)){mkdirSync(join(frontend,'src/custom'),{recursive:true});cpSync(src,dest,{recursive:true});}}
  const modules=join(config.root,'frontend/node_modules'),alias=join(frontend,'node_modules');if(existsSync(modules)&&!existsSync(alias))symlinkSync(modules,alias,process.platform==='win32'?'junction':'dir');config.staticDir=dist;
 }
 const {startHost}=await import(pathToFileURL(config.server));
 const app=config.application==='osiris'?await startHost({...config,parentInput:process.stdin}):config.application==='world-monitor'?await startHost({...config,parentInput:process.stdin}):await startHost(config);
 emit(JSON.stringify({url:app.url,token:app.token})+'\n');
} catch { process.stderr.write('Integrated workspace could not start\n');process.exitCode=1; }
