// SPDX-License-Identifier: MIT
import {readFileSync} from 'node:fs';
export const localeClient=()=>readFileSync(new URL('./language-client.mjs',import.meta.url));
export function localeResponse(req,res,application){
 req.headers['accept-encoding']='identity';let html=false,size=0,chunks=[];
 const writeHead=res.writeHead.bind(res),write=res.write.bind(res),end=res.end.bind(res);
 const detect=headers=>String(headers?.['content-type']||headers?.['Content-Type']||res.getHeader('content-type')||'').includes('text/html')&&!(headers?.['content-encoding']||headers?.['Content-Encoding']||res.getHeader('content-encoding'));
 res.writeHead=(status,arg,more)=>{const input=typeof arg==='object'?arg:more;let headers=input?{...input}:undefined;html=detect(headers);if(html){res.removeHeader('content-length');if(headers){delete headers['content-length'];delete headers['Content-Length'];}}return typeof arg==='string'?writeHead(status,arg,headers):writeHead(status,headers);};
 res.write=(chunk,encoding,callback)=>{html=html||!res.headersSent&&detect();if(!html)return write(chunk,encoding,callback);const data=Buffer.isBuffer(chunk)?chunk:Buffer.from(chunk,typeof encoding==='string'?encoding:undefined);size+=data.length;if(size>12*1024*1024){for(const part of chunks)write(part);chunks=[];html=false;return write(chunk,encoding,callback);}chunks.push(data);if(typeof encoding==='function')encoding();else callback?.();return true;};
 res.end=(chunk,encoding,callback)=>{html=html||!res.headersSent&&detect();if(!html)return end(chunk,encoding,callback);if(chunk)chunks.push(Buffer.isBuffer(chunk)?chunk:Buffer.from(chunk,typeof encoding==='string'?encoding:undefined));if(!res.headersSent)res.removeHeader('content-length');const text=Buffer.concat(chunks).toString('utf8').replace(/<head([^>]*)>/i,`<head$1><script type="module" nonce="wm-static-bootstrap" src="/wanto-global-language.mjs?app=${application}"></script>`);return end(text,typeof encoding==='string'?encoding:undefined,typeof encoding==='function'?encoding:callback);};
}
