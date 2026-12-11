// SPDX-License-Identifier: AGPL-3.0-only
// Local execution is an explicit trust grant, independent of administrator role.
export function localRuntimeUsers(value=[]){
 if(!Array.isArray(value)||value.length>128||value.some(id=>typeof id!=='string'||!/^[a-f0-9]{24}$/.test(id)))throw Error('Invalid local runtime account list');
 return [...new Set(value)];
}
export function runtimeAccess({user,image,publicDeployment=false,localUsers=[]}){
 if(!user||user.banned===true)return false;
 if(image)return true;
 return !publicDeployment&&(user.role==='admin'||localUsers.includes(String(user._id)));
}
