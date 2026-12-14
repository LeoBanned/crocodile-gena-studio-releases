import { mountains } from '../winter-art';
import { winterStyle } from '../winter';
import { useCallback, useEffect, useState, type CSSProperties } from 'react';
import { callable, definePlugin } from '@steambrew/client';

type CardMode = 'full' | 'button' | 'crocodile';
type ManifestService = 'ryuu' | 'hubcap';

type HubcapUsage = {
  used: number;
  limit: number;
  remaining: number;
};

type InstalledGame = {
  appid: string;
  name: string;
  installedAt: number;
  luaCount?: number;
  manifestCount?: number;
};

type PluginStateReply = {
  success: boolean;
  message: string;
  cardMode?: CardMode;
  service?: ManifestService;
  hasRyuuKey?: boolean;
  hasHubcapKey?: boolean;
  hubcapUsage?: HubcapUsage;
  validationError?: string;
  installedGames?: InstalledGame[];
  removedCount?: number;
};

const getPluginState = callable<[], string>('get_plugin_state');
const setCardModeRequest = callable<[{ mode: CardMode }], string>('set_card_mode');
const setServiceSettings = callable<[{ payload: string }], string>('set_service_settings');
const removeManifest = callable<[{ appid: string }], string>('remove_manifest');
const KEY_PAGES: Record<ManifestService, string> = {
  ryuu: 'https://generator.ryuu.lol/api',
  hubcap: 'https://hubcapmanifest.com/api-keys/',
};
const DISCORD_PAGES: Record<ManifestService, string> = {
  ryuu: 'https://discord.gg/manifests',
  hubcap: 'https://discord.gg/hubcapsmanifest',
};

const pageStyle: CSSProperties = {
  display: 'grid',
  gap: 14,
  padding: '8px 12px 22px',
};

const sectionStyle: CSSProperties = {
  overflow: 'hidden',
  border: '1px solid rgba(134,207,255,.3)',
  borderRadius: 14,
  background: 'linear-gradient(135deg,#132233,#0b111c 75%)',
  boxShadow: 'inset 0 1px 0 rgba(255,255,255,.035), 0 12px 28px rgba(0,0,0,.14)',
};

const sectionHeaderStyle: CSSProperties = {
  display: 'flex',
  alignItems: 'center',
  justifyContent: 'space-between',
  gap: 14,
  padding: '16px 18px',
  borderBottom: '1px solid rgba(255,255,255,.065)',
};

const historyListStyle: CSSProperties = {
  display: 'grid',
  gap: 9,
  padding: 14,
};

function smallButtonStyle(danger = false): CSSProperties {
  return {
    height: 32,
    padding: '0 12px',
    border: danger ? '1px solid rgba(255,112,137,.25)' : '1px solid rgba(119,211,255,.18)',
    borderRadius: 8,
    color: danger ? '#ff91a5' : '#9de7ff',
    background: danger ? 'rgba(145,42,65,.14)' : 'rgba(119,211,255,.045)',
    cursor: 'pointer',
    fontSize: 12,
    fontWeight: 600,
  };
}

function serviceButtonStyle(active: boolean): CSSProperties {
  return {
    display: 'grid',
    width: '100%',
    minWidth: 0,
    gap: 5,
    padding: '13px 14px',
    border: active ? '1px solid rgba(119,211,255,.28)' : '1px solid rgba(255,255,255,.075)',
    borderRadius: 10,
    color: active ? '#9de7ff' : '#a9b0bb',
    background: active
      ? 'rgba(119,211,255,.13)'
      : 'rgba(0,0,0,.15)',
    boxShadow: active ? 'inset 3px 0 rgba(119,211,255,.55), inset 0 1px 0 rgba(255,255,255,.04)' : 'none',
    cursor: 'pointer',
    font: 'inherit',
    textAlign: 'left',
  };
}

function keyLinkButtonStyle(active: boolean): CSSProperties {
  return {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    gap: 6,
    width: '100%',
    minWidth: 0,
    height: 32,
    padding: '0 6px',
    border: active ? '1px solid rgba(119,211,255,.23)' : '1px solid rgba(255,255,255,.07)',
    borderRadius: 7,
    color: active ? '#9de7ff' : '#939ca9',
    background: active ? 'rgba(119,211,255,.13)' : 'rgba(0,0,0,.11)',
    cursor: 'pointer',
    font: '600 10px/1 inherit',
    whiteSpace: 'nowrap',
  };
}

