// SPDX-License-Identifier: AGPL-3.0-only
import {readFileSync} from 'node:fs';import {execFile} from 'node:child_process';import {promisify} from 'node:util';
const run=promisify(execFile);let checkedUntil=0;
export async function runtimeNetwork(){
 const name=process.env.WANTO_RUNTIME_NETWORK||'wantotrading-runtime';if(!/^[a-z0-9][a-z0-9_-]{1,63}$/i.test(name))throw Error('Invalid runtime network');
 const marker=process.env.WANTO_EGRESS_READY_FILE;
 if(!marker)throw Error('Isolated runtime networking is not configured');
 if(Date.now()>checkedUntil){const ready=JSON.parse(readFileSync(marker,'utf8'));const {stdout}=await run('docker',['network','inspect',name],{windowsHide:true,timeout:10000});const [network]=JSON.parse(stdout);
  if(ready.networkId!==network.Id||ready.subnet!==network.IPAM.Config[0]?.Subnet||network.EnableIPv6||network.Options?.['com.docker.network.bridge.enable_icc']!=='false'||ready.policy!=='block-private-v1')throw Error('Isolated runtime networking is not ready');checkedUntil=Date.now()+30000;
 }return name;
}
