const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const http = require('node:http');
const {chromium} = require('playwright');
(async () => {
  const root = path.resolve(__dirname, '../ui');
  const server = http.createServer(async (req, res) => {
    const file = path.resolve(root, req.url.split('?')[0].replace(/^\/+/, '') || 'index.html');
    if (!file.startsWith(root + path.sep)) return res.writeHead(403).end();
    try { res.setHeader('Content-Type', {'.html':'text/html', '.js':'text/javascript', '.css':'text/css', '.svg':'image/svg+xml', '.webp':'image/webp'}[path.extname(file)] || 'application/octet-stream'); res.end(await fs.readFile(file)); }
    catch { res.writeHead(404).end(); }
  });
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  let browser;
  try {
    browser = await chromium.launch({headless:true, executablePath:process.env.CGS_BROWSER});
    const page = await browser.newPage({viewport:{width:1500,height:1000},timezoneId:'Asia/Irkutsk'});
    page.setDefaultTimeout(10000);
    const errors = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.route('https://**/*', r => r.abort());
    await page.addInitScript(() => {
      localStorage.setItem('cgs-language', 'en');
      window.__TAURI__ = {event:{listen:async()=>()=>{}},core:{invoke:async name => {
        if(name==='platform_info')return{os:'windows',windows:true,windowsOnlyModules:[]};
        if(name==='list_games')return{games:[],selected_id:null};
        if(name==='get_app_status')return{games_count:0,admin:false,game_running:false};
        if(name==='check_for_update')return{available:false,currentVersion:'5.6.4',latestVersion:'5.6.4'};
        if(name==='local_cloud_status')return{enabled:false,eligibleApps:[]};
        if(name==='files_catalog')return{files:[{name:'Glacier',pinned:true,build:'1.0',url:'https://example.test/glacier.zip'}]};
        if(name==='scan_save_locations')return [
          {label:'Glacier',path:'C:/Games/Glacier/Saved',category:'Steam',fileCount:4,totalBytes:9000}
        ];
        if(name==='scan_installed_steam_games')return{
          games:['Glacier','Northern Lights'].map((title,i)=>({
            appid:100+i,name:title,gameDir:'C:/Games/'+title,headerImage:'./assets/winter/range.webp'
          })),libraries:[],warnings:[]
        };
        if(name==='optiscaler_scan_launchers')return [];
        if(name==='optiscaler_scan_badges')return ['Glacier','Northern Lights'].map(title=>({
          gameDir:'C:/Games/'+title,installed:true,version:'nightly-20261212',proxyDll:'winmm.dll',
          upscalers:['DLSS','FSR','XeSS'],isVulkan:true
        }));
        if(name==='optiscaler_get_quick_action')return{mode:'backup_saves'};
        if(name==='optiscaler_run_quick_action')return{success:true,title:'Backup complete'};
        return{};
      }}};
    });
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    await page.waitForFunction(()=>window.cgsPersonalization && document.querySelector('#mascot-pet svg'));
    assert.equal(await page.locator('html').getAttribute('data-ui-holiday'), 'on');
    assert.match(await page.locator('.holiday-season').innerText(), /Winter edition/i);
    assert.equal(await page.locator('.holiday-garland, .holiday-ornaments').count(),0);
    await page.evaluate(async () => {
      for (const asset of ['crystal.svg','glacier.webp','drift.webp','rim.webp','range.webp','lodge.webp','spruce.webp']) {
        const image = new Image();
        image.src = './assets/winter/' + asset;
        await image.decode();
      }
    });
    await page.waitForFunction(()=>{
      const c=document.querySelector('.holiday-snow');
      return c.getContext('2d').getImageData(0,0,c.width,c.height).data.some((n,i)=>i%4===3&&n>0);
    });
    const branch = () => page.locator('.page-topbar').evaluate(el=>getComputedStyle(el,'::after').backgroundImage);
    assert.match(await branch(), /spruce\.webp/);
    await page.locator('.nav-item[data-view="settings"]').click();
    const level = name => page.locator('[data-snowfall-choice="'+name+'"]');
    assert.equal(await level('normal').getAttribute('aria-pressed'),'true');
    assert.equal(await page.locator('#snowfall-label').innerText(),'Snowfall');
    await level('off').click();
    assert.equal(await page.locator('html').getAttribute('data-ui-motion'),'on');
    assert.equal(await page.locator('.holiday-snow').isVisible(),false);
    assert.equal(await page.locator('.holiday-snow').evaluate(el=>el.width),0);
    assert.equal(await page.locator('.holiday-season').isVisible(),true);
    await level('light').click();
    await page.reload();
    await page.locator('.nav-item[data-view="settings"]').click();
    assert.equal(await level('light').getAttribute('aria-pressed'),'true');
    assert.equal(await page.locator('html').getAttribute('data-ui-snowfall'),'light');
    await level('heavy').focus();
    await page.keyboard.press('Space');
    assert.equal(await level('heavy').getAttribute('aria-pressed'),'true');
    await page.waitForFunction(()=>document.querySelector('.holiday-snow').width > 0);
    await page.locator('#reset-appearance').click();
    assert.equal(await level('normal').getAttribute('aria-pressed'),'true');
    await page.locator('.nav-item[data-view="home"]').click();
    for (const theme of ['graphite','white','arctic']) {
      await page.evaluate(theme=>cgsPersonalization.set({theme}),theme);
      const box=await page.locator('.holiday-season').boundingBox();
      assert.ok(box.x+box.width<=1501);
      assert.match(await page.locator('.hero-artwork').evaluate(el=>getComputedStyle(el).backgroundImage),/glacier\.webp/);
      assert.match(await page.locator('.module-card').first().evaluate(el=>getComputedStyle(el,'::after').borderImageSource),/rim\.webp/);
      const last = await page.locator('.module-card').last().boundingBox();
      assert.ok(last.y + last.height <= 1000);
      if (theme==='white') {
        for (const selector of ['.hero-copy h2','.hero-copy p']) {
          const color = await page.locator(selector).evaluate(el=>getComputedStyle(el).color);
          assert.ok(Math.min(...color.match(/\d+/g).map(Number)) > 165, 'Light text on the night banner');
        }
      }
      await page.screenshot({path:path.resolve(__dirname,`../build/holiday-${theme}.png`)});
    }
    // Sample the empty area across the inner edge of the nine-slice rim.
    // The glass gradient should be smooth even with the winter overlay.
    await page.evaluate(()=>cgsPersonalization.set({theme:'glass',motion:false}));
    await page.locator('.nav-item[data-view="settings"]').click();
    assert.ok(await page.locator('.snow-paused').isVisible());
    const glass = await page.locator('.appearance-card').screenshot();
    const seam = await page.evaluate(async png=>{
      const img = new Image();
      img.src = 'data:image/png;base64,' + png;
      await img.decode();
      const canvas = document.createElement('canvas');
      canvas.width = img.width;
      canvas.height = img.height;
      const ctx = canvas.getContext('2d');
      ctx.drawImage(img, 0, 0);
      const strip = ctx.getImageData(Math.floor(img.width / 2), 24, 32, 6).data;
      const row = y => strip.slice(y * 128, (y + 1) * 128).reduce((sum,v,i)=>sum+(i%4===3 ? 0 : v),0) / 96;
      return Math.abs(row(1)-row(4));
    },glass.toString('base64'));
    assert.ok(seam < 2, 'Frost darkens the glass panel border by ' + seam);
    // Opaque action surfaces must survive both the landscape and hover.
    const opaque = async selector => {
      const style = await page.locator(selector).evaluate(el=>{
        const css = getComputedStyle(el);
        const ctx = document.createElement('canvas').getContext('2d');
        ctx.fillStyle = css.backgroundColor;
        ctx.fillRect(0,0,1,1);
        return [ctx.getImageData(0,0,1,1).data[3],css.opacity];
      });
      assert.deepEqual(style,[255,'1'],selector);
    };
    assert.equal(await page.locator('#view-fix .intro-art').count(),0);
    await page.locator('.nav-item[data-view="files"]').click();
    const featured=page.locator('.file-card.featured').first();
    await featured.waitFor();
    for (const theme of ['glass','obsidian','graphite','white']) {
      await page.evaluate(theme=>cgsPersonalization.set({theme}),theme);
      for (const selector of ['#hv-help-button','#hv-add-game','#ac-scan-button','#ac-remove-all',
        '#vbs-scan-button','#vbs-enable-button','#vbs-disable-button','#dlc-library-scan',
        '#opti-library-scan','#scan-saves-button','#lua-restart-button','.files-hero-stats',
        '.file-card.featured .file-download']) await opaque(selector);
      const surface = selector => page.locator(selector).evaluate(el=>{
        const s = getComputedStyle(el);
        return [s.backgroundColor,s.backgroundImage,s.borderColor,s.color,s.minHeight,s.fontSize,s.gap];
      });
      const reference = await surface('#opti-library-folder');
      for (const selector of ['#scan-saves-button','#lua-restart-button','#opti-library-scan','#dlc-library-scan']) {
        assert.deepEqual(await surface(selector),reference,selector+' should match the library button in '+theme);
      }
      assert.deepEqual((await surface('.files-hero-stats')).slice(0,3),reference.slice(0,3));
      assert.match(await page.locator('.ac-stats').evaluate(el=>getComputedStyle(el,'::after').borderImageSource),/rim\.webp/);
      assert.ok(await page.locator('.ac-stats article').evaluateAll(cells=>cells.length===3 &&
        cells.every(el=>getComputedStyle(el,'::after').content==='none' && getComputedStyle(el).boxShadow==='none')));
      assert.equal(await featured.evaluate(el=>getComputedStyle(el).backgroundImage),
        await page.locator('.save-stat').first().evaluate(el=>getComputedStyle(el).backgroundImage));
    }
    await page.locator('.nav-item[data-view="dlc"]').click();
    await page.locator('#dlc-library-scan').hover();
    await opaque('#dlc-library-scan');
    await page.evaluate(()=>cgsPersonalization.set({theme:'arctic',motion:true}));
    await page.locator('.nav-item[data-view="home"]').click();
    await page.locator('.module-card[data-open-view="optiscaler"]').click();
    const cards=page.locator('#opti-game-list .dlc-library-game');
    await cards.last().waitFor();
    assert.equal(await cards.count(),2);
    const rim=()=>cards.first().evaluate(el=>getComputedStyle(el,'::after').borderImageSource);
    assert.match(await rim(),/rim\.webp/);
    assert.equal(await cards.first().evaluate(el=>getComputedStyle(el,'::after').pointerEvents),'none');
    assert.ok(await cards.evaluateAll(([first,last])=>first.offsetTop===last.offsetTop));
    await page.locator('#opti-library-search').fill('Northern');
    await page.waitForFunction(()=>document.querySelectorAll('#opti-game-list .dlc-library-game').length===1);
    assert.match(await cards.first().innerText(),/Northern Lights/);
    assert.match(await rim(),/rim\.webp/);
    await page.setViewportSize({width:1080,height:700});
    await page.evaluate(()=>cgsPersonalization.set({theme:'white',scale:125}));
    assert.ok(await cards.first().evaluate(el=>el.scrollWidth<=el.clientWidth));
    await page.locator('.opti-launcher-group-head').click();
    assert.equal(await cards.first().isVisible(),false);
    await page.locator('.opti-launcher-group-head').click();
    await page.evaluate(()=>cgsPersonalization.set({holiday:false}));
    assert.equal(await rim(),'none');
    await page.evaluate(()=>cgsPersonalization.set({theme:'arctic',holiday:true,scale:100}));
    await page.setViewportSize({width:1500,height:1000});
    await page.locator('.nav-item[data-view="home"]').click();
    await page.locator('.module-card[data-open-view="saves"]').click();
    assert.equal(await page.locator('#view-saves').isVisible(),true);
    const emptyScene = () => page.locator('#save-empty').evaluate(el=>getComputedStyle(el).backgroundImage);
    assert.match(await emptyScene(),/lodge\.webp/);
    await page.locator('#scan-saves-button').click();
    await page.locator('.save-location input').uncheck();
    assert.equal(await page.locator('#save-empty').isVisible(),false);
    assert.equal(await page.locator('.save-location input').isChecked(),false);
    await page.locator('.nav-item[data-view="dlc"]').click();
    await page.locator('#dlc-library-scan').click();
    const secondaryCard = page.locator('#dlc-game-list .dlc-library-game').first();
    await secondaryCard.waitFor();
    assert.match(await secondaryCard.evaluate(el=>getComputedStyle(el,'::after').borderImageSource),/rim\.webp/);
    await page.locator('#dlc-library-search').fill('Missing');
    await page.locator('#dlc-library-empty').waitFor();
    assert.match(await page.locator('#dlc-library-empty').evaluate(el=>getComputedStyle(el).backgroundImage),/lodge\.webp/);
    await page.locator('.nav-item[data-view="home"]').click();
    await page.evaluate(()=>cgsPersonalization.set({contrast:'high'}));
    assert.equal(await page.locator('.holiday-snow').isVisible(),false);
    assert.equal(await page.locator('.module-card').first().evaluate(el=>getComputedStyle(el,'::after').borderImageSource),'none');
    assert.equal(await branch(),'none');
    assert.doesNotMatch(await emptyScene(),/lodge\.webp/);
    await page.evaluate(()=>cgsPersonalization.set({holiday:false,contrast:'normal'}));
    assert.equal(await page.locator('.holiday-season').isVisible(),false);
    assert.equal(await page.locator('.hero-artwork img').isVisible(),true);
    await page.locator('.nav-item[data-view="settings"]').click();
    assert.equal(await page.locator('.snow-setting').isVisible(),false);
    await page.reload();
    assert.equal(await page.locator('html').getAttribute('data-ui-holiday'),'off');
    await page.evaluate(()=>cgsPersonalization.set({holiday:true,motion:false}));
    assert.equal(await page.locator('.holiday-snow').isVisible(),false);
    assert.equal(await page.locator('.holiday-season').isVisible(),true);
    await page.evaluate(()=>cgsPersonalization.set({motion:true,scale:125,sidebar:'icons'}));
    await page.emulateMedia({reducedMotion:'reduce'});
    assert.equal(await page.locator('.holiday-snow').isVisible(),false);
    await page.evaluate(()=>cgsI18n.setLanguage('ru'));
    assert.match(await page.locator('.holiday-season').innerText(),/Новогодний сезон/i);
    await page.setViewportSize({width:1080,height:700});
    await page.locator('.nav-item[data-view="settings"]').click();
    assert.equal(await page.locator('#snowfall-label').innerText(),'Снегопад');
    assert.equal(await page.locator('.snow-paused').isVisible(),true);
    assert.ok(await page.locator('.holiday-options').evaluate(el=>el.scrollWidth<=el.clientWidth));
    await page.evaluate(()=>cgsPersonalization.set({sidebar:'full'}));
    await page.locator('.nav-item[data-view="saves"]').click();
    const title = await page.locator('#page-title').boundingBox();
    const badge = await page.locator('.holiday-season').boundingBox();
    assert.ok(title.x + title.width <= badge.x);
    for (const [date,label] of [
      ['2030-12-11','21 день до Нового года'], ['2030-12-18','14 дней до Нового года'],
      ['2030-12-30','2 дня до Нового года'], ['2030-12-31','1 день до Нового года'],
      ['2031-01-01','С Новым годом!'], ['2031-01-08','']
    ]) {
      await page.clock.setFixedTime(new Date(date+'T12:00:00+08:00'));
      await page.evaluate(()=>window.dispatchEvent(new Event('cgs:language-changed')));
      assert.equal(await page.locator('.holiday-greeting').textContent(),label);
      assert.match(await page.locator('.holiday-season').innerText(),/2031/);
    }
    await page.setViewportSize({width:500,height:385});
    await page.goto(`http://127.0.0.1:${server.address().port}/opti-quick.html`);
    await page.locator('#done-btn').waitFor();
    assert.match(await page.locator('.quick-card').evaluate(el=>getComputedStyle(el,'::after').borderImageSource),/rim\.webp/);
    const done = await page.locator('#done-btn').boundingBox();
    assert.ok(done.y + done.height <= 385 && done.x + done.width <= 500);
    assert.deepEqual(errors,[]);
    console.log('Holiday: themes, snow, OptiScaler library, persistence, scale, language and reduced motion passed');
  } finally { await browser?.close(); server.close(); }
})().catch(e=>{console.error(e);process.exitCode=1;});
