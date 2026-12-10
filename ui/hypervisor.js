(() => {
  "use strict";

  const invoke = window.__TAURI__?.core?.invoke;
  const listen = window.__TAURI__?.event?.listen;
  const $ = (selector, root = document) => root.querySelector(selector);

  const steps = [
    ["Выбор игры", "Оригинальный EXE игры"],
    ["Подготовка лаунчера", "Crocodile-HV.exe в папке игры"],
    ["Ярлык на рабочем столе", "Значок и название оригинальной игры"],
    ["Запуск", "Crocodile-HV запускает игру"],
  ];

  const state = {
    selectedId: null,
    games: [],
    running: false,
    launching: false,
    gameRunning: false,
    processMonitorToken: 0,
    initialized: false,
    confirmingRemove: "",
  };

  const call = (command, args = {}) => {
    if (!invoke) return Promise.reject(new Error("Системный модуль недоступен"));
    if (command === "launch_selected_game" && window.cgsInvokePrivileged) {
      return window.cgsInvokePrivileged(command, args, "hypervisor");
    }
    return invoke(command, args);
  };

  function escapeHtml(value) {
    return String(value ?? "")
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;")
      .replaceAll("'", "&#039;");
  }

  // Artwork is an independent, read-only visual layer.
  const artworkRequests = new Map();
  const artworkAssets = new Map();
  const artworkUrls = new Set();
  const artworkQueue = [];
  let artworkActive = 0;
  function artworkJob(task) {
    return new Promise(resolve => { artworkQueue.push({ task, resolve }); pumpArtwork(); });
  }
  function pumpArtwork() {
    while (artworkActive < 4 && artworkQueue.length) {
      const { task, resolve } = artworkQueue.shift(); artworkActive++;
      Promise.resolve().then(task).catch(() => null).then(resolve).finally(() => { artworkActive--; pumpArtwork(); });
    }
  }
  function artworkKey(game) { return String(game?.exe_path || "").toLowerCase(); }
  function coverMarkup(game) {
    const initials = String(game?.name || "").trim().split(/\s+/).map(word => [...word][0] || "").slice(0, 2).join("").toLocaleUpperCase();
    return `<span class="hv-cover-fallback"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 8h10c3 0 5 10 3 11-2 1-4-3-5-3H9c-1 0-3 4-5 3C2 18 4 8 7 8zM7 10v5m-2.5-2.5h5M16 11h.01M18 14h.01"/></svg><span>${escapeHtml(initials || "—")}</span></span><img class="hv-cover-image" alt="" draggable="false" decoding="async" referrerpolicy="no-referrer" />`;
  }
  function allowedArtworkUrl(value) {
    try {
      const url = new URL(value);
      return url.protocol === "https:" && (url.hostname === "steamstatic.com" || url.hostname.endsWith(".steamstatic.com") || url.hostname === "steamcdn-a.akamaihd.net") ? url.href : null;
    } catch (_) { return null; }
  }
  function probeArtwork(url) {
    return new Promise(resolve => {
      const img = new Image(); let timer;
      const finish = success => { clearTimeout(timer); img.onload = img.onerror = null; if (!success) img.removeAttribute("src"); resolve(success ? url : null); };
      img.onload = () => finish(img.naturalWidth > 0); img.onerror = () => finish(false);
      img.referrerPolicy = "no-referrer";
      timer = setTimeout(() => finish(false), 8000);
      img.src = url;
    });
  }
  async function loadArtwork(meta) {
    if (meta?.local?.bytes?.length) {
      const url = URL.createObjectURL(new Blob([new Uint8Array(meta.local.bytes)], { type: meta.local.mime || "image/jpeg" }));
      if (await probeArtwork(url)) { artworkUrls.add(url); return url; }
      URL.revokeObjectURL(url);
    }
    for (const candidate of meta?.urls || []) {
      const url = allowedArtworkUrl(candidate);
      if (url && await probeArtwork(url)) return url;
    }
    if (meta?.appid) {
      const url = allowedArtworkUrl(await call("game_artwork_store_url", { appid: Number(meta.appid) }).catch(() => null));
      if (url) return probeArtwork(url);
    }
    return null;
  }
  function artworkFor(game) {
    const key = artworkKey(game);
    if (!artworkRequests.has(key)) artworkRequests.set(key, artworkJob(async () => {
      const meta = await call("game_artwork", { exePath: game.exe_path }).catch(() => null);
      if (!meta?.appid) return null;
      const assetKey = String(meta.appid);
      if (!artworkAssets.has(assetKey)) artworkAssets.set(assetKey, loadArtwork(meta).catch(() => null));
      return artworkAssets.get(assetKey);
    }));
    return artworkRequests.get(key);
  }
  function hydrateArtwork() {
    if (!$("#view-hypervisor")?.classList.contains("active") || !$('[data-hv-tab-panel="hypervisor"]')?.classList.contains("active")) return;
    document.querySelectorAll(".hv-cover[data-artwork-key]").forEach(cover => {
      const key = cover.dataset.artworkKey;
      if (!key || cover.dataset.artworkRequested === key) return;
      const game = state.games.find(game => artworkKey(game) === key);
      if (!game) return;
      cover.dataset.artworkRequested = key;
      const img = cover.querySelector("img");
      artworkFor(game).then(url => {
        if (!url || !cover.isConnected || cover.dataset.artworkKey !== key || !img?.isConnected) return;
        img.onload = () => { if (cover.dataset.artworkKey === key) cover.classList.add("has-artwork"); };
        img.onerror = () => { img.removeAttribute("src"); cover.classList.remove("has-artwork"); };
        img.src = url;
        if (img.complete && img.naturalWidth > 0) cover.classList.add("has-artwork");
      });
    });
  }
  function selectedArtwork(game) {
    const cover = $("#hv-selected-cover");
    if (!cover) return;
    const key = artworkKey(game);
    if (cover.dataset.artworkKey !== key || !cover.firstChild) {
      cover.dataset.artworkKey = key; delete cover.dataset.artworkRequested;
      cover.classList.remove("has-artwork"); cover.innerHTML = coverMarkup(game);
    }
    hydrateArtwork();
  }
  document.addEventListener("cgs:hv-tab-changed", event => { if (event.detail === "hypervisor") hydrateArtwork(); });
  window.addEventListener("pagehide", () => { artworkUrls.forEach(url => URL.revokeObjectURL(url)); artworkUrls.clear(); });

  function timeNow() {
    return new Date().toLocaleTimeString(window.cgsI18n?.locale?.() || "ru-RU", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  }

  function appendLog(kind, message) {
    const output = $("#hv-log");
    if (!output) return;
    const line = document.createElement("div");
    line.className = `hv-log-line ${kind || "info"}`;
    const time = document.createElement("time");
    time.textContent = timeNow();
    const text = document.createElement("span");
    text.textContent = String(message || "");
    line.append(time, text);
    output.appendChild(line);
    output.scrollTop = output.scrollHeight;
  }

  function setBusy(busy, label = "") {
    window.cgsReportBusy?.("hypervisor", busy);
    state.running = busy;
    ["#hv-add-game", "#hv-selected-verify"].forEach((selector) => {
      const button = $(selector);
      if (!button) return;
      button.disabled = busy || (selector === "#hv-selected-verify" && !state.selectedId);
    });
    updateLaunchButton();
    if (label) $("#hv-run-state").textContent = label;
    renderGames();
  }

  function updateLaunchButton() {
    const button = $("#hv-launch-button");
    if (!button) return;
    button.disabled = state.running || state.gameRunning || !state.selectedId;
    button.classList.toggle("game-running", state.gameRunning);
    button.classList.toggle("launching", state.launching);
    const label = button.querySelector("span:last-child");
    if (label) label.textContent = state.gameRunning ? "Игра запущена" : state.launching ? "Запуск..." : "Запустить";
  }

  function setGameRunning(running) {
    state.gameRunning = Boolean(running);
    updateLaunchButton();
  }

  const wait = (milliseconds) => new Promise((resolve) => window.setTimeout(resolve, milliseconds));

  async function monitorGameProcess(waitForStart = false) {
    const token = ++state.processMonitorToken;
    const selectedId = state.selectedId;
    let processSeen = !waitForStart && state.gameRunning;
    let startMisses = 0;

    while (token === state.processMonitorToken && selectedId === state.selectedId) {
      let running;
      try {
        running = await call("is_selected_game_running");
      } catch (error) {
        appendLog("warning", `Не удалось проверить процесс игры: ${error}`);
        setGameRunning(false);
        return;
      }

      if (running) {
        processSeen = true;
        setGameRunning(true);
      } else if (processSeen) {
        setGameRunning(false);
        appendLog("info", "Процесс игры завершён. Кнопка запуска снова доступна.");
        return;
      } else {
        startMisses += 1;
        if (startMisses >= 10) {
          setGameRunning(false);
          return;
        }
      }

      await wait(1500);
    }
  }

  function renderSteps() {
    $("#hv-steps").innerHTML = steps.map(([title, detail], index) => `
      <article class="hv-step" data-hv-step="${index + 1}">
        <span>${index + 1}</span><div><strong>${title}</strong><p>${detail}</p></div>
      </article>`).join("");
  }

  function resetSteps() {
    document.querySelectorAll("[data-hv-step]").forEach((item) => item.classList.remove("active", "done", "error"));
  }

  function activateStep(step) {
    const number = Number(step) || 1;
    document.querySelectorAll("[data-hv-step]").forEach((item) => {
      const current = Number(item.dataset.hvStep);
      item.classList.toggle("done", current < number);
      item.classList.toggle("active", current === number);
      item.classList.remove("error");
    });
  }

  function completeSteps() {
    document.querySelectorAll("[data-hv-step]").forEach((item) => {
      item.classList.remove("active", "error");
      item.classList.add("done");
    });
  }

  function markStepError() {
    const current = $(".hv-step.active") || $("[data-hv-step='1']");
    current?.classList.add("error");
    current?.classList.remove("active");
  }

  function pluralGames(count) {
    const n10 = count % 10;
    const n100 = count % 100;
    if (n10 === 1 && n100 !== 11) return `${count} игра`;
    if (n10 >= 2 && n10 <= 4 && !(n100 >= 12 && n100 <= 14)) return `${count} игры`;
    return `${count} игр`;
  }

  function selectedGame() {
    return state.games.find((game) => game.id === state.selectedId) || null;
  }

  function applyLibrary(library) {
    state.selectedId = library?.selected_id || null;
    state.games = Array.isArray(library?.games) ? library.games : [];
    renderGames();
  }

  function renderGames() {
    const list = $("#hv-game-list");
    const empty = $("#hv-empty");
    $("#hv-library-count").textContent = pluralGames(state.games.length);
    $("#hv-games-count").textContent = String(state.games.length);
    empty.classList.toggle("hidden", state.games.length > 0);
    list.classList.toggle("hidden", state.games.length === 0);

    list.innerHTML = state.games.map((game) => {
      const selected = game.id === state.selectedId;
      const confirm = state.confirmingRemove === game.id;
      return `
        <article class="hv-game-card ${selected ? "selected" : ""}" data-game-id="${escapeHtml(game.id)}">
          <button class="hv-game-symbol hv-cover hv-game-cover" data-artwork-key="${escapeHtml(artworkKey(game))}" data-hv-action="select" data-game-id="${escapeHtml(game.id)}" title="Выбрать игру" aria-label="${escapeHtml(game.name)}" aria-pressed="${selected}" ${state.running ? "disabled" : ""}>${coverMarkup(game)}</button>
          <div class="hv-game-main">
            <div class="hv-game-heading"><strong>${escapeHtml(game.name)}</strong><b class="${game.ready ? "ready" : ""}"><i></i>${game.ready ? "Готова к запуску" : "Нужна проверка"}</b></div>
            <div class="hv-game-path" title="${escapeHtml(game.exe_path)}">${escapeHtml(game.exe_path)}</div>
            <div class="hv-game-bottom">
              <div class="hv-game-profile"><span>ЗАПУСК</span><strong>Crocodile-HV</strong></div>
              <div class="hv-game-actions">
                ${selected ? '<span class="hv-active-game"><i></i>Активна</span>' : `<button class="hv-game-action select" data-hv-action="select" data-game-id="${escapeHtml(game.id)}" ${state.running ? "disabled" : ""}>Выбрать</button>`}
                <button class="hv-game-action" data-hv-action="verify" data-game-id="${escapeHtml(game.id)}" ${state.running ? "disabled" : ""}><span>↻</span> Проверить</button>
                <button class="hv-game-action danger ${confirm ? "confirm" : ""}" data-hv-action="remove" data-game-id="${escapeHtml(game.id)}" ${state.running ? "disabled" : ""}>${confirm ? "Точно удалить?" : "Удалить"}</button>
              </div>
            </div>
          </div>
        </article>`;
    }).join("");
    hydrateArtwork();
  }

  function renderStatus(status) {
    const game = status?.selected_game || selectedGame();
    refreshSteamLaunch(game?.id);
    selectedArtwork(game);
    $("#hv-admin-status").textContent = status?.admin ? "Admin" : "Через UAC";
    $("#hv-games-count").textContent = String(status?.games_count ?? state.games.length);
    if (!game) {
      state.processMonitorToken += 1;
      state.gameRunning = false;
      $("#hv-selected-title").textContent = "Игра не выбрана";
      $("#hv-selected-path").textContent = "Добавьте исполняемый файл игры.";
      $("#hv-selected-profile").textContent = "Ярлык: —";
      $("#hv-selected-state").textContent = "Нет игры";
      $("#hv-selected-state").className = "";
      $("#hv-ready-status").textContent = "Нет игры";
      $("#hv-selected-verify").disabled = true;
      updateLaunchButton();
      return;
    }
    if (!state.running && typeof status?.game_running === "boolean") {
      state.gameRunning = status.game_running;
    }
    $("#hv-selected-title").textContent = game.name;
    $("#hv-selected-path").textContent = game.exe_path;
    $("#hv-selected-profile").textContent = game.shortcut_path ? "Ярлык игры создан" : "Ярлык не создан";
    $("#hv-selected-state").textContent = game.ready ? "Готова" : "Нужна проверка";
    $("#hv-selected-state").className = game.ready ? "ready" : "";
    $("#hv-ready-status").textContent = game.ready ? "Готово" : "Проверить";
    $("#hv-selected-verify").disabled = state.running || !state.selectedId;
    updateLaunchButton();
  }

  async function refreshAll(silent = false) {
    try {
      const [library, status] = await Promise.all([call("list_games"), call("get_app_status")]);
      applyLibrary(library);
      renderStatus(status);
      if (status?.game_running && !state.running) monitorGameProcess(false);
      if (!silent) appendLog("success", "Библиотека игр обновлена.");
    } catch (error) {
      appendLog("error", `Не удалось обновить модуль: ${error}`);
    }
  }

  let steamStatus = null;
  let steamRequest = 0;
  let steamBusy = false;
  async function refreshSteamLaunch(id) {
    const token = ++steamRequest;
    steamStatus = null;
    const enable = $("#hv-steam-enable"), disable = $("#hv-steam-disable");
    const accountSelect = $("#hv-steam-account");
    if (!enable || !disable) return;
    enable.disabled = disable.disabled = true;
    $("#hv-steam-command").textContent = "";
    $("#hv-steam-status").textContent = id ? "Проверка настроек Steam…" : "Выберите игру из библиотеки Steam.";
    if (!id) return;
    try {
      const accounts = await call("steam_launch_accounts");
      if (token !== steamRequest || state.selectedId !== id) return;
      if (!Array.isArray(accounts) || !accounts.length) throw new Error("Не найдены аккаунты Steam.");
      const remembered = accountSelect.dataset.loaded ? accountSelect.value : localStorage.getItem("cgs-hv-steam-account");
      const preferred = accounts.filter(item => item.preferred);
      const chosen = accounts.find(item => item.id === remembered) || (preferred.length === 1 ? preferred[0] : accounts.length === 1 ? accounts[0] : null);
      accountSelect.replaceChildren(new Option("Выберите аккаунт", ""));
      accounts.forEach(item => accountSelect.add(new Option(`${item.name} · ${item.id}`, item.id)));
      accountSelect.dataset.loaded = "true";
      accountSelect.value = chosen?.id || "";
      if (!chosen) { $("#hv-steam-status").textContent = "Выберите аккаунт Steam в списке."; return; }
      const info = await call("steam_launch_status", { id, account: chosen.id });
      if (token !== steamRequest || state.selectedId !== id) return;
      if (!info || typeof info.enabled !== "boolean") throw new Error("Настройка запуска Steam недоступна.");
      steamStatus = info;
      $("#hv-steam-status").textContent = `${info.enabled ? "Crocodile-HV включён" : info.managed ? "Параметры изменены вне программы" : "Обычный запуск Steam"} · AppID ${info.appid} · аккаунт ${info.account}`;
      $("#hv-steam-command").textContent = info.command;
      enable.disabled = steamBusy || state.running || info.enabled;
      disable.disabled = steamBusy || state.running || !info.managed;
    } catch (error) {
      if (token === steamRequest) $("#hv-steam-status").textContent = String(error);
    }
  }
  async function changeSteamLaunch(enabled) {
    const id = state.selectedId;
    if (!id || !steamStatus || steamBusy || state.running) return;
    steamBusy = true;
    setBusy(true, "Перезапуск Steam");
    $("#hv-steam-account").disabled = true;
    $("#hv-steam-enable").disabled = $("#hv-steam-disable").disabled = true;
    $("#hv-steam-status").textContent = "Steam перезапускается, параметры запуска сохраняются…";
    try {
      const info = await call("set_steam_launch", { id, enabled, account: steamStatus.account });
      appendLog("success", enabled ? `Запуск из Steam настроен для AppID ${info.appid}. Steam открыт снова — нажмите «Играть».` : "Прежние параметры запуска восстановлены. Steam открыт снова.");
    } catch (error) {
      appendLog("error", String(error));
      if (window.cgsShowModal) await window.cgsShowModal("Запуск из Steam", String(error), { symbol: "!" });
    } finally {
      steamBusy = false;
      setBusy(false, "Ожидание");
      $("#hv-steam-account").disabled = false;
      await refreshSteamLaunch(state.selectedId);
    }
  }
  $("#hv-steam-enable")?.addEventListener("click", () => changeSteamLaunch(true));
  $("#hv-steam-disable")?.addEventListener("click", () => changeSteamLaunch(false));
  $("#hv-steam-account")?.addEventListener("change", event => {
    localStorage.setItem("cgs-hv-steam-account", event.target.value);
    refreshSteamLaunch(state.selectedId);
  });

  async function addGame() {
    if (state.running) return;
    try {
      const exePath = await call("select_game_exe");
      if (!exePath) return;
      setBusy(true, "Подготовка");
      appendLog("info", `Выбран EXE: ${exePath}`);
      const library = await call("add_game", { exePath });
      applyLibrary(library);
      await refreshAll(true);
      appendLog("success", "Crocodile-HV установлен в папку игры; ярлык создан на рабочем столе.");
      await window.cgsHvProtectionCheck?.();
    } catch (error) {
      appendLog("error", String(error));
    } finally {
      setBusy(false, "Ожидание");
    }
  }

  async function selectGame(id) {
    try {
      state.processMonitorToken += 1;
      setGameRunning(false);
      const library = await call("set_selected_game", { id });
      applyLibrary(library);
      await refreshAll(true);
    } catch (error) { appendLog("error", String(error)); }
  }

  async function verifyGame(id) {
    try {
      setBusy(true, "Проверка");
      const library = await call("verify_game", { id });
      applyLibrary(library);
      await refreshAll(true);
      appendLog("success", "Файлы игры проверены и восстановлены при необходимости.");
    } catch (error) { appendLog("error", String(error)); }
    finally { setBusy(false, "Ожидание"); }
  }

  async function removeGame(id) {
    if (state.confirmingRemove !== id) {
      state.confirmingRemove = id;
      renderGames();
      return;
    }
    try {
      const library = await call("remove_game", { id });
      state.confirmingRemove = "";
      applyLibrary(library);
      await refreshAll(true);
      appendLog("warning", "Игра удалена из библиотеки модуля. Файлы в папке игры не удалялись.");
    } catch (error) { appendLog("error", String(error)); }
  }

  async function launchSelected() {
    if (state.running || steamBusy || state.gameRunning || !state.selectedId) return;
    resetSteps();
    activateStep(1);
    state.launching = true;
    setBusy(true, "Запуск");
    appendLog("info", "Запускаю игру через Crocodile-HV.");
    let launchSucceeded = false;
    try {
      const report = await call("launch_selected_game");
      launchSucceeded = Boolean(report?.success);
      appendLog(report?.success ? "success" : "error", report?.message || "Сценарий завершён.");
      if (report?.success) {
        completeSteps();
        $("#hv-run-state").textContent = "Готово";
      } else {
        markStepError();
        $("#hv-run-state").textContent = "Ошибка";
      }
    } catch (error) {
      appendLog("error", String(error));
      markStepError();
      $("#hv-run-state").textContent = "Ошибка";
    } finally {
      state.launching = false;
      setBusy(false);
      if (launchSucceeded) {
        setGameRunning(true);
        monitorGameProcess(true);
      } else {
        setGameRunning(false);
      }
    }
  }

  function handleStationEvent(payload) {
    if (!payload) return;
    appendLog(payload.kind || "info", payload.message || "Событие модуля");
    if (payload.step) activateStep(payload.step);
    if (payload.kind === "error") markStepError();
  }

  async function copyLog() {
    const text = [...document.querySelectorAll("#hv-log .hv-log-line")]
      .map((line) => `${line.querySelector("time")?.textContent || ""} ${line.querySelector("span")?.textContent || ""}`.trim())
      .join("\n");
    if (!text) return appendLog("warning", "Журнал пока пуст.");
    try {
      await navigator.clipboard.writeText(text);
      appendLog("success", "Журнал скопирован.");
    } catch (error) { appendLog("error", `Не удалось скопировать журнал: ${error}`); }
  }

  function bindEvents() {
    $("#hv-add-game")?.addEventListener("click", addGame);
    $("#hv-help-button")?.addEventListener("click", () => {
      const message = [
        "1. Нажмите «Добавить игру» и выберите основной EXE игры.",
        "2. Crocodile-HV.exe появится в папке игры. На рабочем столе появится ярлык со значком игры.",
        "3. Открывайте игру через этот ярлык или кнопку «Запустить».",
        "4. Если карточка показывает «Нужна проверка», нажмите «Проверить».",
        "5. Для системных действий Crocodile-HV может запросить права администратора.",
      ].join("\n\n");
      if (typeof window.cgsShowModal === "function") {
        const modal = document.querySelector("#modal-backdrop .modal");
        modal?.classList.add("hv-help-modal");
        window.cgsShowModal("Как пользоваться Гипервизором", message, { symbol: "💡" })
          .finally(() => modal?.classList.remove("hv-help-modal"));
      } else {
        appendLog("info", message.replaceAll("\n\n", " "));
      }
    });
    $("#hv-launch-button")?.addEventListener("click", launchSelected);
    $("#hv-selected-verify")?.addEventListener("click", () => {
      if (state.selectedId) verifyGame(state.selectedId);
    });
    $("#hv-copy-log")?.addEventListener("click", copyLog);
    $("#hv-clear-log")?.addEventListener("click", () => { $("#hv-log").innerHTML = ""; });
    $("#hv-game-list")?.addEventListener("click", (event) => {
      const button = event.target.closest("[data-hv-action]");
      if (!button || button.disabled) return;
      const id = button.dataset.gameId;
      const action = button.dataset.hvAction;
      if (action === "select") selectGame(id);
      if (action === "verify") verifyGame(id);
      if (action === "remove") removeGame(id);
    });
    window.addEventListener("cgs:view-changed", (event) => {
      if (event.detail === "hypervisor") refreshAll(true);
    });
  }

  async function boot() {
    if (state.initialized) return;
    state.initialized = true;
    renderSteps();
    bindEvents();
    appendLog("info", "Модуль «Гипервизор» готов.");
    if (listen) {
      try { await listen("station-event", (event) => handleStationEvent(event.payload ?? event)); }
      catch (error) { appendLog("warning", `События запуска недоступны: ${error}`); }
    }
    await refreshAll(true);
    await window.cgsHvProtectionResume?.();
  }

  boot();
})();
