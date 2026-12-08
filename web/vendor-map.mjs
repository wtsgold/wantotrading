// SPDX-License-Identifier: AGPL-3.0-only
// Build a small coast/border asset from a pinned Natural Earth public-domain map.
import {writeFileSync} from 'node:fs';import {createHash} from 'node:crypto';
const revision=process.argv[2];if(!/^[a-f0-9]{40}$/.test(revision||''))throw Error('Pass the Natural Earth git revision');
const source=`https://raw.githubusercontent.com/nvkelso/natural-earth-vector/${revision}/geojson/ne_110m_admin_0_countries.geojson`;
const response=await fetch(source,{signal:AbortSignal.timeout(30000)});if(!response.ok)throw Error('Map download unavailable');const raw=Buffer.from(await response.arrayBuffer());if(raw.length>3*1024*1024)throw Error('Unexpected map size');const collection=JSON.parse(raw);const rings=[];
for(const feature of collection.features){const g=feature.geometry;if(!g)continue;const polygons=g.type==='Polygon'?[g.coordinates]:g.type==='MultiPolygon'?g.coordinates:[];for(const polygon of polygons){const outer=polygon[0];if(!Array.isArray(outer)||outer.length<4)continue;const every=outer.length>20?3:1;const ring=outer.filter((_,i)=>i%every===0).map(p=>p.slice(0,2).map(x=>Math.round(x*100)/100));if(ring.length<4)continue;ring.push(ring[0]);rings.push(ring);}}
if(rings.length<100)throw Error('Incomplete map');const result={source,sha256:createHash('sha256').update(raw).digest('hex'),license:'Natural Earth public domain',rings};writeFileSync(new URL('./public/world.json',import.meta.url),JSON.stringify(result));console.log(JSON.stringify({rings:rings.length,source,bytes:JSON.stringify(result).length}));
