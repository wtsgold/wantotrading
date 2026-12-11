// SPDX-License-Identifier: AGPL-3.0-only
// Run on the preview host; this capability is never writable through HTTP.
import {readFileSync,writeFileSync,renameSync,existsSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {MongoClient,ObjectId} from 'mongodb';
import {localRuntimeUsers} from './runtime-access.mjs';
const [directory,action,id,...extra]=process.argv.slice(2);
if(!directory||!['grant','revoke'].includes(action)||!/^[a-f0-9]{24}$/.test(id||'')||extra.length){process.stderr.write('Usage: node web/local-access.mjs <local-preview-data> grant|revoke <registered-user-id>\n');process.exit(2);}
let client;
try{
 const state=resolve(directory);
 if(readFileSync(join(state,'.wantotrading-web-state'),'utf8')!=='wantotrading-web-state-v1\n')throw Error();
 const config=JSON.parse(readFileSync(join(state,'runtime-private.json'),'utf8'));
 if(config.host!=='127.0.0.1'||!config.localFirstOwner||config.publicUrl)throw Error();
 client=new MongoClient(config.mongoUri);await client.connect();
 const user=await client.db(config.database).collection('user').findOne({_id:new ObjectId(id)});
 if(!user||action==='grant'&&user.banned)throw Error();
 const file=join(state,'local-runtime-users.json'),current=localRuntimeUsers(existsSync(file)?JSON.parse(readFileSync(file,'utf8')):[]);
 const next=localRuntimeUsers(action==='grant'?[...new Set([...current,id])]:current.filter(value=>value!==id));
 writeFileSync(file+'.tmp',JSON.stringify(next,null,2)+'\n',{mode:0o600});renameSync(file+'.tmp',file);
 process.stdout.write('Local runtime access updated. Restart the local preview to apply; account role is unchanged.\n');
}catch{process.stderr.write('Local runtime access was not changed. Check the local preview directory and registered account ID.\n');process.exitCode=1;}finally{await client?.close();}
