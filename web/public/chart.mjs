// SPDX-License-Identifier: AGPL-3.0-only
import {renderStudy} from "./study-render.mjs";
export function seriesIndicators(bars){
 const close=bars.map(b=>b.close),sma=n=>close.map((_,i)=>i<n-1?null:close.slice(i-n+1,i+1).reduce((a,b)=>a+b,0)/n),ema=n=>{let v;return close.map(x=>v=v===undefined?x:v+(x-v)*2/(n+1));};
 const rsi=close.map(()=>null);if(close.length>14){let gain=0,loss=0;for(let i=1;i<=14;i++){const d=close[i]-close[i-1];gain+=Math.max(d,0)/14;loss+=Math.max(-d,0)/14;}const value=()=>gain===0&&loss===0?50:loss===0?100:100-100/(1+gain/loss);rsi[14]=value();for(let i=15;i<close.length;i++){const d=close[i]-close[i-1];gain=(gain*13+Math.max(d,0))/14;loss=(loss*13+Math.max(-d,0))/14;rsi[i]=value();}}
 return {ma20:sma(20),ma50:sma(50),ema12:ema(12),ema26:ema(26),rsi14:rsi};
}
const priceFormats=[new Intl.NumberFormat('en-US',{maximumFractionDigits:4}),new Intl.NumberFormat('en-US',{maximumFractionDigits:8})];
const number=v=>Number.isFinite(v)?v!==0&&Math.abs(v)<1e-6?v.toPrecision(5):priceFormats[Math.abs(v)<1?1:0].format(v):'—';
export class CandleChart{
 constructor(canvas,{timezone='UTC',indicators=['ma20','ma50']}={}){
  this.canvas=canvas;this.ctx=canvas.getContext('2d');this.timezone=timezone;this.timeFormat=new Intl.DateTimeFormat('zh-CN',{timeZone:timezone,month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false});this.selected=indicators;this.bars=[];this.count=110;this.end=0;this.listeners=[];this.drawings=[];this.tool='pan';
  const on=(event,fn,options)=>{canvas.addEventListener(event,fn,options);this.listeners.push(()=>canvas.removeEventListener(event,fn,options));};
  this.resize=new ResizeObserver(()=>this.paint());this.resize.observe(canvas);
  on('pointerdown',e=>{if(this.tool!=='pan'){const point=this.anchor(e.offsetX,e.offsetY);if(!point)return;if(this.tool==='horizontal')this.addDrawing({tool:'horizontal',points:[point]});else if(this.draft){this.addDrawing({tool:'trend',points:[this.draft,point]});this.draft=null;}else this.draft=point;this.paint();return;}this.drag={x:e.offsetX,end:this.end};canvas.setPointerCapture(e.pointerId);});
  on('pointermove',e=>{if(this.drag){const width=canvas.clientWidth-90;this.end=Math.max(Math.min(this.count-1,this.bars.length-1),Math.min(this.bars.length-1,this.drag.end-Math.round((e.offsetX-this.drag.x)/(width/this.count))));}this.pointer={x:e.offsetX,y:e.offsetY};this.paint();});
  on('pointerup',()=>{this.drag=null;});on('pointercancel',()=>{this.drag=null;});on('pointerleave',()=>{if(!this.drag){this.pointer=null;this.paint();}});
  on('wheel',e=>{e.preventDefault();this.count=Math.max(20,Math.min(Math.max(20,this.bars.length),400,Math.round(this.count*(e.deltaY>0?1.15:.87))));this.end=Math.max(Math.min(this.bars.length-1,this.end),Math.min(this.count-1,this.bars.length-1));this.paint();},{passive:false});
  on('dblclick',()=>this.fit());this.paint();
 }
 setTool(tool){this.tool=tool;this.draft=null;this.canvas.style.cursor=tool==='pan'?'crosshair':'copy';}
 setDrawings(rows){this.drawings=structuredClone(rows||[]);this.draft=null;}
 addDrawing(row){this.drawings.push(row);this.drawings=this.drawings.slice(-100);this.onDraw?.(structuredClone(this.drawings));this.paint();}
 undoDrawing(){this.draft=null;this.drawings.pop();this.onDraw?.(structuredClone(this.drawings));this.paint();}
 clearDrawings(){this.draft=null;this.drawings=[];this.onDraw?.([]);this.paint();}
 anchor(px,py){const s=this.scale;if(!s||!this.bars.length||px<s.left||px>s.right||py<s.top||py>s.bottom)return null;const i=Math.max(0,Math.min(this.bars.length-1,s.first+Math.floor((px-s.left)/s.step)));return {time:this.bars[i].time,price:s.high-(py-s.top)/(s.bottom-s.top)*s.span};}
 setBars(bars,key){
  const fresh=key!==this.key,follow=this.end>=this.bars.length-2,anchor=this.bars[this.end]?.time;this.key=key;this.bars=bars;this.values=seriesIndicators(bars);
  if(fresh||follow)this.end=bars.length-1;else if(anchor){const found=bars.findIndex(b=>b.time>=anchor);if(found>=0)this.end=found;}
  if(fresh)this.count=Math.min(110,Math.max(20,bars.length));this.paint();
 }
 fit(){this.count=Math.min(110,Math.max(20,this.bars.length));this.end=this.bars.length-1;this.paint();}
 clear(){this.key=null;this.bars=[];this.values=null;this.end=0;this.scale=null;this.draft=null;this.paint();}
 destroy(){this.resize.disconnect();for(const off of this.listeners)off();}
 paint(){
  const c=this.canvas,g=this.ctx,w=c.clientWidth,h=c.clientHeight,dpr=devicePixelRatio||1;if(!w||!h)return;
  if(c.width!==Math.round(w*dpr)||c.height!==Math.round(h*dpr)){c.width=w*dpr;c.height=h*dpr;}
  g.setTransform(dpr,0,0,dpr,0,0);g.clearRect(0,0,w,h);g.fillStyle='#0d1721';g.fillRect(0,0,w,h);g.font='11px system-ui';
  if(!this.bars.length){g.fillStyle='#8799aa';g.textAlign='center';g.fillText('等待真实行情',w/2,h/2);return;}
  const last=Math.max(0,Math.min(this.bars.length-1,this.end)),first=Math.max(0,last-this.count+1),rows=this.bars.slice(first,last+1),rsi=this.selected.includes('rsi14'),own=(this.studyResults||[]).filter(s=>s.meta.placement!=='Overlay'),bottom=h-(rsi?105:38)-own.length*160,top=23,right=w-88,left=12,plotW=Math.max(20,right-left),step=plotW/Math.max(1,rows.length);
  const lines=this.selected.filter(k=>k!=='rsi14'),values=rows.flatMap((b,i)=>[b.high,b.low,...lines.map(k=>this.values[k]?.[first+i]).filter(Number.isFinite)]);let low=Math.min(...values),high=Math.max(...values),span=high-low||Math.abs(high)*.02||1;low-=span*.06;high+=span*.06;span=high-low;
  for(const study of this.studyResults||[])if(study.meta.placement==='Overlay')for(let p=0;p<study.output.plots.length;p++)if(study.meta.plots[p]?.visible&&study.meta.plots[p]?.style!=='Shape'){const v=study.output.plots[p].slice(first,last+1).filter(Number.isFinite);if(v.length){low=Math.min(low,...v);high=Math.max(high,...v);}}span=high-low||1;
  const y=v=>bottom-(v-low)/span*(bottom-top),x=i=>left+(i+.5)*step;
  g.strokeStyle='#22303d';g.lineWidth=1;g.fillStyle='#8295a6';g.textAlign='left';
  for(let i=0;i<=5;i++){const at=top+(bottom-top)*i/5;g.beginPath();g.moveTo(left,at+.5);g.lineTo(right,at+.5);g.stroke();g.fillText(number(high-span*i/5),right+8,at+4);}
  g.save();g.beginPath();g.rect(left,top,plotW,bottom-top);g.clip();
  const maxVolume=Math.max(1,...rows.map(b=>b.volume));for(let i=0;i<rows.length;i++){const b=rows[i],color=b.close>=b.open?'#5fd2a8':'#ed8491';g.globalAlpha=.1;g.fillStyle=color;g.fillRect(x(i)-step*.35,bottom-b.volume/maxVolume*(bottom-top)*.16,Math.max(1,step*.7),b.volume/maxVolume*(bottom-top)*.16);g.globalAlpha=1;g.strokeStyle=color;g.fillStyle=color;g.beginPath();g.moveTo(x(i),y(b.high));g.lineTo(x(i),y(b.low));g.stroke();g.fillRect(x(i)-Math.max(1,step*.3),Math.min(y(b.open),y(b.close)),Math.max(1,step*.6),Math.max(1,Math.abs(y(b.open)-y(b.close))));}
  const colors={ma20:'#e8c47d',ma50:'#7eacdf',ema12:'#a98ce0',ema26:'#da95ba'};let labelX=14;
  for(const key of lines){g.strokeStyle=colors[key];g.lineWidth=1.4;g.beginPath();let begun=false;for(let i=0;i<rows.length;i++){const value=this.values[key][first+i];if(!Number.isFinite(value))continue;if(!begun){g.moveTo(x(i),y(value));begun=true;}else g.lineTo(x(i),y(value));}g.stroke();}
  g.restore();for(const key of lines){g.fillStyle=colors[key];const text=key.toUpperCase()+' '+number(this.values[key][last]);g.fillText(text,labelX,14);labelX+=g.measureText(text).width+15;}
  const format=t=>this.timeFormat.format(new Date(t));
  const ticks=Math.max(2,Math.min(4,Math.floor(plotW/180)));g.fillStyle='#8496a6';g.textAlign='center';for(let n=0;n<ticks;n++){const i=Math.round((rows.length-1)*n/(ticks-1));g.fillText(format(rows[i].time),Math.max(65,Math.min(w-100,x(i))),h-11);}
  if(rsi){const yR=v=>h-47-v/100*54;g.strokeStyle='#263442';for(const level of [30,70]){g.beginPath();g.moveTo(left,yR(level));g.lineTo(right,yR(level));g.stroke();}g.strokeStyle='#b59adf';g.beginPath();let begun=false;for(let i=0;i<rows.length;i++){const v=this.values.rsi14[first+i];if(v===null)continue;if(!begun){g.moveTo(x(i),yR(v));begun=true;}else g.lineTo(x(i),yR(v));}g.stroke();g.fillStyle='#b59adf';g.textAlign='left';g.fillText('RSI14 '+number(this.values.rsi14[last]),14,h-96);}
  let pane=0;for(const result of this.studyResults||[]){if(result.meta.placement==='Overlay'){renderStudy(g,result,{first,last,x,y,top,bottom,left,right,bars:this.bars});}else{const paneTop=bottom+22+pane++*160,paneBottom=paneTop+125,values=result.output.plots.flatMap((r,p)=>result.meta.plots[p]?.style==='Shape'?[]:r.slice(first,last+1).filter(Number.isFinite));for(const h of result.meta.hlines||[])if(h.visible)values.push(h.value);let lo=Math.min(0,...values),hi=Math.max(1,...values),span=hi-lo||1;lo-=span*.08;hi+=span*.08;const py=v=>paneBottom-(v-lo)/(hi-lo)*(paneBottom-paneTop);g.strokeStyle='#263a48';g.strokeRect(left,paneTop,right-left,paneBottom-paneTop);renderStudy(g,result,{first,last,x,y:py,top:paneTop,bottom:paneBottom,left,right,bars:this.bars});}}
  this.scale={left,right,top,bottom,first,step,high,span};
  const indexAt=time=>{let l=0,r=this.bars.length;while(l<r){const m=(l+r)>>1;if(this.bars[m].time<time)l=m+1;else r=m;}return l-first;};
  const drawings=[...this.drawings];if(this.draft&&this.pointer){const end=this.anchor(this.pointer.x,this.pointer.y);if(end)drawings.push({tool:'trend',points:[this.draft,end]});}
  g.save();g.beginPath();g.rect(left,top,right-left,bottom-top);g.clip();g.strokeStyle='#65ddb2';g.lineWidth=1.5;for(const row of drawings){const a=row.points[0];if(!a)continue;g.beginPath();if(row.tool==='horizontal'){g.moveTo(left,y(a.price));g.lineTo(right,y(a.price));}else{const b=row.points[1];if(!b)continue;g.moveTo(x(indexAt(a.time)),y(a.price));g.lineTo(x(indexAt(b.time)),y(b.price));}g.stroke();}g.restore();
  const latest=rows.at(-1),latestY=Math.max(top+12,Math.min(bottom-4,y(latest.close)));g.fillStyle=latest.close>=latest.open?'#204c3d':'#562e3b';g.fillRect(right+2,latestY-11,86,21);g.fillStyle=latest.close>=latest.open?'#97edc8':'#ffc3cc';g.textAlign='left';g.fillText(number(latest.close),right+8,latestY+4);
  if(this.pointer&&this.pointer.x>=left&&this.pointer.x<=right){const i=Math.max(0,Math.min(rows.length-1,Math.floor((this.pointer.x-left)/step))),b=rows[i];g.setLineDash([4,4]);g.strokeStyle='#798c9b';g.beginPath();g.moveTo(x(i),top);g.lineTo(x(i),h-28);g.moveTo(left,this.pointer.y);g.lineTo(right,this.pointer.y);g.stroke();g.setLineDash([]);g.fillStyle='#0b111a';g.fillRect(12,20,Math.min(w-24,570),22);g.fillStyle='#c6d4dd';g.textAlign='left';g.fillText(`${format(b.time)}  O ${number(b.open)}  H ${number(b.high)}  L ${number(b.low)}  C ${number(b.close)}`,18,35);}
 }
}
export class Globe{
 constructor(canvas,world,events=[]){this.canvas=canvas;this.ctx=canvas.getContext('2d');this.world=world;this.events=events;this.lon=-20;this.lat=20;this.resize=new ResizeObserver(()=>this.paint());this.resize.observe(canvas);this.down=e=>{this.drag={x:e.offsetX,y:e.offsetY,lon:this.lon,lat:this.lat};canvas.setPointerCapture(e.pointerId);};this.move=e=>{if(!this.drag)return;this.lon=this.drag.lon-(e.offsetX-this.drag.x)*.35;this.lat=Math.max(-70,Math.min(70,this.drag.lat+(e.offsetY-this.drag.y)*.3));this.paint();};this.up=()=>this.drag=null;canvas.addEventListener('pointerdown',this.down);canvas.addEventListener('pointermove',this.move);canvas.addEventListener('pointerup',this.up);this.paint();}
 destroy(){this.resize.disconnect();this.canvas.removeEventListener('pointerdown',this.down);this.canvas.removeEventListener('pointermove',this.move);this.canvas.removeEventListener('pointerup',this.up);}
 paint(){const c=this.canvas,g=this.ctx,w=c.clientWidth,h=c.clientHeight,d=devicePixelRatio||1;if(!w||!h)return;c.width=w*d;c.height=h*d;g.setTransform(d,0,0,d,0,0);const radius=Math.min(w,h)*.42,cx=w/2,cy=h/2,toRad=Math.PI/180,lat=this.lat*toRad;const project=([lo,la])=>{const l=(lo-this.lon)*toRad,p=la*toRad,z=Math.sin(lat)*Math.sin(p)+Math.cos(lat)*Math.cos(p)*Math.cos(l);return [cx+radius*Math.cos(p)*Math.sin(l),cy-radius*(Math.cos(lat)*Math.sin(p)-Math.sin(lat)*Math.cos(p)*Math.cos(l)),z];};g.clearRect(0,0,w,h);const gradient=g.createRadialGradient(cx-radius*.3,cy-radius*.3,5,cx,cy,radius);gradient.addColorStop(0,'#183a48');gradient.addColorStop(1,'#0b1724');g.fillStyle=gradient;g.beginPath();g.arc(cx,cy,radius,0,2*Math.PI);g.fill();g.strokeStyle='#29495a';g.stroke();const draw=points=>{g.beginPath();let prior=false;for(const p of points){const[x,y,z]=project(p);if(z>0){if(prior)g.lineTo(x,y);else g.moveTo(x,y);prior=true;}else prior=false;}g.stroke();};g.lineWidth=.6;g.strokeStyle='#24404e';for(let l=-180;l<180;l+=30)draw(Array.from({length:91},(_,i)=>[l,-90+i*2]));for(let p=-60;p<=60;p+=30)draw(Array.from({length:181},(_,i)=>[-180+i*2,p]));g.strokeStyle='#6a9f95';g.lineWidth=.9;for(const ring of this.world?.rings||[])draw(ring);for(const event of this.events){const [x,y,z]=project(event.geometry?.coordinates||[0,0]);if(z<=0)continue;g.fillStyle='#f1b47e';g.beginPath();g.arc(x,y,Math.max(2,Number(event.properties?.mag)||2),0,Math.PI*2);g.fill();}g.fillStyle='#8da8b6';g.font='12px system-ui';g.textAlign='center';g.fillText('拖动旋转 · 全球视角',cx,h-15);}
}
