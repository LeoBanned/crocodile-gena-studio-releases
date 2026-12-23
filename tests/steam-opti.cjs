const assert=require('node:assert/strict');
const path=require('node:path');
const { chromium }=require('playwright');
(async()=>{
 const browser=await chromium.launch({executablePath:process.env.CGS_BROWSER});
 try {
  const page=await browser.newPage();
  const errors=[];
  page.on('pageerror',err=>errors.push(err.message));
  page.setDefaultTimeout(4000);
  await page.setContent('<style>:root{--md-sys-color-secondary-container:#334466}.play{height:46px;display:flex;flex-wrap:nowrap}.menu{width:205px}</style><main><div class="play"><button>Play</button><button>▼</button></div><div id="links">Store</div></main><aside class="menu"><button class="contextMenuItem">Play</button><button>Properties</button></aside>');
  await page.evaluate(()=>{
    window.calls=[];
    window.SP_JSX_FACTORY={jsx:()=>1,jsxs:()=>1};
    window.MILLENNIUM_BACKEND_IPC={postMessage(){}};
    window.MILLENNIUM_API={
      callable:()=>async({payload})=>{const [action,appid]=payload.split(':');calls.push([appid,action]); return action==='open'?'ok':'active'},
      definePlugin:f=>f,findClassModule:f=>[{PlayButtonContainer:'play',PlayButton:'child'},{LibraryContextMenu:'menu'}].find(f),
      Millennium:{}
    };
    document.querySelector('.play').__reactFiber$test={return:{memoizedProps:{overview:{appid:100,installed:true}}}};
    document.querySelector('aside button').__reactFiber$test={return:{stateNode:{
      props:{overview:{appid:200,installed:true}},GetTargetApps(){return [200]}
    }}};
  });
  await page.addScriptTag({path:path.resolve(__dirname,'../src-tauri/src/assets/crocodile-optiscaler/.millennium/Dist/index.js')});
  const item=page.locator('[data-cgs-opti=menu]');
  assert.equal(await item.evaluate(el=>el.previousElementSibling.textContent),'Play');
  assert.equal(await item.innerText(),'OptiScaler');
  assert(await page.locator('[data-cgs-opti=play]').evaluate(el=>{
    const rect=el.getBoundingClientRect();
    const row=el.parentElement.getBoundingClientRect();
    return rect.top===row.top && rect.bottom<=document.querySelector('#links').getBoundingClientRect().top &&
      rect.left>=el.previousElementSibling.getBoundingClientRect().right && getComputedStyle(el).backgroundColor==='rgb(51, 68, 102)';
  }));
  await item.click();
  await page.locator('[data-cgs-opti=play]').click();
  assert.deepEqual(await page.evaluate(()=>calls.filter(c=>c[1]==='open')), [['200','open'],['100','open']]);
  await page.evaluate(()=>{
    document.querySelector('.play').__reactFiber$test.return.memoizedProps.overview.appid=300;
    document.querySelector('aside button:not([data-cgs-opti])').__reactFiber$test.return.stateNode.GetTargetApps=()=>[200,400];
    document.querySelector('.play').textContent='Another game';
  });
  await page.waitForSelector('[data-appid="300"]');
  assert.equal(await page.locator('[data-cgs-opti]').count(),1);
  await page.evaluate(()=>MILLENNIUM_SIDEBAR_NAVIGATION_PANELS['crocodile-optiscaler'].onDismount());
  assert.equal(await page.locator('[data-cgs-opti]').count(),0);
  assert.deepEqual(errors,[]);
  console.log('Steam plugin OK: menu, Play, game switch, multi-select, cleanup');
 } finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
