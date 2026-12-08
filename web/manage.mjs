// SPDX-License-Identifier: AGPL-3.0-only
// Deployment owner assignment is a server-local command, never a public API.
import {MongoClient} from 'mongodb';
import {readFileSync} from 'node:fs';
const args=process.argv.slice(2),file=args.indexOf('--config');let config={};
if(file>=0){config=JSON.parse(readFileSync(args[file+1],'utf8'));args.splice(file,2);}
const email=args[0]?.trim().toLowerCase();
if(!email||args.length!==1){process.stderr.write('Usage: node web/manage.mjs [--config private-runtime.json] owner-email\n');process.exit(2);}
const uri=config.mongoUri||process.env.MONGODB_URI||`mongodb://${encodeURIComponent(process.env.WANTO_MONGO_USER||'wantoweb')}:${encodeURIComponent(process.env.WANTO_MONGO_PASSWORD||'')}@${process.env.WANTO_MONGO_HOST||'mongo'}:27017/wantotrading_web?authSource=wantotrading_web`;
const client=new MongoClient(uri);try{
 await client.connect();const db=client.db(config.database||'wantotrading_web'),user=await db.collection('user').findOne({email});if(!user)throw Error('Register this account first');
 const owner=await db.collection('web_meta').findOne({_id:'owner'});if(owner&&owner.userId!==String(user._id))throw Error('An owner already exists; refusing to replace it');
 await db.collection('web_meta').updateOne({_id:'owner'},{$set:{userId:String(user._id)}},{upsert:true});await db.collection('user').updateOne({_id:user._id},{$set:{role:'admin'}});process.stdout.write('Registered account assigned as site owner.\n');
}catch{process.stderr.write('Owner assignment failed. Check the registered account and database configuration.\n');process.exitCode=1;}finally{await client.close();}
