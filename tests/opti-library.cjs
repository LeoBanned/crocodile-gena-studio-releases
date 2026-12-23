const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

async function check(browser, releasesFirst) {
  const page = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  await page.route('https://**/*', route => route.abort());
  await page.addInitScript(releasesFirst => {
    localStorage.setItem('cgs-language', 'ru');
    localStorage.setItem('accent', 'rose');
    localStorage.setItem('optiExtraLibrary', releasesFirst ? 'D:/SteamLibrary/steamapps/common' : 'D:/MyGames');
    const games = ['Vulkan', 'Base', 'Both', 'Current', 'Absent'].map(name => ({
      name, gameDir: 'C:/Games/' + name,
    }));
    const badges = games.map(({ gameDir }, i) => ({
      gameDir, installed: i !== 4, sceneFeedAvailable:i===4, upscalers:i===4?[]:['DLSS'], isVulkan: i === 0,
      version: i < 3 ? 'nightly-20261212' : 'nightly-20261213',
      xefgVersion: i === 0 || i === 2 ? '1' : null,
      bridgeVersion:i===3 && !releasesFirst?'v1':null,
      mfgVersion: i === 3 ? '2' : null,
    }));
    const delay = () => new Promise(resolve => setTimeout(resolve, 200));
    window.installs = [];
    window.__TAURI__ = {event:{listen:async()=>()=>{}},core:{invoke:async (name,args) => {
      if (name === 'platform_info') return {os:'windows',windows:true,windowsOnlyModules:[]};
      if (name === 'list_games') return {games:[], selected_id:null};
      if (name === 'get_app_status') return {games_count:0,admin:false,game_running:false};
      if (name === 'files_catalog') return {files:[]};
      if (name === 'local_cloud_status') return {enabled:false,eligibleApps:[]};
      if (name === 'scan_installed_steam_games') {
        (window.libraryPaths ||= []).push(args?.libraryPath);
        if (args?.libraryPath==='D:/MyGames') throw Error('Not a Steam library');
        return {games};
      }
      if (name === 'rr_status') return {gpu:['AMD Radeon RX 7900 XTX'],rdna:window.testGpu,ready:true,
        tools:[{id:'openrr',active:!!window.openRR,version:window.openRR},{id:'otterrr',active:false}]};
      if (name === 'rr_latest') return args.tool==='openrr'?'v0.2.0':'v2.0.1';
      if (name === 'rr_apply') {
        window.rrRequest=args;
        window.openRR=args.remove?null:'v0.2.0';
        return;
      }
      if (name === 'optiscaler_scan_launchers') return [];
      if (name === 'optiscaler_scan_badges') {
        if (releasesFirst) await delay();
        return structuredClone(badges);
      }
      if (name === 'optiscaler_releases') return {releases:[{tag:'nightly-20261213'}]};
      if (name === 'optiscaler_bridge_latest') return 'v2';
      if (name === 'optiscaler_mfg_releases') return {releases:[{tag:'2'}]};
      if (name === 'optiscaler_xefg_releases') {
        if (!releasesFirst) await delay();
        return {releases:[{tag:'2'}]};
      }
      if (name === 'optiscaler_fg_change') {
        (window.fgChanges ||= []).push([args.field,args.value]);
        return '[FrameGen]';
      }
      if(name==='optiscaler_scene_latest') return 'v1.8.10';
      if(name==='optiscaler_scene_update'){
        window.sceneUpdates=(window.sceneUpdates||[]).concat(args.exe);
        badges[4].version='Scene Feed v1.8.10';
        return {title:'OK',rows:[{updated:true}]};
      }
      if(name==='optiscaler_scene_feed'){
        window.scene=args;
        Object.assign(badges[4],{installed:true,channel:'scene-feed',version:'Scene Feed v1.8.1',sceneFeedAvailable:false});
        return {title:'OK'};
      }
      if (name === 'optiscaler_inspect') {
        args.path=args.path.replace('/game.exe','');
        const b = badges.find(b => b.gameDir === args.path);
        const exe = {path:args.path+'/game.exe',installDir:args.path,relativePath:'game.exe'};
        return {managed:b.installed,bridgeVersion:b.bridgeVersion,gameDir:b.gameDir,sceneFeedAvailable:b.sceneFeedAvailable,installedChannel:b.channel,installed:b.installed,installedVersion:b.version,isVulkan:b.isVulkan,
          engine:b.gameDir.endsWith('Current')?'Unity':'Standard',config:{fgInput:'plugin'},
          selectedExe:exe.path,exes:[exe],xefgVersion:b.xefgVersion,mfgUnlockerVersion:b.mfgVersion};
      }
      if (name.startsWith('optiscaler_install')) {
        const request = args.request || args;
        const b = badges.find(b => request.exePath === b.gameDir+'/game.exe');
        window.installs.push([b.gameDir, name, request.version]);
        if (name === 'optiscaler_install') b.version = request.version;
        if (b.bridgeVersion) b.bridgeVersion='v2';
        if (name === 'optiscaler_install_xefg') b.xefgVersion = request.version;
      }
      return {};
    }}};
  }, releasesFirst);
  await page.goto(pathToFileURL(path.resolve(__dirname, '../ui/index.html')).href);
  await page.locator('[data-view="optiscaler"]').click();
  const fgOptions = () => page.evaluate(() => ['input','output','nvgx'].map(id =>
      [...document.querySelectorAll('#opti-fg-'+id+' option:not([hidden])')].map(o=>o.value)));
  const update = page.locator('#opti-update-all-btn');
  await page.waitForFunction(()=>document.querySelector('#opti-update-all-btn:enabled:not(.hidden)'));
  const paths=await page.evaluate(()=>window.libraryPaths);
  assert(paths.includes(releasesFirst ? 'D:/SteamLibrary/steamapps/common' : 'D:/MyGames'));
  if (!releasesFirst) assert(paths.includes(null));
  assert.match(await update.innerText(), releasesFirst ? /\(3\)/ : /\(4\)/);
  assert.equal(await page.locator('.opti-update-badge').count(), releasesFirst ? 3 : 4);
  if (releasesFirst) {
    await page.locator('#opti-game-list .dlc-library-game').first().click();
    assert.equal(await page.locator('#opti-check-btn, #opti-repair-btn').count(),0);
    const note = page.locator('#opti-proxy-note');
    await note.waitFor();
    assert.match(await note.innerText(), /Vulkan/);
    for (const width of [1920, 1080]) {
      await page.setViewportSize({width,height:900});
      assert.ok(await note.evaluate(el => el.offsetWidth >= el.parentElement.clientWidth - 1 &&
        el.scrollHeight <= el.clientHeight + 1 && el.scrollWidth <= el.clientWidth + 1));
    }
    assert.deepEqual(await fgOptions(), [['upscaler','dlssg','nvngxfg'],['dlssg','flipmeter'],['MFGUnlocker']]);
    const tabs = page.locator('.rr-tabs.hv-module-tabs');
    assert.equal(await tabs.locator('button [aria-hidden=true]').count(), 2);
    assert(await tabs.evaluate(el => el.scrollWidth <= el.clientWidth + 1 &&
      el.getBoundingClientRect().right <= innerWidth &&
      el.getBoundingClientRect().left >= document.querySelector('#opti-back').getBoundingClientRect().right));
    await page.locator('#rr-tools [aria-hidden=true]').click();
    assert.equal(await tabs.locator('button.active[aria-pressed=true]').getAttribute('id'), 'rr-tools');
    assert(await page.locator('#rr-main-panel').isHidden());
    const install=page.locator('.rr-actions button').first();
    await page.waitForSelector('#rr-device.rr-warning');
    assert(await install.isDisabled());
    await page.evaluate(()=>{window.testGpu=3;});
    await page.locator('#rr-refresh').click();
    await page.waitForSelector('.rr-actions button:enabled');
    assert.match(await page.locator('#rr-cards').innerText(),/v2.0.1/);
    assert.equal(await page.locator('#rr-cards').getByText(/GitHub/).count(),0);
    for(const stem of ["openrr-amd","OtterRR"]) {
      assert((await page.locator("#rr-cards").innerText()).includes("└─ "+stem+".ini"));
    }
    await page.evaluate(()=>{window.openRR='v0.1.8';});
    await page.locator('#rr-refresh').click();
    await page.locator('.rr-actions').getByText('Обновить',{exact:true}).waitFor();
    await page.setViewportSize({width:1500,height:1000});
    await page.waitForTimeout(300);
    if(process.env.CGS_RR_SHOT) await page.locator('#opti-workspace').screenshot({path:process.env.CGS_RR_SHOT});
    await install.click();
    await page.waitForFunction(()=>window.openRR==='v0.2.0');
    assert.deepEqual(await page.evaluate(()=>window.rrRequest),{exe:'C:/Games/Vulkan/game.exe',tool:'openrr',remove:false});
    assert(await page.locator('.rr-card').last().locator('.rr-actions button').isDisabled());
    await page.locator('.rr-actions .uninstall-button').click();
    await page.waitForFunction(()=>window.openRR===null);
    await page.locator('#rr-main').click();
    assert.equal(await tabs.locator('button.active[aria-pressed=true]').getAttribute('id'), 'rr-main');
    assert(await page.locator('#rr-panel').isHidden());
    await page.locator('#opti-back').click();
  }
  await page.locator('#opti-game-list .dlc-library-game').filter({hasText:'Current'}).first().click();
  await page.locator('#unity-pack').waitFor();
  for(const sel of ['#rr-tools','#opti-addons-panel','.opti-profiles-panel']) assert(await page.locator(sel).isHidden());
  assert.deepEqual(await fgOptions(), [['upscaler'],['dlssg'],['MFGUnlocker']]);
  assert.equal(await page.locator('#opti-fg-input').inputValue(),'plugin');
  assert.equal(await page.locator('#opti-fg-input option:checked[hidden]:disabled').count(),1);
  await page.selectOption('#opti-fg-input','upscaler');
  await page.selectOption('#opti-fg-output','dlssg');
  await page.selectOption('#opti-fg-nvgx','MFGUnlocker');
  await page.waitForFunction(()=>window.fgChanges?.length===3);
  assert.deepEqual(await page.evaluate(()=>window.fgChanges),[['fgInput','upscaler'],['fgOutput','dlssg'],['fgNvgx','MFGUnlocker']]);
  await page.locator('#opti-back').click();
  await page.locator('#opti-game-list .dlc-library-game').filter({hasText:'Absent'}).first().click();
  await page.locator('#scene-install').waitFor();
  assert(await page.locator('.opti-profiles-panel').isHidden());
  await page.locator('#scene-install').click();
  await page.locator('#scene-install').filter({hasText:'v1.8.10'}).waitFor();
  if (releasesFirst) {
    await page.locator('#scene-install').click();
    await page.locator('#scene-description').filter({hasText:'v1.8.10'}).waitFor();
  }
  assert.deepEqual(await page.evaluate(()=>window.scene),{exe:'C:/Games/Absent/game.exe',proxy:'dxgi.dll'});
  await page.locator('#opti-back').click();
  assert.equal(await page.locator('.opti-update-badge').count(), releasesFirst ? 3 : 5);
  await update.click();
  await update.waitFor({state:'hidden'});
  assert.deepEqual(await page.evaluate(()=>window.sceneUpdates),['C:/Games/Absent/game.exe']);
  assert.deepEqual(await page.evaluate(()=>window.installs), [
    ['C:/Games/Vulkan','optiscaler_install','nightly-20261213'],
    ['C:/Games/Vulkan','optiscaler_install_xefg','2'],
    ['C:/Games/Base','optiscaler_install','nightly-20261213'],
    ['C:/Games/Both','optiscaler_install','nightly-20261213'],
    ['C:/Games/Both','optiscaler_install_xefg','2'],
    ...(!releasesFirst ? [['C:/Games/Current','optiscaler_install','nightly-20261213']]:[]),
  ]);
  assert.equal(await page.locator('.opti-update-badge').count(), 0);
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const browser = await chromium.launch({executablePath:process.env.CGS_BROWSER});
  try {
    await check(browser,true);
    await check(browser,false);
    console.log('OptiScaler: Vulkan note, both scan orders, selective batch updates passed');
  } finally { await browser.close(); }
})().catch(err=>{console.error(err);process.exitCode=1;});
