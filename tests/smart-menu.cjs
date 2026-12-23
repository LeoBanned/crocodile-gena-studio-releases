const assert = require("node:assert/strict");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright");

async function check(browser, id) {
  const page = await browser.newPage({ viewport: { width: 354, height: 518 } });
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.addInitScript(id => {
    window.calls = [];
    let scanned = false;
    window.__TAURI__ = {
      event: { listen: async (name, fn) => {
        if (name !== "optiscaler:progress") throw Error(name);
        window.progressEvent = fn;
        return () => { window.progressEvent = null; };
      } },
      core: { invoke: async (cmd, args) => {
        calls.push([cmd, args]);
        if (cmd === "smart_height") return;
        if (cmd === "smart_action" && id==="dashboard") return;
        if (cmd === "optiscaler_fg_change") return "";
        if (cmd === "optiscaler_scene_latest") return 'v1.9.0';
        if (cmd === "smart_info") {
          if(id==="sceneUpdate")return {name:"Game",engine:"Standard",exe:"C:/Games/Test/Game.exe",resolved:"C:/Games/Test",tags:[],installed:true,sceneInstalled:true,fgConfig:{fgInput:"plugin"},version:"Scene Feed v1.8.1",actions:["update","uninstall"]};
          if(id==="scene")return {name:"Game",engine:"Standard",exe:"C:/Games/Test/Game.exe",resolved:"C:/Games/Test",tags:[],installed:false,actions:["sceneFeed"]};
          if (id==="unity" || id==="fg") return {name:"Test Unity",engine:"Unity",exe:"C:/Games/Test/Game.exe",
            resolved:"C:/Games/Test",tags:[],installed:id==="fg",managed:true,proxy:"dxgi.dll",
            fgConfig:{fgInput:"auto",fgOutput:"auto",fgNvgx:"auto"},
            actions:id==="fg"?["update","uninstall"]:["noFg","withFg"]};
          if(id==="dashboard") return {name:"Silver Palace",engine:"Unreal Engine",exe:"C:/Games/Silver Palace/SilverPalace/Binaries/Win64/SilverPalaceClient-Win64-Shipping.exe",
            resolved:"C:/Games/Silver Palace",tags:["DLSS","FSR","XeSS"],installed:true,managed:true,disabled:false,fgConfig:{fgInput:"upscaler"},
            version:"nightly-20261218",proxy:"winmm.dll",fps:false,overlay:true,actions:["update","uninstall","backupSaves","openGameDir","hvAdd"]};
          if(id==="restore") return {name:"Titanfall 2",exe:"C:/Games/Test/Game.exe",resolved:"C:/Games/Test",
            tags:[],installed:false,actions:["hvAdd","backupSaves"],backups:Array.from({length:5},(_,i)=>({
              path:"C:/backups/"+i+".zip",date:1797140092-i*86400,count:6,size:1024000}))};
          if(id==="hvFolder") return {name:"Titanfall 2",exe:"E:/Games/Titanfall 2/Titanfall2.exe",
            resolved:"E:/Games/Titanfall 2",tags:[],fg:"unknown",installed:false,actions:["hvAdd","backupSaves"]};
          if(id==="folder") return {name:"DREADMOOR",folder:true,exe:"C:/Games/Test/Game.exe",resolved:"C:/Games/Test",
            tags:["DLSS","FSR","XeSS"],fg:"other",installed:false,actions:["withFg","noFg","backupSaves"]};
          const actions = scanned || id==="rr" ? ["backupSaves"] : [id];
          scanned = true;
          return { name:"Test Game", exe:"C:/Games/Test/Game.exe", resolved:"C:/Games/Test",
            tags:["DLSS"], fg:id==="withFg"?"dlssG":id==="noFg"?"upscalerOnly":"unknown", installed:["rr","update","uninstall"].includes(id), actions };
        }
        if(cmd==="pick_save_restore_archive") return null;
        if(cmd==="smart_restore"){
          if(args.action==="preview") return {token:"checked",size:1200000,date:1797140092,count:6,replace:4,folders:["C:/Users/Test/Documents/Respawn/Titanfall2"]};
          return {token:"revert",backup:"C:/Users/Test/AppData/Local/CrocodileGenaStudio/save-restore-backups/Titanfall 2/safety",count:6};
        }
        if(cmd==="rr_latest") return args.tool==="openrr"?"v0.2.0":"v2.0.1";
        if(cmd==="rr_status") return {gpu:["AMD Radeon"],rdna:window.rdna,ready:true,
          tools:["openrr","otterrr"].map(id=>({id,active:id===window.activeRR,version:id===window.activeRR?"v0.1":null}))};
        if(cmd==="smart_rr_apply") {
          window.activeRR=args.remove?null:args.tool;
          return new Promise(resolve=>{window.finish=resolve;});
        }
        if (cmd === "smart_operation") return new Promise(resolve => { window.finish = resolve; });
        if (cmd === "close_window") return;
        if (cmd === "game_artwork") return null;
        throw Error(cmd);
      } }
    };
  }, id);
  await page.goto(pathToFileURL(path.resolve(__dirname, "../ui/smart-menu.html")).href);
  if(id==="sceneUpdate"){
    await page.getByText("Обновить Scene Feed до v1.9.0").waitFor();
    assert.doesNotMatch(await page.locator("main").innerText(),/Генерация кадров/);
    await page.getByText("Обновить Scene Feed до v1.9.0").click();
    await page.waitForFunction(()=>calls.some(([cmd,args])=>cmd==="smart_operation" && args.id==="update"));
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  if(id==="scene"){
    await page.getByText("Установить Scene Feed").click();
    assert.match(await page.locator("main").innerText(),/Plugin → DLSS-G → MFGUnlocker/);
    await page.getByText("Установить",{exact:true}).click();
    await page.waitForFunction(()=>calls.some(([cmd,args])=>cmd==="smart_operation" && args.id==="sceneFeed"));
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  if(id==="unity" || id==="fg") {
    const main=page.locator("main");
    await main.locator("button").first().waitFor();
    assert.doesNotMatch(await main.innerText(),/Инструменты|без FG|с FG/);
    if(id==="unity"){
      await page.getByText("Установить комплект Unity").click();
      assert.match(await main.innerText(), /UnityUpscalerBridge \+ MFGUnlocker \+ dlssg-to-xefg/);
    } else {
      assert.doesNotMatch(await main.innerText(),/Генерация кадров/);
      assert.doesNotMatch(await main.innerText(),/Проверить файлы/);
    }
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  if(id==="dashboard"){
    const sw=page.getByRole("switch",{name:"OptiScaler"});
    await sw.waitFor();
    await page.getByText("Генерация кадров",{exact:true}).waitFor();
    assert.equal(await page.getByText("Проверить файлы").count(),0);
    if(process.env.CGS_MENU_SHOTS){
      await page.waitForTimeout(350);
      const height=await page.evaluate(()=>calls.filter(([cmd])=>cmd==="smart_height").at(-1)[1].height);
      await page.setViewportSize({width:354,height:Math.min(height,620)});
      await page.screenshot({path:path.join(process.env.CGS_MENU_SHOTS,"dashboard.png")});
    }
    await sw.click();
    assert.equal(await sw.getAttribute("aria-checked"),"false");
    await sw.click();
    assert.doesNotMatch(await page.locator("main").innerText(),/Быстрые настройки|Диагностика|Информация об игре/);
    const open=page.getByRole("button",{name:"Открыть папку игры"});
    assert.equal(await open.evaluate(el=>el.previousElementSibling.textContent),"Сохранения");
    await open.click();
    await page.waitForFunction(()=>calls.some(([cmd])=>cmd==="close_window"));
    assert.deepEqual(await page.evaluate(()=>calls.filter(([cmd])=>cmd==="smart_action").map(([,args])=>args.id)),["disable","enable","openGameDir"]);
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  if(id==="restore"){
    const shot=async(name)=>{
      if(!process.env.CGS_MENU_SHOTS) return;
      await page.waitForTimeout(300);
      await page.screenshot({path:path.join(process.env.CGS_MENU_SHOTS,name+".png")});
    };
    await page.getByText("Сохранения",{exact:true}).click();
    const back=page.getByRole("button",{name:"Назад"});
    await back.hover();
    const gap=await back.evaluate(el=>el.nextElementSibling.getBoundingClientRect().top-el.getBoundingClientRect().bottom);
    assert(gap>=8, "Back and backup buttons need distinct borders");
    await shot("saves-menu");
    await page.getByText(/Восстановить сейвы/).click();
    assert.equal(await page.locator(".restore-entry").count(),5);
    await shot("restore-list");
    await page.getByText("Выбрать другой ZIP").click();
    await page.locator(".restore-entry").first().click();
    await page.getByText(/Архив проверен/).waitFor();
    await shot("restore-preview");
    const callsMade=()=>page.evaluate(()=>calls.filter(([cmd])=>cmd==="smart_restore").map(([,args])=>[args.action,args.value]));
    assert.deepEqual(await callsMade(),[["preview","C:/backups/0.zip"]]);
    await page.locator("main button.primary").click();
    await page.getByText("Отменить восстановление").waitFor();
    await shot("restore-success");
    await page.getByText("Отменить восстановление").click();
    await page.getByText("Восстановление отменено").waitFor();
    assert.deepEqual(await callsMade(),[["preview","C:/backups/0.zip"],["restore","checked"],["undo","revert"]]);
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  assert.equal(await page.locator(".restore-count").count(),0);
  if(id==="hvFolder") {
    await page.getByText("Добавить в Гипервизор",{exact:true}).click();
    await page.waitForFunction(()=>window.finish);
    assert.deepEqual(await page.evaluate(()=>calls.filter(([cmd])=>cmd==="smart_operation")),
      [["smart_operation",{id:"hvAdd",resolved:"E:/Games/Titanfall 2",exe:"E:/Games/Titanfall 2/Titanfall2.exe"}]]);
    await page.evaluate(()=>finish({success:true,title:"Игра добавлена в Гипервизор"}));
    await page.locator("#return").waitFor();
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  if(id==="folder") {
    assert.match(await page.locator(".suggested").innerText(),/без FG/);
    await page.getByText("Сохранения",{exact:true}).click();
    await page.getByText("Сделать бэкап сейвов").click();
    await page.waitForFunction(()=>window.finish);
    assert.deepEqual(await page.evaluate(()=>calls.filter(([cmd])=>cmd.startsWith("smart_") && !["smart_info","smart_height"].includes(cmd))),
      [["smart_operation",{id:"backupSaves",resolved:"C:/Games/Test",exe:"C:/Games/Test/Game.exe"}]]);
    await page.evaluate(()=>finish({success:true,title:"Готово",revealPath:"C:/archive.zip"}));
    await page.getByText("Показать архив").waitFor();
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  if(id==="rr") {
    await page.getByText("Инструменты",{exact:true}).click();
    await page.getByText(/v2.0.1/).waitFor();
    assert.equal(await page.locator(".rr-box button:enabled").count(),0);
    await page.evaluate(()=>window.rdna=3);
    await page.getByText("Проверить обновления").click();
    const cards=page.locator(".rr-box");
    for (const [tool,remove] of [["openrr",false],["openrr",false],["openrr",true],["otterrr",false]]) {
      const card=tool==="openrr"?cards.first():cards.last();
      await card.locator(remove?".danger":".primary").click();
      if(remove) await page.getByText("Да, удалить").click();
      await page.waitForFunction(()=>window.finish);
      assert.deepEqual(await page.evaluate(()=>calls.filter(([cmd])=>cmd==="smart_rr_apply").at(-1)[1]),
        {tool,remove,resolved:"C:/Games/Test",exe:"C:/Games/Test/Game.exe"});
      await page.evaluate(()=>{window.dispatchEvent(new Event("blur"));finish();window.finish=null;});
      await page.getByText("Инструменты",{exact:true}).click();
      await page.getByText(/v2.0.1/).waitFor();
      if(!remove) assert(await (tool==="openrr"?cards.last():cards.first()).locator("button").isDisabled());
    }
    await page.getByText("Назад").click();
    await page.getByText("Сохранения",{exact:true}).waitFor();
    assert(!await page.evaluate(()=>calls.some(([cmd])=>cmd==="close_window" || cmd==="smart_action")));
    assert.deepEqual(errors,[]);
    await page.close();
    return;
  }
  await page.locator("main button").first().waitFor();
  assert.doesNotMatch(await page.locator("main").innerText(),/Открыть папку сохранений|Открыть папку игры|Открыть OptiScaler\.ini/);
  assert.equal(await page.locator(".suggested").count(), ["noFg","withFg"].includes(id)?1:0);
  if(id==="noFg") assert.match(await page.locator(".suggested").innerText(),/без FG/);
  if(id==="backupSaves"){
    await page.getByText("Сохранения",{exact:true}).click();
    await page.getByText("Сделать бэкап сейвов").click();
  } else if(id==="uninstall"){
    await page.getByText("Удалить OptiScaler",{exact:true}).click();
  } else if(id==="hvAdd") await page.getByText("Добавить в Гипервизор").click();
  else await page.locator("main .primary").first().click();
  if (["withFg", "noFg", "uninstall"].includes(id)) {
    assert.equal(await page.evaluate(() => calls.some(([cmd]) => cmd === "smart_operation")), false);
    await page.locator("main .primary,main .danger").click();
  }
  await page.waitForFunction(() => window.finish);
  await page.evaluate(() => {
    window.dispatchEvent(new Event("blur"));
    progressEvent({payload:{phase:"download",message:"Загрузка компонентов…",downloaded:5242880,
      total:10485760,percent:50,speedBps:1048576}});
  });
  await page.keyboard.press("Escape");
  assert.equal(await page.locator(".percent").textContent(),"50%");
  assert.equal(await page.locator("progress").getAttribute("value"), "50");
  assert.equal(await page.locator("#close").isDisabled(), true);
  assert.equal(await page.locator("#studio").isDisabled(), true);
  if (process.env.CGS_MENU_SHOTS && id === "withFg")
    await page.screenshot({path:path.join(process.env.CGS_MENU_SHOTS,"progress.png")});
  await page.evaluate(id => finish(id === "update" ? {success:false,title:"Ошибка",error:"Тест ошибки"}
    : {success:true,title:"Готово",rows:[{label:"Профиль",value:id,updated:true}],installDir:"C:/Games/Test",
       revealPath:id==="backupSaves"?"C:/archive.zip":null}),id);
  await page.locator("#return").waitFor();
  assert(await page.locator("#return").evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
  assert.equal(await page.locator("#close").isEnabled(),true);
  assert.equal(await page.evaluate(() => window.progressEvent), null);
  assert.equal(await page.locator(".completed").count(),id==="update"?0:1);
  assert(await page.evaluate(()=>calls.some(([cmd,args])=>cmd==="smart_height" && args.height>200)));
  if (id === "update") assert.equal(await page.locator(".failure").innerText(), "Тест ошибки");
  if (id === "backupSaves") assert.equal(await page.locator("main button").count(),1);
  await page.locator("#return").click();
  await page.getByText("Сохранения",{exact:true}).waitFor();
  const ops = await page.evaluate(() => calls.filter(([cmd]) => !["game_artwork","smart_info","smart_height"].includes(cmd)));
  assert.deepEqual(ops,[["smart_operation",{id,resolved:"C:/Games/Test",exe:"C:/Games/Test/Game.exe"}]]);
  assert.deepEqual(errors,[]);
  await page.close();
}

(async () => {
  const browser = await chromium.launch({executablePath:process.env.CGS_BROWSER});
  try {
    for(const id of ["sceneUpdate","scene","unity","fg","dashboard","restore","hvFolder","folder","rr","withFg","noFg","update","uninstall","backupSaves","hvAdd"]) {
      await check(browser,id);
      console.log(id,"OK");
    }
  } finally { await browser.close(); }
})().catch(err=>{console.error(err);process.exitCode=1;});
