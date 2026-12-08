// SPDX-License-Identifier: AGPL-3.0-only
// Requests a graceful shutdown of this local instance, never kills processes.
import {readFileSync,writeFileSync,existsSync} from 'node:fs';import {resolve,join} from 'node:path';
const dir=process.argv[2];if(!dir){process.stderr.write('Usage: node web/stop-local.mjs <web-data-directory>\n');process.exit(2);}
const state=resolve(dir),control=join(state,'run-control.json');
if(readFileSync(join(state,'.wantotrading-web-state'),'utf8')!=='wantotrading-web-state-v1\n')throw Error('Not an owned web data directory');
if(!existsSync(control)){console.log('No running local instance recorded.');process.exit(0);}
const run=JSON.parse(readFileSync(control,'utf8'));if(!/^[a-f0-9]{32}$/.test(run.runId))throw Error('Invalid local control record');writeFileSync(join(state,'stop-request.json'),JSON.stringify({runId:run.runId}),{mode:0o600});
for(let i=0;i<200;i++){if(!existsSync(control)){console.log('Local web service and its database stopped normally.');process.exit(0);}await new Promise(ok=>setTimeout(ok,100));}
console.error('Shutdown requested; the owned instance has not finished closing yet.');process.exitCode=1;