function discordButtonStyle(): CSSProperties {
  return {
    ...keyLinkButtonStyle(false),
    border: '1px solid rgba(169,135,255,.14)',
    color: '#b9afd0',
    background: 'rgba(169,135,255,.045)',
  };
}

const keyInputStyle: CSSProperties = {
  width: '100%',
  boxSizing: 'border-box',
  height: 40,
  padding: '0 12px',
  border: '1px solid rgba(255,255,255,.09)',
  borderRadius: 8,
  outline: 'none',
  color: '#e0e4e9',
  background: 'rgba(0,0,0,.2)',
  fontFamily: 'Consolas, monospace',
  fontSize: 12,
};

function openExternalPage(url: string): void {
  try {
    SteamClient.System.OpenInSystemBrowser(url);
  } catch {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}

function openKeyPage(service: ManifestService): void {
  openExternalPage(KEY_PAGES[service]);
}

function openDiscordPage(service: ManifestService): void {
  openExternalPage(DISCORD_PAGES[service]);
}

const settingsCss = `
  .cgs-manifest-winter .cgs-modes {
    display:grid; gap:10px; padding:14px 14px 20px;
    grid-template-columns:repeat(auto-fit,minmax(min(224px,100%),1fr));
  }
  .cgs-manifest-winter .cgs-mode {
    display:grid; grid-template-columns:1fr 18px; align-items:center; gap:10px 6px;
    padding:12px; text-align:left; font:inherit; font-size:13px;
    color:#dbecfa; border:1px solid #78caff38; border-radius:12px; cursor:pointer;
    background:linear-gradient(125deg,#132739,#0b1420);
  }
  .cgs-manifest-winter .cgs-mode[aria-pressed=true] {
    color:#a0ecff; border-color:#81dbff;
    background:linear-gradient(120deg,#1d4158,#0b1c2b);
    box-shadow:inset 0 1px 5px #defaff4d,0 0 12px #61daff22;
  }
  .cgs-manifest-winter .cgs-mode-check {
    display:grid; place-items:center; width:17px; height:17px; border-radius:50%;
    border:1px solid #80caff66; font:700 13px/1 Arial;
  }
  .cgs-manifest-winter .cgs-mode[aria-pressed=true] .cgs-mode-check {
    color:#092434; background:#9ce8ff; box-shadow:0 0 10px #69d6ff55;
  }
  .cgs-manifest-winter .cgs-mode-demo {
    grid-column:1/-1; display:flex; flex-direction:column; gap:7px; padding:9px;
    background:#091422; border-radius:9px; border:1px solid #91dfff33;
  }
  .cgs-manifest-winter .cgs-mode-demo[data-mode=full] {
    background:linear-gradient(100deg,#071525e6,#05122424),url("${mountains}") center right/cover;
    border-color:#93e5ff88; box-shadow:inset 0 1px 5px #bfefff55;
  }
  .cgs-manifest-winter .cgs-mode-brand { display:flex; align-items:center; gap:7px; font-size:11px; color:#f1fbff }
  .cgs-manifest-winter .cgs-mode-action {
    display:flex; align-items:center; justify-content:center; gap:6px; min-height:29px;
    background:linear-gradient(120deg,#20394e,#0b1725); border:1px solid #87d7ff70;
    box-shadow:inset 0 1px 3px #aee4ff38; color:#a0eaff; font-size:11px; font-weight:650; border-radius:7px;
  }
  .cgs-manifest-winter [data-mode=crocodile] .cgs-mode-action { width:32px; height:32px; font-size:18px }
  .cgs-manifest-winter .cgs-mode-demo[data-mode=crocodile] { flex-direction:row; align-items:center; gap:12px }
  .cgs-manifest-winter .cgs-mode-demo[data-mode=crocodile]::after {
    content:""; height:2px; flex:1; background:linear-gradient(90deg,#6cabce40,transparent);
  }
  .cgs-manifest-winter .cgs-history { grid-template-columns:minmax(0,1fr); min-width:0 }
  .cgs-manifest-winter .cgs-search {
    display:flex; align-items:center; gap:9px; padding:0 10px; height:38px; color:#98e6ff;
    border-radius:9px; border:1px solid #78caff66; background:#0b1522;
    box-shadow:inset 0 1px 5px #71cfff1a;
  }
  .cgs-manifest-winter .cgs-search:focus-within { border-color:#9aeaff }
  .cgs-manifest-winter .cgs-search input {
    min-width:0; flex:1; padding:0; background:none; outline:none; border:none;
    color:#ecf9ff; font:inherit; font-size:12px; color-scheme:dark;
  }
  .cgs-manifest-winter .cgs-search input::placeholder { color:#aac7d9 }
  .cgs-manifest-winter .cgs-pages {
    display:flex; align-items:center; gap:8px; color:#bad5e6;
    font-size:12px; font-variant-numeric:tabular-nums;
  }
  .cgs-manifest-winter .cgs-pages span { flex:1 }
  .cgs-manifest-winter .cgs-pages b { min-width:42px; text-align:center; color:#daf5ff }
  .cgs-manifest-winter .cgs-pages button {
    display:grid; place-items:center; width:32px; height:32px; box-sizing:border-box; border-radius:8px;
    background:linear-gradient(130deg,#20394e,#101f31); color:#a0eaff;
    border:1px solid #7bcfff66; box-shadow:inset 0 1px 3px #98dcff38;
    line-height:0; padding:0; cursor:pointer;
  }
  .cgs-manifest-winter .cgs-pages button:disabled { opacity:.4; cursor:default }
  .cgs-manifest-winter .cgs-manifest-row {
    display:grid; grid-template-columns:minmax(0,1fr) auto; align-items:center; gap:6px;
    padding:11px; border-radius:10px; border:1px solid #88cfff38;
    background:linear-gradient(125deg,#192f43,#0c1726 76%); box-shadow:inset 0 1px 3px #bdefff21;
  }
  .cgs-manifest-winter .cgs-manifest-row strong {
    grid-column:1/-1; color:#ecf7ff; font-size:13px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap;
  }
  .cgs-manifest-winter .cgs-manifest-row > span { color:#aac7d9; font-size:11px; line-height:1.55 }
`;

const PAGE_SIZE = 5;

function PluginContent() {
  const [query, setQuery] = useState('');
  const [page, setPage] = useState(0);
  const [cardMode, setCardModeState] = useState<CardMode>('full');
  const [service, setService] = useState<ManifestService>('ryuu');
  const [ryuuKey, setRyuuKey] = useState('');
  const [hubcapKey, setHubcapKey] = useState('');
  const [hasRyuuKey, setHasRyuuKey] = useState(false);
  const [hasHubcapKey, setHasHubcapKey] = useState(false);
  const [savingService, setSavingService] = useState(false);
  const [installedGames, setInstalledGames] = useState<InstalledGame[]>([]);
  const [loading, setLoading] = useState(true);
  const [message, setMessage] = useState('');
  const [confirmingAppId, setConfirmingAppId] = useState('');
  const [busyAppId, setBusyAppId] = useState('');

  const loadState = useCallback(async () => {
    setLoading(true);
    try {
      const reply = JSON.parse(await getPluginState()) as PluginStateReply;
      if (!reply.success) throw new Error(reply.message);
      setCardModeState(reply.cardMode || 'full');
      setService(reply.service || 'ryuu');
      setHasRyuuKey(reply.hasRyuuKey === true);
      setHasHubcapKey(reply.hasHubcapKey === true);
      setInstalledGames(Array.isArray(reply.installedGames) ? reply.installedGames : []);
      setMessage('');
    } catch (error) {
      setMessage(`Не удалось загрузить настройки: ${String(error)}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadState();
  }, [loadState]);

  const [savingMode, setSavingMode] = useState(false);
  const changeCardMode = async (mode: CardMode) => {
    if (savingMode || mode === cardMode) return;
    setSavingMode(true);
    const previous = cardMode;
    setCardModeState(mode);
    try {
      const reply = JSON.parse(await setCardModeRequest({ mode })) as PluginStateReply;
      if (!reply.success) throw new Error(reply.message);
      setMessage('Режим карточки сохранён');
    } catch (error) {
      setCardModeState(previous);
      setMessage(`Не удалось сохранить режим: ${String(error)}`);
    } finally {
      setSavingMode(false);
    }
  };

  const saveManifestService = async () => {
    setSavingService(true);
    try {
      const payload = JSON.stringify({
        service,
        ryuuKey: ryuuKey.trim(),
        hubcapKey: hubcapKey.trim(),
        clearRyuu: false,
        clearHubcap: false,
      });
      const reply = JSON.parse(await setServiceSettings({ payload })) as PluginStateReply;
      if (!reply.success) throw new Error(reply.message);
      setHasRyuuKey(reply.hasRyuuKey === true);
      setHasHubcapKey(reply.hasHubcapKey === true);
      setRyuuKey('');
      setHubcapKey('');
      setMessage(reply.validationError
        ? `Настройки сохранены, но ключ не прошёл проверку: ${reply.validationError}`
        : 'Сервис и API-ключ сохранены');
    } catch (error) {
      setMessage(`Не удалось сохранить сервис: ${String(error)}`);
    } finally {
      setSavingService(false);
    }
  };

  const removeGame = async (appid: string) => {
    if (confirmingAppId !== appid) {
      setConfirmingAppId(appid);
      return;
    }
    setBusyAppId(appid);
    try {
      const reply = JSON.parse(await removeManifest({ appid })) as PluginStateReply;
      if (!reply.success) throw new Error(reply.message);
      setConfirmingAppId('');
      await loadState();
      setMessage(reply.message);
    } catch (error) {
      setMessage(`Не удалось удалить файлы: ${String(error)}`);
    } finally {
      setBusyAppId('');
    }
  };

  const term = query.trim().toLowerCase();
  const matches = installedGames.filter(game =>
    !term || String(game.appid).includes(term) || game.name?.toLowerCase().includes(term)
  );
  const pages = Math.max(1, Math.ceil(matches.length / PAGE_SIZE));
  const current = Math.min(page, pages - 1);
  const start = current * PAGE_SIZE;
  const visibleGames = matches.slice(start, start + PAGE_SIZE);
  // A deletion may remove the final page.
  useEffect(() => {
    if (page !== current) setPage(current);
  }, [page, current]);

  function changePage(next: number) {
    setConfirmingAppId('');
    setPage(next);
  }

  const modes: Array<{ id: CardMode; title: string }> = [
    { id: 'full', title: 'Полная карточка' },
    { id: 'button', title: 'Только кнопка' },
    { id: 'crocodile', title: 'Значок крокодила' },
  ];

  return (
    <div className="cgs-manifest-winter" style={pageStyle}>
      <style>{settingsCss}</style>
      <style>{winterStyle('.cgs-manifest-winter > section:first-of-type')}</style>
      <section
        style={{
          ...sectionStyle,
          padding: 18,

        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 13 }}>
          <div
            style={{
              display: 'grid',
              width: 44,
              height: 44,
              placeItems: 'center',
              border: '1px solid rgba(119,211,255,.24)',
              borderRadius: 11,
              background: 'rgba(119,211,255,.075)',
              fontSize: 24,
            }}
          >
            🐊
          </div>
          <div style={{ minWidth: 0, flex: 1 }}>
            <h2 style={{ margin: 0, color: '#f5f8fb', fontSize: 18 }}>Crocodile Manifest</h2>
            <p style={{ margin: '4px 0 0', color: '#b8d5e8', fontSize: 12 }}>
              Управление видом карточки и установленными манифестами
            </p>
          </div>
          <span
            style={{
              padding: '5px 9px',
              border: '1px solid rgba(119,211,255,.14)',
              borderRadius: 99,
              color: '#9de7ff',
              background: 'rgba(119,211,255,.04)',
              fontSize: 11,
              fontWeight: 700,
            }}
          >
            v0.5.8
          </span>
        </div>
      </section>

      {message && (
        <div
          style={{
            padding: '10px 12px',
            border: '1px solid rgba(119,211,255,.14)',
            borderRadius: 9,
            color: '#9de7ff',
            background: 'rgba(119,211,255,.04)',
            fontSize: 12,
          }}
        >
          {message}
        </div>
      )}

      <section style={sectionStyle}>
        <div style={sectionHeaderStyle}>
          <div>
            <strong style={{ color: '#edf3f7', fontSize: 14 }}>Сервис манифестов</strong>
            <div style={{ marginTop: 4, color: '#8293a1', fontSize: 12 }}>
              Выберите источник и добавьте свой API-ключ
            </div>
          </div>
          <span
            style={{
              padding: '5px 9px',
              border: '1px solid rgba(119,211,255,.14)',
              borderRadius: 99,
              color: '#9de7ff',
              background: 'rgba(119,211,255,.04)',
              fontSize: 10,
              fontWeight: 700,
            }}
          >
            {service === 'hubcap' ? 'HubCap' : 'Ryuu'}
          </span>
        </div>

        <div style={{ display: 'grid', gap: 12, padding: 14 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, minmax(0, 1fr))', gap: 9 }}>
            <button type="button" style={serviceButtonStyle(service === 'ryuu')} onClick={() => setService('ryuu')}>
              <strong style={{ fontSize: 13 }}>Ryuu</strong>
              <span style={{ color: '#80919e', fontSize: 10 }}>Личный X-Auth-Key</span>
            </button>
            <button
              type="button"
              style={serviceButtonStyle(service === 'hubcap')}
              onClick={() => setService('hubcap')}
            >
              <strong style={{ fontSize: 13 }}>HubCap</strong>
              <span style={{ color: '#80919e', fontSize: 10 }}>Личный Bearer API-ключ</span>
            </button>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, minmax(0, 1fr))', gap: 9, marginTop: 2 }}>
            <div style={{ display: 'grid', minWidth: 0, gap: 6 }}>
              <button
                type="button"
                style={keyLinkButtonStyle(service === 'ryuu')}
                title="Открыть страницу получения ключа Ryuu"
                onClick={() => openKeyPage('ryuu')}
              >
                Получить ключ
              </button>
              <button
                type="button"
                style={discordButtonStyle()}
                title="Вступить в Discord Ryuu"
                onClick={() => openDiscordPage('ryuu')}
              >
                Discord Ryuu
              </button>
            </div>
            <div style={{ display: 'grid', minWidth: 0, gap: 6 }}>
              <button
                type="button"
                style={keyLinkButtonStyle(service === 'hubcap')}
                title="Открыть страницу получения ключа HubCap"
                onClick={() => openKeyPage('hubcap')}
              >
                Получить ключ
              </button>
              <button
                type="button"
                style={discordButtonStyle()}
                title="Вступить в Discord HubCap"
                onClick={() => openDiscordPage('hubcap')}
              >
                Discord HubCap
              </button>
            </div>
          </div>

          <label style={{ display: 'grid', gap: 7 }}>
            <span style={{ color: '#9aabb7', fontSize: 11, fontWeight: 650 }}>
              API-ключ {service === 'hubcap' ? 'HubCap' : 'Ryuu'}
            </span>
            <input
              type="password"
              value={service === 'hubcap' ? hubcapKey : ryuuKey}
              autoComplete="off"
              spellCheck={false}
              placeholder={(service === 'hubcap' ? hasHubcapKey : hasRyuuKey)
                ? 'Ключ сохранён — введите новый только для замены'
                : 'Вставьте личный API-ключ'}
              style={keyInputStyle}
              onChange={(event) => {
                if (service === 'hubcap') setHubcapKey(event.currentTarget.value);
                else setRyuuKey(event.currentTarget.value);
              }}
            />
          </label>

          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
            <span style={{ color: '#71828f', fontSize: 10.5, lineHeight: 1.4 }}>
              Ключ сохраняется локально и не отображается обратно в интерфейсе.
            </span>
            <button
              type="button"
              style={smallButtonStyle(false)}
              disabled={savingService}
              onClick={() => void saveManifestService()}
            >
              {savingService ? 'Сохранение…' : 'Сохранить'}
            </button>
          </div>
        </div>
      </section>

      <section style={sectionStyle}>
        <div style={sectionHeaderStyle}>
          <div>
            <strong style={{ color: '#edf3f7', fontSize: 14 }}>Установленные манифесты</strong>
            <div style={{ marginTop: 4, color: '#8293a1', fontSize: 12 }}>
              {loading ? 'Загрузка…' : 'Всего игр: ' + installedGames.length}
            </div>
          </div>
        </div>

        <div className="cgs-history" style={historyListStyle}>
          <label className="cgs-search">
            <svg width="16" height="16" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
              <circle cx="8" cy="8" r="5.5"/><path d="M12 12l5 5"/>
            </svg>
            <input type="search" aria-label="Поиск по названию или AppID" placeholder="Название или AppID"
              autoComplete="off" value={query} onChange={event => {
                setQuery(event.target.value);
                changePage(0);
              }} />
          </label>
          {matches.length > 0 && (
            <nav className="cgs-pages" aria-label="Страницы манифестов">
              <span aria-live="polite">{start + 1}–{start + visibleGames.length} из {matches.length}</span>
              <button type="button" aria-label="Предыдущая страница" disabled={current === 0}
                onClick={() => changePage(current - 1)}>
                <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="none">
                  <path d="M10.5 3 5.5 8l5 5" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"/>
                </svg>
              </button>
              <b>{current + 1} / {pages}</b>
              <button type="button" aria-label="Следующая страница" disabled={current + 1 >= pages}
                onClick={() => changePage(current + 1)}>
                <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="none">
                  <path d="M5.5 3 10.5 8l-5 5" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"/>
                </svg>
              </button>
            </nav>
          )}
          {!loading && !matches.length && (
            <div role="status" style={{ padding: 14, color: '#b2cadd', textAlign: 'center' }}>
              {installedGames.length ? 'Ничего не найдено' : 'Установленных манифестов пока нет'}
            </div>
          )}
          {visibleGames.map((game) => {
            const confirming = confirmingAppId === String(game.appid);
            const busy = busyAppId === String(game.appid);
            return (
              <article
                key={game.appid}
                className="cgs-manifest-row"
              >
                <strong title={game.name}>{game.name || 'AppID ' + game.appid}</strong>
                <span>AppID {game.appid}<br/>Lua: {game.luaCount || 0} · Манифесты: {game.manifestCount || 0}</span>
                <button
                  type="button"
                  title={confirming ? 'Нажмите ещё раз для подтверждения' : `Удалить манифест ${game.name || game.appid}`}
                  style={{
                    ...smallButtonStyle(true),
                    flex: '0 0 82px',
                    width: 82,
                    minWidth: 82,
                    padding: '0 6px',
                    fontSize: 11,
                  }}
                  disabled={Boolean(busyAppId)}
                  onClick={() => void removeGame(String(game.appid))}
                >
                  {busy ? 'Удаление…' : confirming ? 'Подтвердить' : 'Удалить'}
                </button>
              </article>
            );
          })}
        </div>
      </section>

      <section style={sectionStyle}>
        <div style={sectionHeaderStyle}>
          <div>
            <strong style={{ color: '#edf3f7', fontSize: 14 }}>Вид карточки</strong>
            <div style={{ marginTop: 4, color: '#8293a1', fontSize: 12 }}>
              Как плагин выглядит в магазине Steam
            </div>
          </div>
        </div>
        <div className="cgs-modes" role="group" aria-label="Вид карточки">
          {modes.map((mode) => (
            <button
              key={mode.id}
              type="button"
              className="cgs-mode"
              aria-pressed={cardMode === mode.id}
              disabled={loading || savingMode}
              onClick={() => void changeCardMode(mode.id)}
            >
              <strong>{mode.title}</strong>
              <span className="cgs-mode-check" aria-hidden="true">{cardMode === mode.id && '✓'}</span>
              <span className="cgs-mode-demo" data-mode={mode.id} aria-hidden="true">
                {mode.id === 'full' && (
                  <span className="cgs-mode-brand"><span>🐊</span><strong>Crocodile Manifest</strong></span>
                )}
                <span className="cgs-mode-action">
                  {mode.id === 'crocodile' ? '🐊' : (
                    <>
                      <svg width="13" height="13" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.6">
                        <path d="M10 2v10m-4-4 4 4 4-4M3 13v4h14v-4"/>
                      </svg>
                      Получить манифест
                    </>
                  )}
                </span>
              </span>
            </button>
          ))}
        </div>
      </section>

    </div>
  );
}

export default definePlugin(() => ({
  title: 'Crocodile Manifest',
  icon: <span>🐊</span>,
  content: <PluginContent />,
}));
