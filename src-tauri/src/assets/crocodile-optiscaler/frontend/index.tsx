import { callable, definePlugin, findClassModule, Millennium } from '@steambrew/client';
import { attachLibrary } from './library';

const request = callable<[{payload:string}],string>('crocodile_opti');

export default definePlugin(() => {
  const stop = attachLibrary(window, {
    play: (findClassModule(m => m.PlayButtonContainer && m.PlayButton) || {}).PlayButtonContainer,
    menu: (findClassModule(m => m.LibraryContextMenu) || {}).LibraryContextMenu
  }, (appid,action) => request({payload:action+':'+appid}), Millennium);
  return {
    title: 'Crocodile OptiScaler',
    icon: <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2"><path d="M3 8l9-5 9 5-9 5zM3 12l9 5 9-5M3 16l9 5 9-5"/></svg>,
    content: <div style={{padding:16,lineHeight:1.55}}>
      <strong>Crocodile OptiScaler</strong>
      <p>Откройте меню игры в библиотеке или нажмите на значок слоёв рядом с «Играть».</p>
      <p>🟢 Включён · 🟡 Есть обновление · 🔴 Отключён · ⚪ Не установлен</p>
      <small>Если вы перенесли программу, заново установите плагин в разделе OptiScaler.</small>
    </div>,
    onDismount: stop
  };
});
