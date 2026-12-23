(() => {
  const $ = sel => document.querySelector(sel);
  const invoke = window.__TAURI__.core.invoke;
  const en = localStorage.getItem("cgs-language") === "en";
  const t = (ru, eng) => en ? eng : ru;
  document.documentElement.lang = en ? "en" : "ru";
  let prefs = {};
  try { prefs = JSON.parse(localStorage.getItem("cgs-personalization-v1")) || {}; } catch {}
  document.documentElement.classList.toggle("plain", prefs.holiday === false);
  document.documentElement.classList.toggle("still", prefs.motion === false);
  if (prefs.holiday !== false && prefs.motion !== false && prefs.snowfall !== "off" &&
      !matchMedia("(prefers-reduced-motion: reduce)").matches) {
    for (let i=0;i<19;i++) {
      const flake = document.createElement("i");
      flake.style.left = Math.random()*100+"%";
      flake.style.animationDuration = (4+Math.random()*5)+"s";
      flake.style.animationDelay = -Math.random()*9+"s";
      $("section").insertBefore(flake, $("section div"));
    }
  }
  if(window.menuOrigin) document.documentElement.style.setProperty("--origin",window.menuOrigin);
  const motion=prefs.motion!==false && !matchMedia("(prefers-reduced-motion: reduce)").matches;
  $("header").addEventListener("mousedown",e=>{
    if(e.button===0 && !e.target.closest("button")) invoke("start_dragging_window").catch(()=>{});
  });

  // Measure the natural menu height; Rust clamps it to the monitor work area.
  let resizeFrame, lastHeight;
  function fitMenu() {
    clearTimeout(resizeFrame);
    resizeFrame=setTimeout(()=>{
      if(!info && !$("#status").classList.contains("warn")) return;
      const main=$("main");
      const height=Math.ceil(main.offsetTop+main.scrollHeight+$("footer").offsetHeight+2);
      if(height!==lastHeight) {
        lastHeight=height;
        invoke("smart_height",{height}).catch(()=>{lastHeight=null;});
      }
    });
  }
  new MutationObserver(fitMenu).observe(document.body,{childList:true,subtree:true,characterData:true});
  function page(back=false) {
    const main=$("main");
    main.replaceChildren();
    main.scrollTop=0;
    if(motion) {
      main.getAnimations().forEach(a=>a.cancel());
      main.animate([{opacity:.25,transform:"translateX("+(back?-12:12)+"px)"},{opacity:1,transform:"none"}],
        {duration:185,easing:"cubic-bezier(.2,.8,.25,1)"});
    }
  }

  const icons = {
    restore:"M3 11a9 9 0 1 1 2 7M3 5v6h6M12 7v5l4 2",
    fgSettings:"M3 6h6m4 0h8M3 12h12m4 0h2M3 18h3m4 0h11M9 4h4v4H9zM15 10h4v4h-4zM6 16h4v4H6z",
    tools:"M4 5h16v14H4zM8 5V2h8v3M4 11h16M10 10v3h4v-3",
    sceneFeed:"M12 3 2 8l10 5 10-5zM2 12l10 5 10-5M2 16l10 5 10-5",
    noFg:"M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4",
    withFg:"M3 4h18v12H3zM8 20h8M12 7v6m-3-3h6",
    update:"M20 10a8 8 0 1 0-1 7M20 4v6h-6",
    uninstall:"M4 6h16M9 6V3h6v3m-9 0 1 15h10l1-15m-8 4v7m4-7v7",
    hvAdd:"M14 2 4 14h7l-1 8 10-12h-7z",
    backupSaves:"M4 3h12l4 4v14H4zM8 3v6h8V3M8 21v-8h8v8",
    folder:"M2 5h8l2 3h10v12H2z",
    studio:"M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
    back:"M20 12H4m7-7-7 7 7 7",
    disable:"M8 5v14m8-14v14", enable:"M6 4l13 8-13 8z",
  };
  const labels = {
    saves:t("Сохранения","Saves"),
    openGameDir:t("Открыть папку игры","Open game folder"),
    restore:t("Восстановить сейвы","Restore saves"),
    fgSettings:t("Генерация кадров","Frame Generation"),
    tools:t("Инструменты","Tools"),
    sceneFeed:t("Установить Scene Feed","Install Scene Feed"),
    noFg:t("Установить OptiScaler без FG","Install OptiScaler without FG"),
    withFg:t("Установить OptiScaler с FG","Install OptiScaler with FG"),
    update:t("Обновить OptiScaler / FG","Update OptiScaler / FG"),
    uninstall:t("Удалить OptiScaler","Uninstall OptiScaler"),
    hvAdd:t("Добавить в Гипервизор","Add to Hypervisor"),
    backupSaves:t("Сделать бэкап сейвов","Back up saves"),
    studio:t("Открыть студию","Open Studio"),
    back:t("Назад","Back"),
    disable:t("Временно отключить","Temporarily disable"), enable:t("Включить OptiScaler","Enable OptiScaler"),
  };
  let info, busy = false, closing = false, operating = false;
  const inline = new Set(["sceneFeed","noFg","withFg","update","uninstall","backupSaves","hvAdd"]);
  const updateLabel = labels.update;
  function close() {
    if (!operating && !closing) { closing = true; invoke("close_window").catch(() => {closing=false;}); }
  }
  $("#close").onclick = close;
  $("#close").ariaLabel = t("Закрыть","Close");
  window.addEventListener("blur",close);
  window.addEventListener("keydown",e=>{
    if (e.key==="Escape") close();
    if (["ArrowDown","ArrowUp"].includes(e.key)) {
      e.preventDefault();
      const items = [...document.querySelectorAll("main button:enabled,footer button:enabled")].filter(b=>b.offsetWidth);
      if(!items.length) return;
      const i = items.indexOf(document.activeElement);
      items[(i<0 ? (e.key==="ArrowDown"?0:items.length-1) : (i+(e.key==="ArrowDown"?1:-1)+items.length)%items.length)].focus();
    }
  });
  function status(msg, cls="") {
    $("#status").textContent=msg;
    $("#status").className=cls;
  }
  function button(id, fn, label=labels[id], el=document.createElement("button")) {
    const path = id==="saves"?icons.backupSaves:icons[id] || icons.folder;
    el.innerHTML='<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="'+path+'"/></svg>';
    el.append(label);
    el.onclick=()=>{ if(!busy) fn(); };
    if(id==="back") el.classList.add("back");
    if (id==="uninstall") el.className="danger";
    if (["sceneFeed","noFg","withFg","update"].includes(id)) el.className="primary";
    if (!el.isConnected) $("main").append(el);
    return el;
  }
  function fgAdvice() {
    switch(info.fg) {
      case "dlssG": return ["withFg",t("Обнаружены компоненты DLSS Frame Generation.","DLSS Frame Generation components detected.")];
      case "upscalerOnly": return ["noFg",t("Апскейлер найден. Признаков встроенной FG нет.","Upscaler detected. No signs of built-in FG found.")];
      case "other": return ["noFg",t("Есть признаки FSR FG или XeFG. DLSS FG не подтверждена — начните без FG.","FSR FG or XeFG detected. DLSS FG unconfirmed. Start without FG.")];
      case "partial": return ["noFg",t("Найдены отдельные компоненты FG. Начните без FG.","Partial FG evidence. Start without FG.")];
      default: return ["noFg",t("DLSS FG не подтверждена. Начните без FG.","DLSS FG unconfirmed. Start without FG.")];
    }
  }

  function nav(id, fn) {
    const row=button(id,fn);
    row.classList.add("nav");
    return row;
  }
  function sub(id) {
    page();
    status(labels[id]);
    button("back",render).focus();
  }
  function toggle(label,checked,change,parent) {
    const el=document.createElement("button");
    el.className="switch";
    el.setAttribute("role","switch");
    el.setAttribute("aria-label",label);
    el.setAttribute("aria-checked",String(checked));
    el.title=label;
    el.onclick=()=>{if(!busy) change();};
    parent.append(el);
  }
  function summary() {
    const card=line("","opti-state"+(info.disabled?" paused":""));
    const copy=line("","",card);
    line("OptiScaler","product",copy);
    line([info.version,info.proxy].filter(Boolean).join(" · ") || t("Установлен","Installed"),"build",copy);
    if(typeof info.disabled==="boolean") {
      toggle("OptiScaler",!info.disabled,()=>run(info.disabled?"enable":"disable"),card);
    } else line(info.managed?t("Статус неизвестен","Unknown status"):t("Вручную","Manual"),"manual",card);
  }
  function uninstallButton() {
    if(!info.disabled && info.actions.includes("uninstall")) button("uninstall",()=>{
      page();
      status(t("Удалить OptiScaler и восстановить исходные файлы?","Remove OptiScaler and restore original files?"),"warn");
      button("back",render).focus();
      button("uninstall",()=>run("uninstall"),t("Да, удалить","Yes, uninstall"));
    });
  }
  function savesView() {
    sub("saves");
    button("backupSaves",()=>run("backupSaves")).className="primary";
    if(info.backups?.length) {
      const row=nav("restore",restoreList);
      line(info.backups.length,"restore-count",row);
    } else line(t("Пока нет резервных копий","No backups yet"),"hint");
  }
  function engine() { return info.engine==="Standard" ? "" : info.engine; }
  function render() {
    page(true);
    const actions=info.actions;
    const [suggested,reason]=fgAdvice();
    status(info.installed ? "" : !info.exe ? t("Не найден игровой EXE","Game EXE not found") :
      info.tags.length ? reason : info.spatialFsr ? t("Найден FSR 1. Совместимый апскейлер не подтверждён.","FSR 1 detected. No compatible upscaler confirmed.") :
      t("Совместимый апскейлер не обнаружен","No compatible upscaler detected"));
    const unity=info.profile ? info.profile==="unity" : info.engine==="Unity";
    if(unity) status(info.installed && info.unityBridge && info.mfg && info.xefg ? "" : "UnityUpscalerBridge + MFGUnlocker + dlssg-to-xefg");
    if(info.installed) summary();
    if(!unity && !info.installed && !info.tags.length && actions.includes("sceneFeed")){
      button("sceneFeed",()=>{
        page();
        status("Scene Feed · BETA");
        const box=line("","operation");
        line("Plugin → DLSS-G → MFGUnlocker","headline",box);
        line(t("Для игр без встроенного апскейлера. Плагин ищет данные для масштабирования и генерации кадров. Совместимость зависит от игры.","For games without native upscaling. The plugin looks for data for upscaling and frame generation. Compatibility varies."),"note",box);
        line(t("Nightly с полным набором Streamline, специальной Proxy DLL и одним плагином MFGUnlocker.asi. Закройте игру.","Nightly with full Streamline, a matched proxy DLL and MFGUnlocker.asi as the only plugin. Close the game."),"changed",box);
        line(info.exe,"location",box);
        button("sceneFeed",()=>run("sceneFeed"),t("Установить","Install"));
        button("back",render).focus();
      });
    }
    if(unity && actions.some(id=>id==="noFg" || id==="withFg")) {
      button("noFg",confirmUnity,t("Установить комплект Unity","Install Unity bundle"));
    }
    for(const id of actions) {
      if(id==="update" && !info.disabled) {
        const update=button(id,()=>run(id),unity?t("Обновить комплект Unity","Update Unity bundle"):labels[id]);
        if(info.sceneInstalled) update.dataset.sceneUpdate="true";
      }
      if(unity) continue;
      if(id!=="noFg" && id!=="withFg") continue;
      const item=button(id,()=>confirmProfile(id));
      if(id===suggested) {
        item.classList.add("suggested");
        const tag=document.createElement("span");
        tag.textContent=t("Рекомендуем","Suggested");
        item.append(tag);
        item.title=reason;
      }
    }
    if(info.exe && info.installed && info.fgConfig && !info.sceneInstalled && !unity && info.tags.length) nav("fgSettings",fgView);
    if(info.installed) uninstallButton();
    if(!unity && !info.sceneInstalled && info.exe && (info.installed || info.tags.length)) nav("tools",toolsView);
    if($("main").childElementCount && actions.some(id=>["backupSaves","openGameDir","hvAdd"].includes(id))) line("","divider");
    if(actions.includes("backupSaves")) nav("saves",savesView);
    if(actions.includes("openGameDir")) button("openGameDir",()=>run("openGameDir"));
    if(actions.includes("hvAdd")) button("hvAdd",()=>run("hvAdd"));
  }
  function line(text, cls, parent=$("main")) {
    const item=document.createElement("div");
    item.className=cls;
    item.textContent=text;
    parent.append(item);
    return item;
  }

  const dateLabel=stamp=>new Date(stamp*1000).toLocaleString(en?"en-US":"ru-RU",
    {day:"numeric",month:"short",year:"numeric",hour:"2-digit",minute:"2-digit"});
  const sizeLabel=n=>n<1048576 ? Math.ceil(n/1024)+t(" КБ"," KB") : (n/1048576).toFixed(1)+t(" МБ"," MB");
  function restoreList(){
    page();
    status(labels.restore);
    button("back",render).focus();
    info.backups.forEach((entry,index)=>{
      const row=button("restore",()=>restoreStep("preview",entry.path),"");
      row.className="restore-entry";
      const copy=line("","",row);
      line(dateLabel(entry.date),"headline",copy);
      line(sizeLabel(entry.size)+" · "+t("Файлов ","Files ")+entry.count,"note",copy);
      if(!index) line(t("Последняя","Latest"),"restore-count",row);
    });
    button("folder",()=>restoreStep("preview"),t("Выбрать другой ZIP","Choose another ZIP"));
  }

  async function restoreStep(action,value){
    if(busy) return;
    busy=operating=true;
    $("#close").disabled=$("#studio").disabled=true;
    let unlisten;
    try {
      if(!value) {
        value=await invoke("pick_save_restore_archive");
        if(!value) return;
      }
      page();
      status(labels.restore);
      const box=line("","operation");
      const step=line(action==="preview"?t("Проверяем архив и игру…","Checking archive and game…"):
        t("Проверяем текущие файлы…","Checking current saves…"),"headline",box);
      const bar=document.createElement("progress");
      bar.max=100;
      box.append(bar);
      unlisten=await window.__TAURI__.event.listen("optiscaler:progress",({payload})=>{
        if(payload.phase!=="restore") return;
        bar.value=payload.percent;
        step.textContent=payload.percent<=50?t("Страховочная копия…","Backing up current files…"):t("Восстановление…","Restoring…");
      });
      const data=await invoke("smart_restore",{action,value,resolved:info.resolved,exe:info.exe});
      if(action==="preview"){
        box.replaceChildren();
        line(dateLabel(data.date),"headline",box);
        line(sizeLabel(data.size)+" · "+t("Файлов ","Files ")+data.count+t(" · Заменим "," · Replacing ")+data.replace,"note",box);
        line(t("✓ Архив проверен · Игра закрыта","✓ Archive verified · Game closed"),"changed",box);
        for(const target of data.folders) line(target,"location",box);
        line(t("Перед заменой сохраним текущие файлы отдельно. Остальные файлы останутся на месте.",
          "Current files will be backed up separately before replacement. Other files stay in place."),"note",box);
        line(t("Steam Cloud может перезаписать прогресс при синхронизации.","Steam Cloud sync may overwrite restored progress."),"failure",box);
        button("restore",()=>restoreStep("restore",data.token),t("Восстановить сейвы","Restore saves")).className="primary";
        button("back",restoreList).focus({preventScroll:true});
      }else{
        const undo=action==="undo";
        resultView({success:true,title:undo?t("Восстановление отменено","Restore undone"):t("Сейвы восстановлены","Saves restored"),
          subtitle:t("Файлов обработано — ","Files processed — ")+data.count,
          rows:[{label:t("Страховочная копия","Safety backup"),value:""}],installDir:data.backup});
        if(!undo) button("restore",()=>restoreStep("undo",data.token),t("Отменить восстановление","Undo restore")).className="primary";
      }
    }catch(e){
      page();
      status(t("Операция остановлена","Operation stopped"),"warn");
      line(String(e),"operation failure");
      button("back",restoreList).focus();
    }finally{
      if(unlisten) unlisten();
      busy=operating=false;
      $("#close").disabled=$("#studio").disabled=false;
    }
  }

  const rrNames={openrr:"OpenRR",otterrr:"OtterRR"};
  async function toolsView() {
    page();
    status("AMD Ray Reconstruction");
    const back=button("back",render);
    const note=line(t("Проверяем видеокарту и версии…","Checking GPU and versions…"),"note rr-info");
    const releases=Object.keys(rrNames).map(async tool=>{
      try { return {tag:await invoke("rr_latest",{tool})}; }
      catch(e) { return {error:String(e)}; }
    });
    try {
      const local=await invoke("rr_status",{exe:info.exe});
      if(!back.isConnected) return;
      const warning=!local.rdna?t("Нужна AMD RDNA 3 или 4.","AMD RDNA 3 or 4 required."):
        !local.ready?t("Сначала установите OptiScaler.","Install OptiScaler first."):
        info.disabled?t("Сначала включите OptiScaler.","Enable OptiScaler first."):"";
      note.textContent=[local.gpu.join(" · "),warning].filter(Boolean).join(" · ");
      note.classList.toggle("failure",!local.rdna || !local.ready || !!info.disabled);
      Object.keys(rrNames).forEach(async (tool,index)=>{
        const row=local.tools.find(x=>x.id===tool);
        const other=local.tools.find(x=>x.id!==tool && x.active);
        const box=line("","operation rr-box");
        const title=line("","pair",box);
        line(rrNames[tool],"headline",title);
        line(row.active ? row.version || t("Вручную","Manual") : t("Не установлен","Not installed"),row.active?"changed":"",title);
        const latest=line(t("Проверяем версию…","Checking release…"),"note",box);
        if(row.foreign) line(t("Ручная установка защищена от замены.","Manual installation protected."),"note",box);
        else if(other) line(t("Сначала удалите ","Remove first: ")+rrNames[other.id],"note",box);
        const actions=line("","rr-buttons",box);
        const install=button(row.active?"update":"noFg",()=>applyRR(tool,false),row.active?t("Обновить","Update"):t("Установить","Install"));
        install.disabled=true;
        actions.append(install);
        if(row.version) actions.append(button("uninstall",()=>{
          page();
          status(t("Удалить ","Remove ")+rrNames[tool]+"?","warn");
          button("back",toolsView).focus();
          button("uninstall",()=>applyRR(tool,true),t("Да, удалить","Yes, remove"));
        },t("Удалить","Remove")));
        const {tag,error}=await releases[index];
        if(!box.isConnected) return;
        latest.textContent=tag?t("Последняя версия · ","Latest release · ")+tag:t("Версия недоступна","Release unavailable");
        if(error) latest.title=error;
        if(tag && row.active && row.version===tag) install.replaceChildren(t("Актуально","Up to date"));
        else install.disabled=!!(!tag || !local.rdna || !local.ready || info.disabled || row.foreign || other);
      });
    } catch(e) {
      if(!back.isConnected) return;
      note.textContent=String(e);
      note.classList.add("failure");
    }
    button("update",toolsView,t("Проверить обновления","Check for updates"));
  }

  async function applyRR(tool,remove) {
    busy=true;
    try { await operate("tools",{tool,remove}); }
    finally { busy=false; }
  }

  function confirmUnity() {
    page();
    status(t("Установка для Unity","Unity installation"));
    const box=line("","operation");
    line("OptiScaler Nightly","headline",box);
    line("Upscaler → DLSS-G → MFGUnlocker","note",box);
    line("UnityUpscalerBridge + MFGUnlocker + dlssg-to-xefg","changed",box);
    line(t("Закройте игру перед установкой. Совместимость зависит от игры.",
           "Close the game before installing. Compatibility varies by game."),"note",box);
    line(info.exe,"location",box);
    button("noFg",()=>run("noFg"),t("Установить","Install"));
    button("back",render).focus();
  }

  function fgView() {
    sub("fgSettings");
    for (const [field,label,,choices] of window.cgsFgFields(false)) {
      const row=button("fgSettings",()=>pickFg(field,label,choices),label);
      row.classList.add("fg-choice","nav");
      const value=info.fgConfig[field];
      line(Object.hasOwn(choices,value) ? choices[value] : (value || "—"),"fg-value",row);
    }
    line(t("Выбор сразу записывается в OptiScaler.ini. Может потребоваться перезапуск игры.",
           "Saved to OptiScaler.ini immediately. A game restart may be needed."),"note fg-help");
  }

  function pickFg(field,label,choices) {
    page();
    status(label);
    button("back",fgView).focus();
    for(const [value,name] of Object.entries(choices)) {
      const row=button("fgSettings",async()=>{
        if(info.fgConfig[field]===value) return fgView();
        busy=operating=true;
        try {
          await invoke("optiscaler_fg_change",{exe:info.exe,resolved:info.resolved,field,value});
          info.fgConfig[field]=value;
          fgView();
          status(t("Сохранено","Saved")+" · "+label+" → "+name);
        } catch(e) { status(String(e),"warn"); }
        finally { busy=operating=false; }
      },name);
      row.classList.add("fg-choice");
      row.setAttribute("aria-pressed",String(info.fgConfig[field]===value));
      if(info.fgConfig[field]===value) line("✓","fg-value",row);
    }
  }

  function confirmProfile(id) {
    page();
    status(labels[id]);
    const box=line("","operation");
    line(id==="withFg"
      ? t("Для игр со встроенной генерацией кадров.","For games with built-in frame generation.")
      : t("Для игр с апскейлером без встроенной генерации кадров.","For games with upscaling but no built-in frame generation."),"headline",box);
    const [suggested,reason]=fgAdvice();
    line(reason,suggested===id?"changed":"note",box);
    if(suggested && suggested!==id) {
      line(t("Рекомендуем другой профиль","Suggested profile")+" · "+labels[suggested],"failure",box);
    }
    line(t("Закройте игру перед установкой. Proxy DLL будет выбрана автоматически.","Close the game before installing. The proxy DLL is selected automatically."),"note",box);
    line(info.exe,"location",box);
    button(id,()=>run(id),t("Установить","Install"));
    button("back",render).focus();
  }

  async function refreshMenu() {
    $("#return").hidden=true;
    $("#studio").hidden=false;
    busy=true;
    page();
    status(t("Проверяем файлы игры…","Checking game files…"));
    try {
      const current=await invoke("smart_info");
      if(current.resolved!==info.resolved) throw t("Ярлык изменился. Откройте меню заново.","Shortcut changed. Reopen the menu.");
      setInfo(current);
    } catch (e) {
      status(String(e),"warn");
      button("back",refreshMenu,t("Повторить","Retry"));
    } finally { busy=false; }
  }

  function resultView(result) {
    page();
    status(result.title || t("Результат","Result"),result.success?"good":"warn");
    const box=line("","operation");
    if(result.success) {
      const mark=document.createElement("span");
      mark.className="completed";
      mark.innerHTML='<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12l5 5L19 7"/></svg>';
      $("#status").prepend(mark);
    }
    if(result.error) line(result.error,"failure",box);
    if(result.subtitle) line(result.subtitle,"note",box);
    for(const row of result.rows || []) {
      const pair=line("","pair",box);
      line(row.label,"",pair);
      line(row.value,row.updated?"changed":"",pair);
    }
    if(result.installDir) line(result.installDir,"location",box);
    if(!box.childElementCount) box.remove();
    if(result.revealPath) button("folder",async()=>{
      try { await invoke("files_reveal",{path:result.revealPath}); }
      catch(e) { status(String(e),"warn"); }
    },t("Показать архив","Show archive"));
    $("#studio").hidden=true;
    $("#return").hidden=false;
    $("#return").focus({preventScroll:true});
  }

  async function operate(id,rr) {
    operating=true;
    $("#close").disabled=true;
    $("#studio").disabled=true;
    page();
    status(rr ? rrNames[rr.tool] : info.engine==="Unity" && ["noFg","withFg","update"].includes(id) ? "OptiScaler · Unity" : labels[id]);
    const box=line("","operation");
    const ring=line("","ring",box);
    const number=line("…","percent",ring);
    const step=line(t("Подготовка…","Preparing…"),"headline",box);
    box.classList.add("progress-card");
    const bar=document.createElement("progress");
    bar.max=100;
    bar.setAttribute("aria-label",labels[id]);
    box.append(bar);
    const meta=line("","note",box);
    line(t("Окно можно оставить в фоне.","You can switch to another window."),"note");
    let unlisten, result;
    try {
      unlisten=await window.__TAURI__.event.listen("optiscaler:progress",({payload})=>{
        if(payload.message) step.textContent=payload.message;
        if(payload.phase==="download" && payload.total>0) {
          bar.value=payload.percent;
          ring.style.setProperty("--amount",bar.value+"%");
          ring.classList.add("measured");
          number.textContent=Math.round(bar.value)+"%";
          const mb=n=>(n/1048576).toFixed(1);
          meta.textContent=mb(payload.downloaded)+" / "+mb(payload.total)+" MB"+
            (payload.speedBps>0?" · "+mb(payload.speedBps)+" MB/s":"");
        } else {
          bar.removeAttribute("value");
          ring.classList.remove("measured");
          number.textContent="…";
          meta.textContent="";
        }
      });
      if(rr) {
        await invoke("smart_rr_apply",{...rr,exe:info.exe,resolved:info.resolved});
        result={success:true,title:rrNames[rr.tool]+(rr.remove?t(" удалён"," removed"):t(" установлен"," installed"))};
      } else result=await invoke("smart_operation",{id,resolved:info.resolved,exe:info.exe});
    } catch(e) {
      result={success:false,title:t("Не удалось выполнить операцию","Operation failed"),error:String(e)};
    } finally {
      if(unlisten) unlisten();
      operating=false;
      $("#close").disabled=false;
      $("#studio").disabled=false;
    }
    resultView(result);
    if(rr) button("tools",()=>{
      $("#studio").hidden=false;
      $("#return").hidden=true;
      toolsView();
    });
  }

  async function run(id) {
    busy=true;
    try {
      if(inline.has(id)) return await operate(id);
      await invoke("smart_action",{id,resolved:info?.resolved || "",exe:info?.exe || null});
      if(id==="disable" || id==="enable") {
        info.disabled=id==="disable";
        render();
        return;
      }
      close();
    } catch(e) { status(String(e),"warn"); }
    finally { busy=false; }
  }
  async function artwork(exePath) {
    const art=await invoke("game_artwork",{exePath});
    if(!art) return;
    if(info.exe!==exePath) return;
    const urls=[...art.urls];
    if(art.local?.bytes?.length) urls.unshift(URL.createObjectURL(new Blob([new Uint8Array(art.local.bytes)],{type:art.local.mime})));
    const img=$("img");
    img.onload=()=>{
      img.hidden=false;
      document.body.style.setProperty("--art","url("+JSON.stringify(img.src)+")");
    };
    img.onerror=()=>{if(urls.length) img.src=urls.shift();};
    img.onerror();
  }
  button("studio",()=>run("studio"),labels.studio,$("#studio"));
  button("back",refreshMenu,t("Вернуться в меню","Back to menu"),$("#return"));
  $("h1").textContent=t("Проверка игры…","Checking game…");
  status(t("Проверяем файлы OptiScaler…","Checking OptiScaler files…"));
  function setInfo(data) {
    const changed = info?.exe!==data.exe;
    if(changed) {
      $("img").hidden=true;
      document.body.style.removeProperty("--art");
    }
    info=data;
    labels.update=info.sceneInstalled ? t("Обновить Scene Feed","Update Scene Feed") : updateLabel;
    if(info.sceneInstalled && !info.disabled && info.actions.includes("update")) {
      invoke("optiscaler_scene_latest").then(tag=>{
        if(info!==data || !window.cgsSceneUpdate(data.version,tag)) return;
        labels.update=t("Обновить Scene Feed до ","Update Scene Feed to ")+tag;
        const btn=document.querySelector("[data-scene-update]");
        if(btn?.lastChild?.nodeType===Node.TEXT_NODE) btn.lastChild.textContent=labels.update;
      }).catch(()=>{});
    }
    $("h1").textContent=info.name;
    $("h1").title=info.name;
    $("#meta").textContent=[engine(),info.vulkan?"Vulkan":"",...info.tags].filter(Boolean).join("  ·  ") || t("Локальная игра","Local game");
    if(info.exe && changed) artwork(info.exe).catch(()=>{});
    if(/^nightly-\d{8}$/.test(info.latest) && /^nightly-\d{8}$/.test(info.version) && info.latest>info.version)
      labels.update=t("Обновить до ","Update to ")+info.latest;
    render();
  }
  invoke("smart_info").then(setInfo).catch(e=>{ $("h1").textContent=t("Игра не найдена","Game not found");status(String(e),"warn"); });
})();
