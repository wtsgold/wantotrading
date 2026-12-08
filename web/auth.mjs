// SPDX-License-Identifier: AGPL-3.0-only
import {betterAuth} from 'better-auth';
import {mongodbAdapter} from 'better-auth/adapters/mongodb';
import {admin} from 'better-auth/plugins';
import {ObjectId} from 'mongodb';
export const userKey=id=>{if(typeof id!=='string'||!ObjectId.isValid(id))throw Error('Invalid user identity');return new ObjectId(id);};
export function createAuth({db,origin,secret,localOwner=false}){
 if(typeof secret!=='string'||secret.length<32)throw Error('A private auth secret of at least32 characters is required');
 return betterAuth({
  appName:'wantotrading',baseURL:origin,secret,database:mongodbAdapter(db),trustedOrigins:[origin],
  emailAndPassword:{enabled:true,minPasswordLength:12,maxPasswordLength:128,requireEmailVerification:false,revokeSessionsOnPasswordReset:true},
  session:{expiresIn:7*86400,updateAge:86400,cookieCache:{enabled:false}},
  account:{accountLinking:{enabled:false}},
  advanced:{cookiePrefix:'wantotrading-web',useSecureCookies:origin.startsWith('https:'),ipAddress:{ipAddressHeaders:['x-forwarded-for']}},
  rateLimit:{enabled:true,storage:'database',window:60,max:100,customRules:{'/sign-in/email':{window:60,max:8},'/sign-up/email':{window:3600,max:6}}},
  plugins:[admin({defaultRole:'user'})],logger:{disabled:true},
  databaseHooks:{user:{create:{after:async user=>{
   // Only a loopback-only development instance may bootstrap its first owner.
   // Public deployments assign an already registered owner using manage.mjs.
   if(!localOwner||await db.collection('user').countDocuments({role:'admin'}))return;
   try{await db.collection('web_meta').insertOne({_id:'owner',userId:user.id});}catch(e){if(e.code===11000)return;throw e;}
   await db.collection('user').updateOne({_id:userKey(user.id)},{$set:{role:'admin'}});
  }}}},
 });
}
