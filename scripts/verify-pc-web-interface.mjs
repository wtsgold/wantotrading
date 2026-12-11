// Regression: optimization must preserve the current PC trading interface.
// Run against an owned preview, with Playwright and a browser supplied by the caller.
import {parseArgs} from 'node:util';
import {pathToFileURL} from 'node:url';
import {resolve,join} from 'node:path';
import {mkdirSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';

const {values}=parseArgs({options:{url:{type:'string'},playwright:{type:'string'},browser:{type:'string'},output:{type:'string'}}});
for(const key of ['url','playwright','browser','output'])assert(values[key],'--'+key+' is required');
const origin=new URL(values.url).origin,output=resolve(values.output);
assert(['127.0.0.1','localhost','[::1]'].includes(new URL(origin).hostname),'Use an owned loopback preview');
mkdirSync(output,{recursive:true});
const {chromium}=await import(pathToFileURL(resolve(values.playwright)).href);
const browser=await chromium.launch({headless:true,executablePath:values.browser,args:['--enable-unsafe-swiftshader']});
const report={checks:[],errors:[]};
try{
 for(const [name,viewport]of [['desktop',{width:1440,height:950}],['phone',{width:390,height:844}]]){
  const context=await browser.newContext({viewport}),page=await context.newPage();let latest,frames=0,launches=0;
  await context.addInitScript(()=>{localStorage.setItem('wanto-experience','lite');localStorage.setItem('wanto-ui-language','zh-Hans');});
  page.on('pageerror',error=>report.errors.push(error.message));
  page.on('request',request=>{if(/\/api\/workspaces\/[^/]+\/launch/.test(request.url()))launches++;});
  page.on('response',async response=>{if(response.url().endsWith('/api/guest/terminal/frame')&&response.ok()){latest=await response.json();frames++;}});
  await page.goto(origin+'/#terminal');await page.locator('.terminal-canvas').waitFor();
  await page.waitForFunction(()=>document.querySelectorAll('.pc-rail-target').length>10,null,{timeout:60000});
  assert.equal(await page.locator('.lite-shell,.lite-header,.lite-navigation,.experience-switch,.chart-canvas').count(),0,'A separate chart UI must not replace the PC interface');
  assert.equal(await page.evaluate(()=>localStorage.getItem('wanto-experience')),null,'Old lite setting must migrate');
  assert(frames>0&&latest.meshes?.length>0,'Must render the PC engine frame');
  for(let n=0;n<120&&!(latest.chartContext?.bars>0);n++)await page.waitForTimeout(250);
  assert(latest.chartContext?.bars>0,'The original chart must receive real candles');
  const keys=new Set(latest.rail.map(row=>row.key));
  for(const key of ['home','WorldMonitor','Osiris','TickStock','OpenStock'])assert(keys.has(key),'Missing PC navigation icon '+key);
  assert.equal(launches,0,'Homepage must not start optional projects');
  assert.equal(await page.locator('iframe').count(),0);
  await page.screenshot({path:join(output,name+'.png')});
  report.checks.push(name+': original PC engine/rail, no alternate shell, old lite preference ignored, optional projects unloaded');
  await page.getByRole('button',{name:'账户',exact:true}).click();
  await page.locator('.auth-box').waitFor(); // Normal teardown closes the guest frame session.
  await page.waitForTimeout(500);await context.close();
 }
 assert.equal(report.errors.length,0,JSON.stringify(report.errors));report.ok=true;
}catch(error){report.errors.push(error.stack);process.exitCode=1;}
finally{await browser.close();writeFileSync(join(output,'report.json'),JSON.stringify(report,null,2));console.log(JSON.stringify(report));}
