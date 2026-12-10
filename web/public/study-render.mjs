// SPDX-License-Identifier: AGPL-3.0-only
export const rgba=n=>'#'+(Number(n)>>>0).toString(16).padStart(8,'0');
export function renderStudy(g,r,{first,last,x,y,top,bottom,left,right,bars}){
 const out=r.output,plots=r.meta.plots||[];
 const index=(v,loc)=>loc==='BarTime'?bars.findIndex(b=>b.time>=v):v;
 const point=(v,loc)=>x(index(v,loc)-first);
 g.save();g.beginPath();g.rect(left,top,right-left,bottom-top);g.clip();
 for(let i=first;i<=last;i++){if(out.background?.[i]){g.fillStyle=rgba(out.background[i]);g.fillRect(x(i-first)-3,top,6,bottom-top);}}
 for(let p=0;p<plots.length;p++){
  const spec=plots[p],values=out.plots[p];if(!spec.visible||!values||spec.style==='Hidden')continue;
  g.lineWidth=spec.width||1;let begun=false;g.beginPath();
  for(let i=first;i<=last;i++){
   const v=values[i];if(!Number.isFinite(v)){if(spec.style==='LineBr')begun=false;continue;}const at=i+(spec.offset||0);if(at<first||at>last)continue;const px=x(at-first),py=y(v),color=out.raw?.[p]?.[i]||spec.colors?.[out.colors?.[p]?.[i]||0]||0x8cbbdfff;g.strokeStyle=g.fillStyle=rgba(color);
   if(spec.style==='Shape'){
    const s=spec.shape||{},loc=s.location;const sy=loc==='Top'?top+14:loc==='Bottom'?bottom-18:loc==='AboveBar'?y(bars[at]?.high)+-14:loc==='BelowBar'?y(bars[at]?.low)+14:py;
    g.font=Math.max(11,Math.min(28,s.size||12))+'px system-ui, "Microsoft YaHei", sans-serif';g.textAlign='center';const glyph={TriangleUp:'▲',TriangleDown:'▼',ArrowUp:'↑',ArrowDown:'↓',Circle:'●',Cross:'+',XCross:'×',Diamond:'◆',Square:'■',LabelUp:'▲',LabelDown:'▼',Flag:'⚑'}[s.kind]||'';g.fillText((s.kind==='Char'?'':glyph)+(s.text||''),px,sy);continue;
   }
   if(['Columns','Histogram'].includes(spec.style)){const base=y(spec.base||0),step=Math.max(1,(right-left)/(last-first+1)*.7);g.fillRect(px-step/2,Math.min(base,py),spec.style==='Histogram'?spec.width||2:step,Math.max(1,Math.abs(base-py)));continue;}
   if(spec.style==='Circles'||spec.style==='Cross'){g.beginPath();if(spec.style==='Circles'){g.arc(px,py,Math.max(2,spec.width),0,Math.PI*2);g.fill();}else{g.moveTo(px-3,py);g.lineTo(px+3,py);g.moveTo(px,py-3);g.lineTo(px,py+3);g.stroke();}continue;}
   if(begun){g.lineTo(px,py);g.stroke();g.beginPath();g.moveTo(px,py);}else{g.moveTo(px,py);begun=true;}
  }
 }
 for(const h of r.meta.hlines||[]){if(!h.visible)continue;g.strokeStyle=rgba(h.color);g.setLineDash(h.style==='Solid'?[]:h.style==='Dashed'?[5,4]:[1,3]);g.beginPath();g.moveTo(left,y(h.value));g.lineTo(right,y(h.value));g.stroke();}g.setLineDash([]);
 for(const l of r.drawings?.lines||[]){g.strokeStyle=rgba(l.color);g.lineWidth=l.width||1;g.setLineDash(l.style==='dashed'?[5,4]:l.style==='dotted'?[1,3]:[]);g.beginPath();g.moveTo(point(l.x1,l.xloc),y(l.y1));g.lineTo(point(l.x2,l.xloc),y(l.y2));g.stroke();}g.setLineDash([]);
 for(const b of r.drawings?.boxes||[]){const px=point(b.left,b.xloc),py=y(b.top),w=point(b.right,b.xloc)-px,h=y(b.bottom)-py;g.fillStyle=rgba(b.bgcolor);g.fillRect(px,py,w,h);g.strokeStyle=rgba(b.border_color);g.strokeRect(px,py,w,h);if(b.text){g.fillStyle=rgba(b.text_color);g.fillText(b.text,px+4,py+14);}}
 for(const l of r.drawings?.labels||[]){let py=l.yloc==='abovebar'?y(bars[index(l.x,l.xloc)]?.high)-15:l.yloc==='belowbar'?y(bars[index(l.x,l.xloc)]?.low)+15:y(l.y),px=point(l.x,l.xloc);if(!Number.isFinite(px)||!Number.isFinite(py))continue;const lines=l.text.split('\n');g.font=({tiny:10,small:12,normal:14,large:18,huge:24}[l.size]||12)+'px system-ui, "Microsoft YaHei", sans-serif';g.textAlign='center';const width=Math.min(360,Math.max(...lines.map(t=>g.measureText(t).width))+10),height=lines.length*15+5;if(l.style!=='none'){g.fillStyle=rgba(l.color);g.fillRect(px-width/2,py-14,width,height);}g.fillStyle=rgba(l.textcolor);for(let i=0;i<lines.length;i++)g.fillText(lines[i],px,py+i*15);}
 for(const p of r.drawings?.polylines||[]){g.strokeStyle=rgba(p.line_color);g.fillStyle=rgba(p.fill_color);g.lineWidth=p.line_width||1;g.beginPath();for(let i=0;i<p.points.length;i++){const [a,b]=p.points[i];g[i?'lineTo':'moveTo'](point(a,p.xloc),y(b));}if(p.closed){g.closePath();g.fill();}g.stroke();}
 g.restore();g.fillStyle='#a8b9c7';g.font='11px system-ui';g.textAlign='left';g.fillText(r.meta.short||r.meta.name,left+3,top+12);
 for(const table of r.drawings?.tables||[]){const width=Math.min(360,right-left),cellW=width/Math.max(1,table.columns),cellH=19,startX=table.position.includes('right')?right-width:left,startY=table.position.includes('bottom')?bottom-table.rows*cellH:top+20;for(let row=0;row<table.rows;row++)for(let col=0;col<table.columns;col++){const c=table.cells[row*table.columns+col];if(!c)continue;g.fillStyle=rgba(c.bgcolor||table.bgcolor);g.fillRect(startX+col*cellW,startY+row*cellH,cellW,cellH);g.fillStyle=rgba(c.text_color||0xffffffff);g.fillText(c.text,startX+col*cellW+3,startY+row*cellH+14,cellW-6);}}
}
