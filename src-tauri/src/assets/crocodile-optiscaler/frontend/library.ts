type Info = { appid:number, installed?:boolean, running?:boolean };
type SteamWindow = Window & {g_PopupManager?:any};
type Request = (appid:string, action:string)=>Promise<string>;

function overview(el:HTMLElement, menu:boolean):Info | undefined {
  const key = Object.keys(el).find(k=>k.startsWith('__reactFiber$'));
  let node = key && (el as any)[key];
  let info;
  for(let i=0; node && i<48; i++,node=node.return) {
    const instance=node.stateNode;
    if(menu && typeof instance?.GetTargetApps==='function') {
      const apps=instance.GetTargetApps();
      if(apps.length!==1) return undefined;
      return instance.props.overview;
    }
    const game=instance?.props?.overview ?? node.memoizedProps?.overview;
    if(!info && game?.appid) info=game;
  }
  return info;
}

const states:Record<string,[string,string]>={
  active:['#59e8b3','Включён'], update:['#ffd069','Доступно обновление'],
  disabled:['#ff7585','Отключён'], absent:['#a8b8c8','Не установлен'],
  missing:['#ff7585','Установите плагин заново из Crocodile Gena Studio'],
  unknown:['#90cde9','Открыть управление']
};
export function attachLibrary(root:SteamWindow, classes:{play?:string,menu?:string}, request:Request, api:any) {
  const docs=new Map<Document,()=>void>();
  const cache=new Map<string,{time:number,result:Promise<string>}>();
  let disposed=false;
  function status(id:string){
    const old=cache.get(id);
    if(old && Date.now()-old.time<30000) return old.result;
    const result=request(id,'status').catch(()=>'unknown');
    cache.set(id,{time:Date.now(),result});
    return result;
  }
  function watch(doc:Document) {
    if(disposed || !doc?.body || docs.has(doc)) return;
    const win=doc.defaultView!;
    const style=doc.createElement('style');
    style.textContent=`
      button[data-cgs-opti] {
        box-sizing:border-box; display:flex; position:relative; flex:0 0 auto; align-items:center;
        border:0; padding:0; cursor:pointer; font:inherit; letter-spacing:normal; text-transform:none;
        transition:background-color .15s, color .15s; box-shadow:none;
        --accent:var(--md-sys-color-primary,#acc8ff);
      }
      button[data-cgs-opti=play] {
        height:100%; aspect-ratio:1; margin:0 0 0 8px; min-width:38px; justify-content:center;
        background:var(--md-sys-color-secondary-container,#3e485d);
        color:var(--md-sys-color-on-secondary-container,#d9e3fc);
        border-radius:var(--corner-radius-medium,12px);
      }
      button[data-cgs-opti=play]:hover {background:var(--accent); color:var(--md-sys-color-on-primary,#112f56)}
      button[data-cgs-opti=menu] {
        width:100%; min-height:38px; padding:0 14px; gap:10px; white-space:nowrap; font-size:14px; font-weight:400;
        border-radius:var(--corner-radius-medium,12px); background:transparent;
        color:var(--md-sys-color-on-surface,#e3e3e7);
      }
      button[data-cgs-opti=menu] svg {color:var(--accent)}
      button[data-cgs-opti=menu]:hover {background:color-mix(in srgb,currentColor 10%,transparent)}
      button[data-cgs-opti]:focus-visible {outline:2px solid var(--accent);outline-offset:-2px}
      button[data-cgs-opti] * {pointer-events:none}
      .cgs-opti-status {width:6px; height:6px; border-radius:50%; margin-left:auto;}
      [data-cgs-opti=play] .cgs-opti-status {position:absolute;bottom:6px;right:6px}
    `;
    doc.head.append(style);
    const items=new Map<HTMLElement,HTMLButtonElement>();
    function scan(){
      for(const [anchor,btn] of items) if(!anchor.isConnected || !btn.isConnected){
        btn.remove();items.delete(anchor);
      }
      for(const menu of [true,false]){
        const cls=menu?classes.menu:classes.play;
        if(!cls) continue;
        for(const node of Array.from(doc.getElementsByClassName(cls))){
          const anchor=node as HTMLElement;
          const source=menu ? anchor.querySelector<HTMLElement>('.contextMenuItem') || anchor.querySelector<HTMLElement>('[role="menuitem"]:not([data-cgs-opti]),[tabindex]:not([data-cgs-opti]),button:not([data-cgs-opti])') || anchor.querySelector<HTMLElement>(':scope > :not([data-cgs-opti])') : anchor;
          if(!source || !anchor.parentElement) continue;
          const data=overview(source,menu) || (!menu ? overview(anchor,false) : undefined);
          const old=items.get(anchor);
          const id=String(data?.appid);
          if(!data || data.installed===false || !/^[1-9]\d{0,9}$/.test(id)){
            old?.remove();items.delete(anchor);continue;
          }
          if(old?.dataset.appid===id) continue;
          old?.remove();
          const btn=doc.createElement('button');
          btn.type='button';
          btn.dataset.appid=id;
          btn.dataset.cgsOpti=menu?'menu':'play';
          btn.setAttribute('aria-label','Crocodile OptiScaler');
          btn.title='Crocodile OptiScaler';
          btn.innerHTML='<svg aria-hidden="true" width="'+(menu?18:22)+'" height="'+(menu?18:22)+'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8l9-5 9 5-9 5zM3 12l9 5 9-5M3 16l9 5 9-5"/></svg>';
          if(menu) btn.append('OptiScaler');
          const dot=doc.createElement('span');
          dot.className='cgs-opti-status';
          btn.append(dot);
          let pending=false;
          const open=async(e:MouseEvent)=>{
            e.preventDefault();e.stopPropagation();
            if(pending || e.button!==0) return;
            pending=true;
            cache.delete(id);
            const result=await request(id,'open').catch(()=>'error');
            root.setTimeout(()=>{pending=false},500);
            if(result==='ok'){
              if(menu && btn.isConnected) source.dispatchEvent(new win.KeyboardEvent('keydown',{key:'Escape',code:'Escape',keyCode:27,bubbles:true}));
            } else {
              root.alert('Не удалось открыть Crocodile Gena Studio ('+result+'). Обновите плагин из раздела OptiScaler.');
            }
          };
          btn.onmousedown=open;
          btn.onclick=open;
          if(menu) {
            const primary=anchor.querySelector('.contextMenuItem') || source;
            primary.after(btn);
          } else anchor.append(btn);
          items.set(anchor,btn);
          status(id).then(result=>{
            if(!btn.isConnected) return;
            const [color,label]=states[result] || states.unknown;
            dot.hidden=!states[result] || result==='unknown' || result==='absent';
            dot.style.backgroundColor=color;
            btn.title='OptiScaler · '+label;
          });
        }
      }
    }
    let frame=0;
    const schedule=()=>{if(!frame) frame=win.requestAnimationFrame(()=>{frame=0;scan()})};
    const observer=new MutationObserver(schedule);
    observer.observe(doc.body,{childList:true,subtree:true});
    const refresh=()=>{
      for(const [anchor,btn] of items) if(btn.dataset.cgsOpti==='play'){btn.remove();items.delete(anchor);}
      schedule();
    };
    const cleanup=()=>{
      style.remove();observer.disconnect();win.cancelAnimationFrame(frame);
      win.removeEventListener('focus',refresh);win.removeEventListener('unload',cleanup);
      for(const btn of items.values()) btn.remove();
      docs.delete(doc);
    };
    docs.set(doc,cleanup);
    win.addEventListener('unload',cleanup);
    win.addEventListener('focus',refresh);
    schedule();
  }
  const register=(popup:any)=>{try { watch(popup?.window?.document ?? popup?.document); } catch {}};
  const discover=()=>{
    register(root);
    for(const popup of root.g_PopupManager?.GetPopups?.() || []) register(popup);
    for(const [doc,stop] of docs) if(!doc.defaultView || doc.defaultView.closed) stop();
  };
  discover();
  const off=api.AddWindowCreateHook?.(register);
  const timer=root.setInterval(discover,750);
  return ()=>{disposed=true;root.clearInterval(timer);if(typeof off==='function') off(); for(const stop of docs.values()) stop();cache.clear()};
}
