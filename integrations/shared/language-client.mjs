// SPDX-License-Identifier: MIT
// Static UI strings only. Names, code, news and user messages keep their source text.
const pairs=[['Account','账户'],['Account settings','账户设置'],['User management','用户管理'],['Email','邮箱'],['Password','密码'],['Sign in','登录'],['Sign out','退出登录'],['Welcome back','欢迎回来'],['Create your account','创建你的账号'],['Register and continue','注册并进入'],['Nickname','昵称'],['Save nickname','保存昵称'],['Change password','修改密码'],['Current password','当前密码'],['New password','新密码'],['Display timezone','显示时区'],['Save settings','保存设置'],['Back to chart','返回图表'],['Settings','设置'],['Save','保存'],['Cancel','取消'],['Close','关闭'],['Search','搜索'],['Refresh','刷新'],['Loading…','加载中…'],['World','世界'],['Finance','金融'],['Markets','市场'],['All markets','全部市场'],['Crypto','加密货币'],['Stocks','股票'],['News','新闻'],['Market news','市场新闻'],['Layers','图层'],['Chart','图表'],['Watchlist','自选'],['Indicators','指标'],['Alerts','警报'],['History','历史'],['AI assistant','AI 助手'],['Model','模型名称'],['API key','API 密钥'],['Send','发送'],['Save settings','保存设置'],['Save indicator and sync','保存指标并同步'],['Global research','全市场研究'],['Strategy backtest','策略回测'],['Strategies','策略'],['Factors','因子'],['Data management','数据管理'],['Home','首页'],['Cloud indicator folders','云端指标文件夹'],['Cloud market scanner','云端市场扫描'],['Unified messages','统一消息记录'],['Continue without signing in','先看图，暂不登录'],['Already have an account? Sign in','已有账号，去登录'],['No account? Create one','没有账号？创建账号'],['Save this guest chart and drawings after signing in','登录后保存本次图表与画线'],['Personal information','个人资料'],['Login security','登录安全'],['Source code','源代码'],['Corresponding source','对应源代码'],['Open-source license','开源许可'],['Enable browser notifications','启用浏览器通知'],['Try again','重新打开']];
pairs.push(...[["Markets change. Your workspace stays with you.", "市场在变化，\n你的工作台始终在这里。"], ["View market data, technical indicators and global financial news together. Open it in your browser; your settings follow your account.", "在同一处查看行情、技术指标和全球金融资讯。浏览器直接使用，设置跟随你的账号。"], ["Save your own watchlists, charts and research settings.", "保存自己的自选、图表与研究设置。"], ["Sign in to your market workspace.", "登录你的市场工作台。"], ["AI setup saved", "AI 设置已保存"], ["Whale flows", "巨鲸资金流"], ["Influential voices", "人物发言"], ["Polymarket events", "POLYMARKET 热门事件"], ["Shipping chokepoints", "航运要道"], ["Airport delays", "机场延误"], ["News filters", "市场新闻"], ["All groups", "全部分组"], ["Unconfigured", "未配置"], ["Start monitoring", "开始监听"], ["Disconnect / clear key", "断开 / 清除密钥"], ["AI messages are separate from site login. The web app uses this account's API key; the PC app can continue using its locally authorized Claude / Codex. Model usage is billed by the provider.", "网站登录和 AI 授权是两回事。网页版使用当前账号的 API；PC 端可继续使用本机已登录的 Claude / Codex。模型调用费用按服务商计费。"], ["Current password", "当前密码"], ["Save profile", "保存资料"], ["Change password", "修改密码"], ["Save timezone", "保存时区"], ["Sync conflict backups", "同步冲突备份"], ["Download original changes", "下载原改动"], ["Broker token", "机器人令牌"], ["Chat ID", "聊天 ID"], ["Retry", "重试"], ["Save as indicator", "保存为指标"]]);
pairs.push(...[['Basic','基础版'],['Full workspace','完整工作台'],['Chart home','图表主页'],['World overview','全球动态'],['Intelligence hub','情报中心'],['Stock research','股票研究'],['Market heatmap','市场热力图'],['Load module','加载模块'],['Sign in / Register','登录 / 注册'],['Cursor / Pan','光标 / 平移'],['Trend line','趋势线'],['Horizontal line','水平线'],['Undo drawing','撤销画线'],['Clear drawings','清除画线']]);
export function installLanguage(application='shell'){
 const renderedLocale=document.documentElement.lang.split('-')[0];let code=localStorage.getItem(application==='shell'?'wanto-ui-language':'wanto-global-language')||'zh-Hans',timer,ready=false,walker=null;
 const original=new WeakMap(),last=new WeakMap(),zh=new Map(pairs),en=new Map(pairs.map(([a,b])=>[b,a])),pending=new Set();
 const ignored='script,style,pre,code,textarea,input,[contenteditable="true"],[data-user-content],.agent-user,.agent-answer,.code-editor';
 function translateNode(node){
  if(node.parentElement?.closest(ignored))return;
  let source=original.get(node);if(!source||(last.has(node)&&node.nodeValue!==last.get(node)&&node.nodeValue!==source)){source=node.nodeValue;original.set(node,source);}
  const text=source.trim(),value=(code.startsWith('zh')?zh:en).get(text),output=value?source.replace(text,value):source;
  last.set(node,output);if(node.nodeValue!==output)node.nodeValue=output;
 }
 function schedule(root){
  if(root?.isConnected)pending.add(root);if(!ready||timer!==undefined)return;
  timer=setTimeout(flush,16);
 }
 function flush(){
  timer=undefined;const deadline=performance.now()+6;let count=0;
  // Live feeds can update small parts of a large dashboard many times a second.
  // Visit only changed subtrees and yield between batches to keep input moving.
  while(performance.now()<deadline&&count<500){
   if(walker){const node=walker.nextNode();if(node){if(node.isConnected)translateNode(node);count++;continue;}walker=null;}
   if(!pending.size)break;const root=pending.values().next().value;pending.delete(root);if(!root.isConnected)continue;
   if(root.nodeType===Node.TEXT_NODE){translateNode(root);count++;}else walker=document.createTreeWalker(root,NodeFilter.SHOW_TEXT);
  }
  if(walker||pending.size)schedule();
 }
 function translate(){
  pending.clear();walker=null;schedule(document.body);
  const select=document.querySelector('#wanto-intel-language select');if(application==='intel'&&select){const value=code.startsWith('zh')?'zh':'en';if(select.value!==value){select.value=value;select.dispatchEvent(new Event('change',{bubbles:true}));}}
 }
 const controller={apply(next){if(!['en','zh-Hans','zh-CN','zh','de','es','fr','pt-BR','sv','ru','hi','ja'].includes(next))return;code=next;document.documentElement.lang=next;localStorage.setItem(application==='shell'?'wanto-ui-language':'wanto-global-language',next);const simple=next.startsWith('zh')?'zh':'en';
   if(application==='world'){const old=localStorage.getItem('wm-locale-explicit');if(old!==simple){localStorage.setItem('wm-locale-explicit',simple);const url=new URL(location.href);url.searchParams.set('lang',simple);location.replace(url.href);return;}}
   if(application==='markets'&&document.documentElement.dataset.wantoLocale!==simple){document.documentElement.dataset.wantoLocale=simple;if(renderedLocale!==simple){document.cookie='NEXT_LOCALE='+simple+'; Path=/; SameSite=Lax';fetch('/_wanto/language',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({language:simple})}).catch(()=>{}).finally(()=>location.reload());return;}}
   translate();
  }};
 const observer=new MutationObserver(records=>{for(const record of records){if(record.type==='characterData'){if(last.get(record.target)!==record.target.nodeValue)schedule(record.target);}else for(const node of record.addedNodes)schedule(node);}});
 observer.observe(document.documentElement,{childList:true,characterData:true,subtree:true});
 window.addEventListener('message',e=>{if(e.source===window.parent&&e.data?.type==='wanto-language')controller.apply(e.data.language);});
 setTimeout(()=>{ready=true;translate();},application==='shell'?0:2000);return controller;
}
const application=new URL(import.meta.url).searchParams.get('app');if(application)installLanguage(application);
