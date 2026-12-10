// SPDX-License-Identifier: AGPL-3.0-only
// Export reviewed source plus public, already built module files. No user state,
// environment files, local databases or host-installed dependencies are copied.
import {execFileSync} from 'node:child_process';
import {existsSync,mkdirSync,readdirSync,copyFileSync,statSync,lstatSync,readFileSync,writeFileSync} from 'node:fs';
import {resolve,join,dirname} from 'node:path';import {fileURLToPath} from 'node:url';
const args=process.argv.slice(2),get=k=>{const i=args.indexOf(k);return i<0?undefined:args[i+1];};
const output=get('--output'),source=get('--source'),archive=get('--archive'),application=get('--application');
if(!output||source&&(!archive||!['world-monitor','osiris','tick-stock-panel','openstock'].includes(application)))throw Error('Use --output <empty-context> [--application <module> --source <built-checkout> --archive <public-source-zip>]');
const repo=resolve(dirname(fileURLToPath(import.meta.url)),'..'),target=resolve(output);
if(existsSync(target)&&readdirSync(target).length)throw Error('Build context must be empty; existing files were preserved');
if(execFileSync('git',['status','--porcelain'],{cwd:repo,encoding:'utf8'}).trim())throw Error('Commit reviewed source before preparing a runtime context');
mkdirSync(target,{recursive:true});
const sourceTar=join(target,'source.tar');execFileSync('git',['archive','--format=tar','-o',sourceTar,'HEAD'],{cwd:repo});
// The tracked AGENTS.md symlink is a documentation alias. Windows tar cannot
// create it without symlink privileges; retain its text in the build context.
execFileSync('tar',['-xf',sourceTar,'-C',target,'--exclude=AGENTS.md']);copyFileSync(join(target,'CLAUDE.md'),join(target,'AGENTS.md'));
if(source){
 const root=resolve(source),tracked=execFileSync('git',['ls-files','-z'],{cwd:root,encoding:'utf8'}).split('\0').filter(Boolean),dest=join(target,'prepared-module');mkdirSync(dest);
 const safe=path=>!/(^|\/)(?:\.git|node_modules|\.venv|data|cache|logs|__pycache__)(\/|$)/.test(path)&&!/(^|\/)(?:\.env(?:\..*)?|local-secrets\.json|runtime(?:-private)?\.json)$|\.(?:db|sqlite|pem|key)(?:-|$)/i.test(path);
 const copied=new Set();function copy(path){if(!safe(path)||copied.has(path))return;const full=join(root,path);if(!existsSync(full)||lstatSync(full).isSymbolicLink())return;if(statSync(full).isDirectory()){for(const f of readdirSync(full))copy(path+'/'+f);return;}mkdirSync(dirname(join(dest,path)),{recursive:true});copyFileSync(full,join(dest,path));copied.add(path);}
 for(const path of tracked)copy(path);for(const path of application==='world-monitor'?['dist','api','server']:application==='tick-stock-panel'?['frontend/dist','frontend/src/custom/wantotrading','backend/app/plugins/wantotrading']:['.next','public'])copy(path);
 copyFileSync(resolve(archive),join(target,'prepared-source.zip'));
 const marker=application==='world-monitor'?'dist/dashboard.html':application==='tick-stock-panel'?'frontend/dist/index.html':'.next/BUILD_ID';if(!existsSync(join(dest,marker)))throw Error('Build the adapted module before exporting its runtime');
 writeFileSync(join(target,'MODULE.txt'),application+'\n');
}
writeFileSync(join(target,'SOURCE_COMMIT.txt'),execFileSync('git',['rev-parse','HEAD'],{cwd:repo,encoding:'utf8'}));
process.stdout.write('Prepared clean runtime context: '+target+'\n');
