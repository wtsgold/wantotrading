// SPDX-License-Identifier: AGPL-3.0-only
import {randomBytes} from 'node:crypto';import {existsSync,writeFileSync} from 'node:fs';
const target=new URL('./.env',import.meta.url);if(existsSync(target))throw Error('Existing .env was preserved; edit it instead of regenerating database passwords');
writeFileSync(target,`PUBLIC_URL=http://127.0.0.1:8787\nMONGO_ROOT_PASSWORD=${randomBytes(32).toString('hex')}\nWANTO_MONGO_PASSWORD=${randomBytes(32).toString('hex')}\nWANTO_AUTH_SECRET=${randomBytes(48).toString('hex')}\n# Public deployment: set PUBLIC_URL=https://your-domain and WANTO_DOMAIN=your-domain\n`,{mode:0o600});console.log('Private web/.env created. Secrets were not printed.');
