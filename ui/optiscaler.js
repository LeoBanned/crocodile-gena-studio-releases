(() => {
  "use strict";

  const $ = (id) => document.getElementById(id);
  const invoke = window.__TAURI__?.core?.invoke;
  const listen = window.__TAURI__?.event?.listen;
  const en = () => window.cgsI18n?.language === "en";
  const t = (ru, english) => (en() ? english : ru);

  const PROXIES = ["dxgi.dll", "winmm.dll"];

  const state = {
    games: [],
    badges: new Map(),
    libraryScanned: false,
    libraryScanning: false,
    extraLibrary: localStorage.getItem("optiExtraLibrary") || "",
    coverUrls: [],
    detail: false,
    inspecting: false,
    operating: false,
    channel: "nightly",
    releases: { stable: [], nightly: [] },
    releasesLoaded: { stable: false, nightly: false },
    releasesLoading: { stable: false, nightly: false },
    releasesError: "",
    selectedReleaseTag: "",
    mfgReleases: [],
    mfgReleasesLoaded: false,
    mfgReleasesLoading: false,
    mfgReleasesError: "",
    selectedMfgTag: "",
    xefgReleases: [],
    xefgReleasesLoaded: false,
    xefgReleasesLoading: false,
    xefgReleasesError: "",
    selectedXefgTag: "",
    addonMode: "both",
    localArchivePath: "",
    game: null,
    selectedExe: "",
    proxy: "dxgi.dll",
    config: {
      gpuPreset: "auto",
      upscaler: "auto",
      spoofing: "auto",
      shortcutKey: "0x2D",
      overlayMenu: true,
      showFps: false,
      fgEnabled: "auto",
      fgInput: "auto",
      fgOutput: "auto",
      fgNvgx: "auto",
      loadAsiPlugins: false,
      logToFile: false,
    },
    logs: [],
    cacheInfo: { bytes: 0, files: 0, loaded: false },
    cacheClearing: false,
    batchUpdating: false,
    batchCancelled: false,
    batchPrefix: "",
  };

  function errorText(err) {
    if (typeof err === "string") return err;
    return err?.message || t("Неизвестная ошибка", "Unknown error");
  }

  function toast(message, type = "success") {
    const stack = $("toast-stack");
    if (!stack) return;
    const item = document.createElement("div");
    item.className = `toast ${type}`;
    item.textContent = message;
    stack.appendChild(item);
    window.dispatchEvent(new CustomEvent("cgs:activity", { detail: { type } }));
    setTimeout(() => {
      item.style.opacity = "0";
      item.style.transform = "translateX(15px)";
      setTimeout(() => item.remove(), 250);
    }, 3600);
  }

  function reportBusy(id, busy) {
    window.dispatchEvent(new CustomEvent("cgs:busy-changed", { detail: { id, busy } }));
  }

  function formatSize(bytes) {
    if (!Number.isFinite(bytes) || bytes <= 0) return "";
    const mb = bytes / (1024 * 1024);
    return mb >= 1 ? `${mb.toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;
  }

  function formatFilesCount(count) {
    if (en()) return count === 1 ? "1 file" : `${count} files`;
    const mod10 = count % 10;
    const mod100 = count % 100;
    if (mod10 === 1 && mod100 !== 11) return `${count} файл`;
    if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return `${count} файла`;
    return `${count} файлов`;
  }

  function renderCacheBar() {
    const sizeEl = $("opti-cache-size");
    const clearBtn = $("opti-cache-clear");
    if (!sizeEl || !clearBtn) return;

    if (!state.cacheInfo.loaded) {
      sizeEl.textContent = t("Проверка размера кэша…", "Checking cache size…");
      clearBtn.disabled = true;
      clearBtn.textContent = t("Очистить кэш", "Clear cache");
      return;
    }

    clearBtn.title=t("Удаляет архивы и результаты анализа. Резервные копии сохранятся.","Removes archives and scan results. Backups are preserved.");
    const { bytes, files } = state.cacheInfo;
    if (bytes <= 0 || files <= 0) {
      sizeEl.textContent = t("Кэш пуст", "Cache is empty");
      clearBtn.disabled = true;
    } else {
      sizeEl.textContent = `${formatSize(bytes)} · ${formatFilesCount(files)}`;
      clearBtn.disabled = state.operating || state.cacheClearing;
    }
    clearBtn.textContent = state.cacheClearing
      ? t("Очистка…", "Clearing…")
      : t("Очистить кэш", "Clear cache");
  }

  async function refreshCacheInfo() {
    if (!invoke) return;
    try {
      const info = await invoke("optiscaler_cache_info");
      state.cacheInfo = {
        bytes: Number(info?.bytes) || 0,
        files: Number(info?.files) || 0,
        loaded: true,
      };
    } catch (_) {
      state.cacheInfo = { bytes: 0, files: 0, loaded: true };
    }
    renderCacheBar();
  }

  async function clearOptiscalerCache() {
    if (!invoke || state.operating || state.cacheClearing) return;
    state.cacheClearing = true;
    renderCacheBar();
    try {
      const res = await invoke("optiscaler_clear_cache");
      const freedBytes = Number(res?.freedBytes) || 0;
      state.cacheInfo = {
        bytes: Number(res?.remainingBytes) || 0,
        files: Number(res?.remainingFiles) || 0,
        loaded: true,
      };
      ["stable", "nightly"].forEach((ch) => {
        (state.releases[ch] || []).forEach((r) => {
          r.cached = false;
        });
      });
      (state.mfgReleases || []).forEach((r) => {
        r.cached = false;
      });
      (state.xefgReleases || []).forEach((r) => {
        r.cached = false;
      });
      renderReleases();
      renderMfgReleases();
      renderXefgReleases();
      const freedLabel = formatSize(freedBytes);
      toast(
        freedLabel
          ? t(`Кэш OptiScaler очищен (освобождено ${freedLabel})`, `OptiScaler cache cleared (${freedLabel} freed)`)
          : t("Кэш OptiScaler очищен", "OptiScaler cache cleared"),
        "success"
      );
    } catch (err) {
      toast(errorText(err), "error");
      await refreshCacheInfo();
    } finally {
      state.cacheClearing = false;
      renderCacheBar();
    }
  }

  function formatDate(iso) {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    return d.toLocaleDateString(en() ? "en-US" : "ru-RU", { day: "2-digit", month: "short", year: "numeric" });
  }

  function clearCovers() {
    state.coverUrls.forEach((url) => URL.revokeObjectURL(url));
    state.coverUrls = [];
  }

  function setLogs(lines) {
    state.logs = Array.isArray(lines) ? lines : [];
    const box = $("opti-log-box");
    if (!box) return;
    box.textContent = state.logs.join("\n");
    box.scrollTop = box.scrollHeight;
  }

  function currentExeObj() {
    if (!state.game?.exes?.length) return null;
    return state.game.exes.find((e) => e.path === state.selectedExe) || state.game.exes[0];
  }

  function setDetailMode(open) {
    state.detail = open;
    if (!open) showTools(false);
    $("view-optiscaler")?.classList.toggle("opti-detail", open);
    $("opti-library-panel")?.classList.toggle("hidden", open);
    $("opti-manual-panel")?.classList.toggle("hidden", open);
    $("opti-workspace")?.classList.toggle("hidden", !open);
    if (!open) {
      $("opti-workspace")?.classList.add("hidden");
    }
  }

  const LAUNCHER_ORDER = ["steam", "epic", "gog", "xbox", "ea", "ubisoft", "rockstar", "custom"];
  const LAUNCHER_BADGE = {
    steam: "STEAM",
    epic: "EPIC",
    gog: "GOG",
    xbox: "XBOX",
    ea: "EA",
    ubisoft: "UBI",
    rockstar: "R*",
    custom: "DIR",
  };

  let bridgeLatest = null;
  let sceneLatest = null;
  let sceneCheck = null;
  function checkSceneVersion() {
    if (!sceneCheck) {
      sceneCheck = invoke("optiscaler_scene_latest")
        .then(tag => { sceneLatest=tag; })
        .catch(() => { sceneLatest=null; })
        .finally(() => { sceneCheck=null; });
    }
    return sceneCheck;
  }

  function getBadgeUpdates(badge) {
    if (!badge?.installed) return [];
    if (badge.channel === "scene-feed") {
      return !badge.sceneFeedDisabled && window.cgsSceneUpdate(badge.version,sceneLatest)
        ? [{label:"Scene Feed",from:badge.version,to:sceneLatest}] : [];
    }
    const updates = [];
    if (badge.version) {
      const latest = state.releases.nightly?.[0]?.tag;
      if (latest && badge.version.trim().toLowerCase() !== latest.toLowerCase()) {
        updates.push({ label: "OptiScaler", from: badge.version, to: latest });
      }
    }
    if (badge.bridgeVersion && bridgeLatest && badge.bridgeVersion !== bridgeLatest) {
      updates.push({label:"UnityUpscalerBridge",from:badge.bridgeVersion,to:bridgeLatest});
    }
    if (badge.mfgVersion) {
      const latestMfg = state.mfgReleases?.[0]?.tag;
      if (latestMfg && badge.mfgVersion.trim().toLowerCase() !== latestMfg.toLowerCase()) {
        updates.push({ label: "MFG", from: badge.mfgVersion, to: latestMfg });
      }
    }
    if (badge.xefgVersion) {
      const latestXefg = state.xefgReleases?.[0]?.tag;
      if (latestXefg && badge.xefgVersion.trim().toLowerCase() !== latestXefg.toLowerCase()) {
        updates.push({ label: "dlssg-to-xefg", from: badge.xefgVersion, to: latestXefg });
      }
    }
    return updates;
  }

  function getOutdatedGames() {
    return state.games.filter((g) => getBadgeUpdates(state.badges.get(g.gameDir)).length > 0);
  }

  function batchBlocked() {
    return state.operating || state.libraryScanning || state.inspecting || state.batchUpdating ||
      state.releasesLoading.nightly || state.mfgReleasesLoading || state.xefgReleasesLoading;
  }

  function renderUpdateAllButton() {
    const btn = $("opti-update-all-btn");
    const label = $("opti-update-all-label");
    if (!btn) return;
    const count = getOutdatedGames().length;
    btn.classList.toggle("hidden", count === 0);
    btn.disabled = !count || batchBlocked();
    for (const id of ["opti-library-scan", "opti-library-folder"]) {
      const control = $(id);
      if (control) control.disabled = state.libraryScanning || state.batchUpdating;
    }
    if (label) {
      label.textContent = state.batchUpdating
        ? t("Обновление…", "Updating…")
        : t(`Обновить все (${count})`, `Update all (${count})`);
    }
  }

  function setBatchProgress(visible, text = "", meta = "", percent = null) {
    const wrap = $("opti-batch-progress");
    const textEl = $("opti-batch-text");
    const metaEl = $("opti-batch-meta");
    const bar = $("opti-batch-bar");
    if (!wrap) return;
    wrap.classList.toggle("hidden", !visible);
    if (!visible) return;
    if (textEl) textEl.textContent = text;
    if (metaEl) metaEl.textContent = meta;
    if (bar) {
      if (percent === null || percent === undefined) {
        bar.removeAttribute("value");
      } else {
        bar.value = Math.max(0, Math.min(100, percent));
      }
    }
  }

  async function updateAllOutdatedGames() {
    if (!invoke || batchBlocked()) return;
    const targets = getOutdatedGames();
    if (!targets.length) return;

    state.batchUpdating = true;
    state.batchCancelled = false;
    state.operating = true;
    reportBusy("opti-batch-update", true);
    renderLibrary();
    renderCacheBar();

    const cancelBtn = $("opti-batch-cancel");
    if (cancelBtn) {
      cancelBtn.disabled = false;
      cancelBtn.textContent = t("Отменить", "Cancel");
    }

    const latestOpti = state.releases.nightly?.[0] || null;
    const latestMfg = state.mfgReleases?.[0] || null;
    const latestXefg = state.xefgReleases?.[0] || null;

    let updatedCount = 0;
    const failedNames = [];

    try {
      for (let i = 0; i < targets.length; i++) {
        if (state.batchCancelled) break;
        const game = targets[i];
        const badge = state.badges.get(game.gameDir);
        const updates = getBadgeUpdates(badge);
        if (!updates.length) continue;

        const prefix = `[${i + 1}/${targets.length}] ${game.name}`;
        state.batchPrefix = prefix;
        const basePct = Math.round((i / targets.length) * 100);
        setBatchProgress(
          true,
          t(`${prefix}: чтение настроек…`, `${prefix}: reading config…`),
          `${i + 1}/${targets.length}`,
          basePct
        );

        try {
          const inspected = await invoke("optiscaler_inspect", { path: game.gameDir });
          if (state.batchCancelled) break;
          const exePath = inspected?.selectedExe || inspected?.exes?.[0]?.path;
          if (!exePath || !inspected.installed) {
            failedNames.push(game.name);
            continue;
          }

          if (badge.channel==="scene-feed" || inspected.installedChannel==="scene-feed") {
            if (badge.channel!=="scene-feed" || inspected.installedChannel!=="scene-feed" ||
                badge.version!==inspected.installedVersion || !window.cgsSceneUpdate(inspected.installedVersion,sceneLatest)) continue;
            setBatchProgress(true,prefix+" · Scene Feed "+sceneLatest,(i+1)+"/"+targets.length,null);
            const result=await invoke("optiscaler_scene_update",{exe:exePath});
            if (result?.rows?.some(row=>row.updated)) updatedCount++;
            continue;
          }
          const preservedConfig = {
            gpuPreset: "auto",
            upscaler: "auto",
            spoofing: inspected.config?.spoofing || "auto",
            shortcutKey: inspected.config?.shortcutKey || "0x2D",
            overlayMenu: inspected.config?.overlayMenu !== false,
            showFps: Boolean(inspected.config?.showFps),
            fgEnabled: inspected.config?.fgEnabled || "auto",
            fgInput: inspected.config?.fgInput || "auto",
            fgOutput: inspected.config?.fgOutput || "auto",
            fgNvgx: inspected.config?.fgNvgx || "auto",
            loadAsiPlugins: true,
            logToFile: Boolean(inspected.config?.logToFile),
          };
          const proxyDll = PROXIES.includes((inspected.installedProxy || "").toLowerCase())
            ? inspected.installedProxy.toLowerCase()
            : inspected.isVulkan
              ? "winmm.dll"
              : "dxgi.dll";

          // A component may have been removed or updated since the library scan.
          const current = getBadgeUpdates({
            installed: inspected.installed,
            version: inspected.installedVersion,
            bridgeVersion: inspected.bridgeVersion,
            mfgVersion: inspected.mfgUnlockerVersion,
            xefgVersion: inspected.xefgVersion,
          });
          const pending = updates.filter(u => current.some(c => c.label === u.label && c.from === u.from));
          if (!pending.length) continue;
          const needOpti = pending.some((u) => u.label === "OptiScaler");
          const needMfg = pending.some((u) => u.label === "MFG");
          const needXefg = pending.some((u) => u.label === "dlssg-to-xefg");

          const bundle = inspected.profile ? inspected.profile==="unity" : inspected.engine === "Unity";
          if (bundle && !latestOpti) throw new Error(t("Нет доступной сборки OptiScaler","No OptiScaler build available"));
          if ((needOpti || bundle) && latestOpti) {
            setBatchProgress(
              true,
              t(`${prefix}: OptiScaler ${latestOpti.tag}…`, `${prefix}: OptiScaler ${latestOpti.tag}…`),
              `${i + 1}/${targets.length}`,
              null
            );
            await invoke("optiscaler_install", {
              request: {
                exePath,
                channel: "nightly",
                version: latestOpti.tag,
                assetName: latestOpti.assetName,
                downloadUrl: latestOpti.downloadUrl,
                localArchivePath: null,
                proxyDll,
                config: preservedConfig,
              },
            });
            latestOpti.cached = true;
          }
          if (state.batchCancelled) break;

          if (!bundle && needMfg && latestMfg) {
            setBatchProgress(
              true,
              t(`${prefix}: MFG Unlocker ${latestMfg.tag}…`, `${prefix}: MFG Unlocker ${latestMfg.tag}…`),
              `${i + 1}/${targets.length}`,
              null
            );
            await invoke("optiscaler_install_mfg_unlocker", {
              exePath,
              version: latestMfg.tag,
              assetName: latestMfg.assetName,
              downloadUrl: latestMfg.downloadUrl,
            });
            latestMfg.cached = true;
          }
          if (state.batchCancelled) break;

          if (!bundle && needXefg && latestXefg) {
            setBatchProgress(
              true,
              t(`${prefix}: dlssg-to-xefg ${latestXefg.tag}…`, `${prefix}: dlssg-to-xefg ${latestXefg.tag}…`),
              `${i + 1}/${targets.length}`,
              null
            );
            await invoke("optiscaler_install_xefg", {
              exePath,
              version: latestXefg.tag,
              assetName: latestXefg.assetName,
              downloadUrl: latestXefg.downloadUrl,
            });
            latestXefg.cached = true;
          }

          if (!inspected.managed && !bundle && (needMfg || needXefg)) {
            await invoke("optiscaler_save_config", {
              request: { exePath, config: preservedConfig },
            });
          }

          updatedCount += 1;
        } catch (err) {
          const msg = errorText(err);
          if (msg.includes("отменена") || state.batchCancelled) {
            state.batchCancelled = true;
            break;
          }
          failedNames.push(game.name);
        }
      }

      if (state.batchCancelled) {
        toast(
          updatedCount > 0
            ? t(`Массовое обновление отменено (успело обновиться: ${updatedCount})`, `Batch update cancelled (updated: ${updatedCount})`)
            : t("Массовое обновление отменено", "Batch update cancelled"),
          "warning"
        );
      } else if (failedNames.length) {
        toast(
          t(
            `Обновлено игр: ${updatedCount}. Ошибки: ${failedNames.join(", ")}`,
            `Updated games: ${updatedCount}. Errors: ${failedNames.join(", ")}`
          ),
          "warning"
        );
      } else if (updatedCount > 0) {
        toast(
          t(`Обновлено игр: ${updatedCount} (настройки FG и Proxy сохранены)`, `Updated games: ${updatedCount} (FG settings & Proxy preserved)`),
          "success"
        );
      }
    } finally {
      // Keep the batch locked while re-reading versions, including after cancellation.
      await refreshLibraryBadges();
      state.batchUpdating = false;
      state.batchCancelled = false;
      state.batchPrefix = "";
      state.operating = false;
      setBatchProgress(false);
      reportBusy("opti-batch-update", false);
      refreshCacheInfo();
      renderLibrary();
      renderCacheBar();
    }
  }

  function refreshLibraryBadges() {
    if (!invoke || !state.games.length) return;
    return invoke("optiscaler_scan_badges", { gameDirs: state.games.map((g) => g.gameDir) })
      .then((badges) => {
        state.badges.clear();
        (badges || []).forEach((b) => state.badges.set(b.gameDir, b));
        if (!state.batchUpdating) renderLibrary();
      })
      .catch(() => {});
  }

  function launcherLabel(launcher, fallback) {
    if (launcher === "custom") return t("Папка пользователя", "Custom Folder");
    return fallback || launcher;
  }

  function renderLibrary() {
    const list = $("opti-game-list");
    const empty = $("opti-library-empty");
    const count = $("opti-library-count");
    const status = $("opti-library-status");
    if (!list || !empty) return;

    const query = ($("opti-library-search")?.value || "").trim().toLowerCase();
    const compatible = state.games.filter((g) => {
      const badge = state.badges.get(g.gameDir);
      return Boolean(badge?.installed || badge?.sceneFeedAvailable || (badge?.upscalers && badge.upscalers.length > 0));
    });
    const filtered = compatible.filter((g) =>
      `${g.name} ${g.appid || ""} ${g.launcherName || ""} ${g.gameDir} ${(state.badges.get(g.gameDir)?.upscalers || []).join(" ")}`.toLowerCase().includes(query)
    );
    if (count) count.textContent = String(filtered.length);

    clearCovers();
    list.replaceChildren();
    renderUpdateAllButton();

    if (!state.libraryScanned) {
      list.classList.add("hidden");
      empty.classList.remove("hidden");
      return;
    }

    if (!filtered.length) {
      list.classList.add("hidden");
      empty.classList.remove("hidden");
      if (status) {
        status.textContent = compatible.length
          ? t("По запросу игры не найдены.", "No matching games found.")
          : t("Игры с поддержкой DLSS / FSR / XeSS не найдены. Выберите папку вручную ниже.", "No games with DLSS / FSR / XeSS detected. Choose a folder manually below.");
      }
      return;
    }

    empty.classList.add("hidden");
    list.classList.remove("hidden");

    const grouped = new Map();
    for (const game of filtered) {
      const key = game.launcher || "steam";
      if (!grouped.has(key)) grouped.set(key, []);
      grouped.get(key).push(game);
    }

    const keys = [...grouped.keys()].sort((a, b) => {
      const ia = LAUNCHER_ORDER.indexOf(a);
      const ib = LAUNCHER_ORDER.indexOf(b);
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    });

    for (const key of keys) {
      const items = grouped.get(key) || [];
      if (!items.length) continue;

      const details = document.createElement("details");
      details.className = "opti-launcher-group";
      details.open = true;

      const summary = document.createElement("summary");
      summary.className = "opti-launcher-group-head";

      const titleWrap = document.createElement("div");
      titleWrap.className = "opti-launcher-group-title";
      const pill = document.createElement("span");
      pill.className = `opti-launcher-pill ${key}`;
      pill.textContent = LAUNCHER_BADGE[key] || key.toUpperCase();
      const heading = document.createElement("strong");
      heading.textContent = launcherLabel(key, items[0].launcherName);
      titleWrap.append(pill, heading);

      const metaWrap = document.createElement("div");
      metaWrap.className = "opti-launcher-group-meta";
      const num = document.createElement("span");
      num.textContent = String(items.length);
      metaWrap.appendChild(num);
      metaWrap.insertAdjacentHTML("beforeend", '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4"/></svg>');

      summary.append(titleWrap, metaWrap);
      details.appendChild(summary);

      const grid = document.createElement("div");
      grid.className = "opti-launcher-grid";

      for (const game of items) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "dlc-library-game";
        btn.disabled = state.inspecting || state.batchUpdating;

        const cover = document.createElement("div");
        cover.className = "dlc-library-cover";
        const fallback = document.createElement("span");
        if (key === "steam") {
          fallback.textContent = "🎮";
        } else {
          fallback.className = "opti-cover-tag";
          fallback.textContent = LAUNCHER_BADGE[key] || "GAME";
        }
        cover.appendChild(fallback);
        if (game.headerImage) {
          const img = document.createElement("img");
          img.alt = "";
          img.loading = "lazy";
          img.decoding = "async";
          img.draggable = false;
          img.onload = () => {
            if (img.naturalWidth > 0) cover.classList.add("has-artwork");
          };
          img.src = game.headerImage;
          if (img.complete && img.naturalWidth > 0) {
            cover.classList.add("has-artwork");
          }
          img.onerror = async () => {
            img.onerror = null;
            if (!invoke || !game.appid) return img.remove();
            try {
              const res = await invoke("steam_library_cover", {
                appid: Number(game.appid),
                steamPath: null,
              });
              if (!res?.bytes?.length || !img.isConnected) return img.remove();
              const blob = new Blob([new Uint8Array(res.bytes)], { type: res.mime || "image/jpeg" });
              const url = URL.createObjectURL(blob);
              state.coverUrls.push(url);
              img.src = url;
            } catch (_) {
              img.remove();
            }
          };
          cover.appendChild(img);
        }

        const copy = document.createElement("div");
        copy.className = "dlc-library-copy";
        const title = document.createElement("strong");
        title.textContent = game.name;
        const meta = document.createElement("small");
        meta.textContent = key === "steam" && game.appid
          ? `Steam · AppID ${game.appid}`
          : launcherLabel(key, game.launcherName);
        const pathEl = document.createElement("code");
        pathEl.textContent = game.gameDir;
        copy.append(title, meta, pathEl);

        const badge = state.badges.get(game.gameDir);
        const badgeRow = document.createElement("div");
        badgeRow.className = "opti-card-badges";
        if (badge?.sceneFeedAvailable) {
          const pill=document.createElement("span");
          pill.className="opti-tech-badge";
          pill.textContent="Scene Feed · BETA";
          badgeRow.appendChild(pill);
        }
        for (const tech of badge?.upscalers || []) {
          const techPill = document.createElement("span");
          techPill.className = `opti-tech-badge ${tech.toLowerCase()}`;
          techPill.textContent = tech;
          badgeRow.appendChild(techPill);
        }
        if (badge?.isVulkan) {
          const vkPill = document.createElement("span");
          vkPill.className = "opti-tech-badge vulkan";
          vkPill.textContent = "Vulkan";
          badgeRow.appendChild(vkPill);
        }
        if (badge?.installed) {
          const chip = document.createElement("span");
          chip.className = "opti-library-badge";
          chip.textContent = badge.version
            ? `OptiScaler ${badge.version}${badge.proxyDll ? ` · ${badge.proxyDll}` : ""}`
            : t("OptiScaler установлен", "OptiScaler installed");
          badgeRow.appendChild(chip);

          const updates = getBadgeUpdates(badge);
          if (updates.length) {
            const updChip = document.createElement("span");
            updChip.className = "opti-update-badge";
            const names = updates.map((u) => u.label).join(", ");
            updChip.textContent = t(`↑ Обновление: ${names}`, `↑ Update: ${names}`);
            updChip.title = updates.map((u) => `${u.label}: ${u.from} → ${u.to}`).join("\n");
            badgeRow.appendChild(updChip);
          }
        }
        if (badgeRow.children.length) copy.appendChild(badgeRow);

        const arrow = document.createElement("span");
        arrow.className = "dlc-library-arrow";
        arrow.textContent = "›";

        btn.append(cover, copy, arrow);
        btn.addEventListener("click", () => inspectGame(game.gameDir, game.name));
        grid.appendChild(btn);
      }

      details.appendChild(grid);
      list.appendChild(details);
    }
  }

  async function scanSteamLibrary() {
    if (!invoke || state.libraryScanning || state.batchUpdating) return;
    state.libraryScanning = true;
    reportBusy("opti-library-scan", true);
    renderUpdateAllButton();
    const status = $("opti-library-status");
    if (status) {
      status.textContent = t(
        "Сканируем Steam, Epic Games, GOG, Xbox, EA и Ubisoft и проверяем апскейлеры…",
        "Scanning Steam, Epic Games, GOG, Xbox, EA & Ubisoft and checking upscalers…"
      );
    }
    try {
      const [steamRes, otherRes] = await Promise.all([
        invoke("scan_installed_steam_games", { libraryPath: state.extraLibrary || null })
          .catch(() => state.extraLibrary ? invoke("scan_installed_steam_games", { libraryPath: null }) : { games: [] })
          .catch(() => ({ games: [] })),
        invoke("optiscaler_scan_launchers", { extraLibrary: state.extraLibrary || null }).catch(() => []),
      ]);

      const merged = [];
      const seenDirs = new Set();

      for (const g of Array.isArray(steamRes?.games) ? steamRes.games : []) {
        const key = (g.gameDir || "").trim().toLowerCase();
        if (!key || seenDirs.has(key)) continue;
        seenDirs.add(key);
        merged.push({ ...g, launcher: "steam", launcherName: "Steam" });
      }
      for (const g of Array.isArray(otherRes) ? otherRes : []) {
        const key = (g.gameDir || "").trim().toLowerCase();
        if (!key || seenDirs.has(key)) continue;
        seenDirs.add(key);
        merged.push({
          name: g.name,
          gameDir: g.gameDir,
          appid: g.appId || "",
          headerImage: "",
          launcher: g.launcher || "custom",
          launcherName: g.launcherName || "Other",
        });
      }

      state.games = merged;
      state.badges.clear();
      if (state.games.length) {
        const badges = await invoke("optiscaler_scan_badges", {
          gameDirs: state.games.map((g) => g.gameDir),
        });
        (badges || []).forEach((b) => state.badges.set(b.gameDir, b));
      }
      const hasScene = [...state.badges.values()].some(b=>b.channel==="scene-feed" && !b.sceneFeedDisabled);
      const hasBridge = [...state.badges.values()].some(b=>b.bridgeVersion);
      await Promise.all([hasScene && checkSceneVersion(),hasBridge && invoke("optiscaler_bridge_latest")
        .then(tag=>{bridgeLatest=tag;}).catch(()=>{bridgeLatest=null;})]);
      state.libraryScanned = true;
      const compatibleCount = state.games.filter((g) => {
        const b = state.badges.get(g.gameDir);
        return Boolean(b?.installed || b?.sceneFeedAvailable || (b?.upscalers && b.upscalers.length > 0));
      }).length;
      if (status) {
        status.textContent = t(
          `Найдено игр для OptiScaler: ${compatibleCount}. Игры сгруппированы по лаунчерам.`,
          `Games found for OptiScaler: ${compatibleCount}. Grouped by launcher.`
        );
        if (hasScene && !sceneLatest) status.textContent += t(" Не удалось проверить совместимую пару Scene Feed.", " Could not verify a matching Scene Feed release.");
      }
      renderLibrary();
    } catch (err) {
      if (status) status.textContent = errorText(err);
      toast(errorText(err), "error");
    } finally {
      state.libraryScanning = false;
      reportBusy("opti-library-scan", false);
      renderUpdateAllButton();
    }
  }

  function formatReleaseLabel(rel) {
    const parts = [rel.tag];
    const date = formatDate(rel.publishedAt);
    if (date) parts.push(date);
    const size = formatSize(rel.size);
    if (size) parts.push(size);
    if (rel.cached) parts.push(t("в кэше", "cached"));
    return parts.join(" · ");
  }

  function closeReleaseMenu() {
    const wrap = $("opti-release-dropdown");
    const trigger = $("opti-release-trigger");
    const menu = $("opti-release-menu");
    wrap?.classList.remove("open");
    trigger?.setAttribute("aria-expanded", "false");
    menu?.classList.add("hidden");
  }

  function hasOptiUpdate() {
    if (state.game?.installedChannel==="scene-feed") return false;
    const latest = state.releases.nightly?.[0]?.tag;
    if (!latest || !state.game?.installed) return false;
    const installedVer = (state.game?.installedVersion || "").trim();
    if (!installedVer) return false;
    return installedVer.toLowerCase() !== latest.toLowerCase();
  }

  function renderReleases() {
    const trigger = $("opti-release-trigger");
    const labelEl = $("opti-release-label");
    const menu = $("opti-release-menu");
    const status = $("opti-release-status");
    const pill = $("opti-release-update-pill");

    if (!trigger || !labelEl || !menu) return;
    const list = state.releases.nightly || [];
    const installed = Boolean(state.game?.installed);
    const installedVer = (state.game?.installedVersion || "").trim();
    const updateAvailable = hasOptiUpdate();
    menu.replaceChildren();
    closeReleaseMenu();

    const isChannelLoading = Boolean(state.releasesLoading.nightly);
    if (isChannelLoading && !list.length) {
      labelEl.textContent = t("Загрузка релизов с GitHub…", "Loading GitHub releases…");
      trigger.disabled = true;
    } else if (!list.length) {
      labelEl.textContent = t("Релизы недоступны — используйте локальный архив", "Releases unavailable — use a local archive");
      trigger.disabled = true;
    } else {
      trigger.disabled = Boolean(state.localArchivePath);
      if (!list.some((r) => r.tag === state.selectedReleaseTag)) {
        state.selectedReleaseTag = list[0].tag;
      }
      const current = list.find((r) => r.tag === state.selectedReleaseTag) || list[0];
      labelEl.textContent = formatReleaseLabel(current);
      list.forEach((rel, index) => {
        const opt = document.createElement("button");
        opt.type = "button";
        opt.role = "option";
        opt.className = "opti-dropdown-option";
        const isActive = rel.tag === state.selectedReleaseTag;
        const isNewest = index === 0 && (updateAvailable || !installed);
        const isCurrentInstalled = installed && installedVer && rel.tag.toLowerCase() === installedVer.toLowerCase();
        opt.classList.toggle("active", isActive);
        opt.classList.toggle("is-new", isNewest && updateAvailable);
        opt.setAttribute("aria-selected", String(isActive));

        const textSpan = document.createElement("span");
        textSpan.className = "opti-dropdown-option-text";
        textSpan.textContent = formatReleaseLabel(rel);
        opt.appendChild(textSpan);

        if (index === 0 && updateAvailable) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = "NEW";
          opt.appendChild(badge);
        } else if (isCurrentInstalled) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = t("УСТАНОВЛЕН", "INSTALLED");
          opt.appendChild(badge);
        } else if (index === 0) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = "LATEST";
          opt.appendChild(badge);
        }

        opt.addEventListener("click", () => {
          state.selectedReleaseTag = rel.tag;
          labelEl.textContent = formatReleaseLabel(rel);
          menu.querySelectorAll(".opti-dropdown-option").forEach((el) => {
            const selected = el === opt;
            el.classList.toggle("active", selected);
            el.setAttribute("aria-selected", String(selected));
          });
          closeReleaseMenu();
        });
        menu.appendChild(opt);
      });
    }

    if (pill) {
      if (updateAvailable && list[0]) {
        pill.textContent = t(`НОВАЯ ВЕРСИЯ · ${list[0].tag}`, `NEW VERSION · ${list[0].tag}`);
        pill.classList.remove("hidden");
      } else {
        pill.classList.add("hidden");
      }
    }

    const updateActions = $("opti-release-update-actions");
    const updateBtn = $("opti-update-btn");
    const showOptiUpdateBtn = Boolean(updateAvailable && list[0] && !state.localArchivePath);
    if (updateActions) {
      updateActions.classList.toggle("hidden", !showOptiUpdateBtn);
    }
    if (updateBtn) {
      updateBtn.disabled = state.operating || !state.selectedExe;
      if (list[0]) {
        updateBtn.textContent = t(`Обновить OptiScaler до ${list[0].tag}`, `Update OptiScaler to ${list[0].tag}`);
      }
    }

    if (status) {
      if (isChannelLoading) {
        status.textContent = t("Проверяем релизы на GitHub…", "Checking GitHub releases…");
        status.className = "opti-note";
      } else if (state.releasesError && !list.length) {
        status.textContent = state.releasesError;
        status.className = "opti-note error";
      } else if (state.releasesError) {
        status.textContent = t("Показан локальный кэш релизов (GitHub временно недоступен).", "Showing cached releases (GitHub temporarily unavailable).");
        status.className = "opti-note warning";
      } else {
        const verNote = installed && installedVer
          ? t(`Установлена: ${installedVer} · `, `Installed: ${installedVer} · `)
          : "";
        status.textContent = `${verNote}${t("Источник: optiscaler/OptiScaler-nightly", "Source: optiscaler/OptiScaler-nightly")}`;
        status.className = "opti-note";
      }
    }

    const chip = $("opti-local-chip");
    if (chip) {
      chip.classList.toggle("hidden", !state.localArchivePath);
      const span = chip.querySelector("span");
      if (span) span.textContent = state.localArchivePath.split(/[\\/]/).pop() || state.localArchivePath;
    }
  }

  function closeMfgMenu() {
    const wrap = $("opti-mfg-dropdown");
    const trigger = $("opti-mfg-trigger");
    const menu = $("opti-mfg-menu");
    wrap?.classList.remove("open");
    trigger?.setAttribute("aria-expanded", "false");
    menu?.classList.add("hidden");
  }

  function hasMfgUpdate() {
    const latest = state.mfgReleases[0]?.tag;
    if (!latest || !state.game?.mfgUnlockerInstalled) return false;
    const installedVer = (state.game?.mfgUnlockerVersion || "").trim();
    if (!installedVer) return false;
    return installedVer.toLowerCase() !== latest.toLowerCase();
  }

  function renderMfgReleases() {
    const trigger = $("opti-mfg-trigger");
    const labelEl = $("opti-mfg-label");
    const menu = $("opti-mfg-menu");
    const pill = $("opti-mfg-update-pill");
    const btn = $("opti-mfg-btn");
    const removeBtn = $("opti-mfg-remove-btn");
    const status = $("opti-mfg-status");
    if (!trigger || !labelEl || !menu) return;

    const list = state.mfgReleases || [];
    const installed = Boolean(state.game?.mfgUnlockerInstalled);
    const installedVer = state.game?.mfgUnlockerVersion || "";
    const updateAvailable = hasMfgUpdate();

    menu.replaceChildren();
    closeMfgMenu();

    if (state.mfgReleasesLoading && !list.length) {
      labelEl.textContent = t("Загрузка версий MFG Unlocker…", "Loading MFG Unlocker versions…");
      trigger.disabled = true;
    } else if (!list.length) {
      labelEl.textContent = t("Список версий недоступен (скачается последняя)", "Version list unavailable (will fetch latest)");
      trigger.disabled = true;
    } else {
      trigger.disabled = false;
      if (!list.some((r) => r.tag === state.selectedMfgTag)) {
        state.selectedMfgTag = list[0].tag;
      }
      const current = list.find((r) => r.tag === state.selectedMfgTag) || list[0];
      labelEl.textContent = formatReleaseLabel(current);
      list.forEach((rel, index) => {
        const opt = document.createElement("button");
        opt.type = "button";
        opt.role = "option";
        opt.className = "opti-dropdown-option";
        const isActive = rel.tag === state.selectedMfgTag;
        const isNewest = index === 0 && (updateAvailable || !installed);
        const isCurrentInstalled = installed && installedVer && rel.tag.toLowerCase() === installedVer.toLowerCase();
        opt.classList.toggle("active", isActive);
        opt.classList.toggle("is-new", isNewest && updateAvailable);
        opt.setAttribute("aria-selected", String(isActive));

        const textSpan = document.createElement("span");
        textSpan.className = "opti-dropdown-option-text";
        textSpan.textContent = formatReleaseLabel(rel);
        opt.appendChild(textSpan);

        if (index === 0 && updateAvailable) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = "NEW";
          opt.appendChild(badge);
        } else if (isCurrentInstalled) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = t("УСТАНОВЛЕН", "INSTALLED");
          opt.appendChild(badge);
        } else if (index === 0) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = "LATEST";
          opt.appendChild(badge);
        }

        opt.addEventListener("click", () => {
          state.selectedMfgTag = rel.tag;
          labelEl.textContent = formatReleaseLabel(rel);
          menu.querySelectorAll(".opti-dropdown-option").forEach((el) => {
            const selected = el === opt;
            el.classList.toggle("active", selected);
            el.setAttribute("aria-selected", String(selected));
          });
          closeMfgMenu();
          renderMfgControlsOnly();
        });
        menu.appendChild(opt);
      });
    }

    if (pill) {
      if (updateAvailable) {
        pill.textContent = t(`НОВАЯ ВЕРСИЯ · ${list[0].tag}`, `NEW VERSION · ${list[0].tag}`);
        pill.classList.remove("hidden");
      } else {
        pill.classList.add("hidden");
      }
    }

    if (btn || removeBtn || status) {
      renderMfgControlsOnly();
    }
  }

  function renderMfgControlsOnly() {
    const mfgBtn = $("opti-mfg-btn");
    const removeBtn = $("opti-mfg-remove-btn");
    const mfgStatus = $("opti-mfg-status");
    const installed = Boolean(state.game?.mfgUnlockerInstalled);
    const installedVer = state.game?.mfgUnlockerVersion || "";
    const selectedTag = state.selectedMfgTag || state.mfgReleases[0]?.tag || "";
    const updateAvailable = hasMfgUpdate();
    const isDifferent = Boolean(
      installed && installedVer && selectedTag && selectedTag.toLowerCase() !== installedVer.toLowerCase()
    );

    if (mfgBtn) {
      mfgBtn.disabled = state.operating || !state.selectedExe;
      const showAction = !installed || updateAvailable || isDifferent;
      mfgBtn.classList.toggle("hidden", !showAction);
      mfgBtn.classList.toggle("opti-btn-update", installed && (updateAvailable || isDifferent));
      if (!installed) {
        mfgBtn.textContent = t("Установить плагин", "Install plugin");
      } else if (updateAvailable && selectedTag.toLowerCase() === (state.mfgReleases[0]?.tag || "").toLowerCase()) {
        mfgBtn.textContent = t(`Обновить до ${selectedTag}`, `Update to ${selectedTag}`);
      } else if (isDifferent) {
        mfgBtn.textContent = t(`Установить ${selectedTag}`, `Install ${selectedTag}`);
      }
    }
    if (removeBtn) {
      removeBtn.classList.toggle("hidden", !installed);
      removeBtn.disabled = state.operating || !state.selectedExe;
    }
    if (mfgStatus) {
      const verNote = installedVer ? ` (${installedVer})` : "";
      mfgStatus.innerHTML = installed
        ? t(
            `Установлен <code>MFGUnlocker.asi</code>${verNote} · <code>LoadAsiPlugins=true</code>.`,
            `Installed <code>MFGUnlocker.asi</code>${verNote} · <code>LoadAsiPlugins=true</code>.`
          )
        : t(
            "Ставит <code>MFGUnlocker.asi</code> в <code>optiscaler\\plugins</code> и включает <code>LoadAsiPlugins=true</code>.",
            "Installs <code>MFGUnlocker.asi</code> into <code>optiscaler\\plugins</code> and enables <code>LoadAsiPlugins=true</code>."
          );
    }
    renderAddonMode();
  }

  async function loadMfgReleases(refresh = false) {
    if (!invoke || state.mfgReleasesLoading) return;
    state.mfgReleasesLoading = true;
    state.mfgReleasesError = "";
    renderMfgReleases();
    try {
      const res = await invoke("optiscaler_mfg_releases", { refresh });
      state.mfgReleases = Array.isArray(res?.releases) ? res.releases : [];
      state.mfgReleasesLoaded = true;
      state.mfgReleasesError = res?.stale && res?.error ? res.error : "";
    } catch (err) {
      state.mfgReleasesError = errorText(err);
    } finally {
      state.mfgReleasesLoading = false;
      renderMfgReleases();
      if (state.libraryScanned) renderLibrary();
      refreshCacheInfo();
    }
  }

  function closeXefgMenu() {
    const wrap = $("opti-xefg-dropdown");
    const trigger = $("opti-xefg-trigger");
    const menu = $("opti-xefg-menu");
    wrap?.classList.remove("open");
    trigger?.setAttribute("aria-expanded", "false");
    menu?.classList.add("hidden");
  }

  function hasXefgUpdate() {
    const latest = state.xefgReleases[0]?.tag;
    if (!latest || !state.game?.xefgInstalled) return false;
    const installedVer = (state.game?.xefgVersion || "").trim();
    if (!installedVer) return false;
    return installedVer.toLowerCase() !== latest.toLowerCase();
  }

  function renderXefgReleases() {
    const trigger = $("opti-xefg-trigger");
    const labelEl = $("opti-xefg-label");
    const menu = $("opti-xefg-menu");
    const pill = $("opti-xefg-update-pill");
    if (!trigger || !labelEl || !menu) return;

    const list = state.xefgReleases || [];
    const installed = Boolean(state.game?.xefgInstalled);
    const installedVer = state.game?.xefgVersion || "";
    const updateAvailable = hasXefgUpdate();

    menu.replaceChildren();
    closeXefgMenu();

    if (state.xefgReleasesLoading && !list.length) {
      labelEl.textContent = t("Загрузка версий dlssg-to-xefg…", "Loading dlssg-to-xefg versions…");
      trigger.disabled = true;
    } else if (!list.length) {
      labelEl.textContent = t("Список версий недоступен (скачается последняя)", "Version list unavailable (will fetch latest)");
      trigger.disabled = true;
    } else {
      trigger.disabled = false;
      if (!list.some((r) => r.tag === state.selectedXefgTag)) {
        state.selectedXefgTag = list[0].tag;
      }
      const current = list.find((r) => r.tag === state.selectedXefgTag) || list[0];
      labelEl.textContent = formatReleaseLabel(current);
      list.forEach((rel, index) => {
        const opt = document.createElement("button");
        opt.type = "button";
        opt.role = "option";
        opt.className = "opti-dropdown-option";
        const isActive = rel.tag === state.selectedXefgTag;
        const isNewest = index === 0 && (updateAvailable || !installed);
        const isCurrentInstalled = installed && installedVer && rel.tag.toLowerCase() === installedVer.toLowerCase();
        opt.classList.toggle("active", isActive);
        opt.classList.toggle("is-new", isNewest && updateAvailable);
        opt.setAttribute("aria-selected", String(isActive));

        const textSpan = document.createElement("span");
        textSpan.className = "opti-dropdown-option-text";
        textSpan.textContent = formatReleaseLabel(rel);
        opt.appendChild(textSpan);

        if (index === 0 && updateAvailable) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = "NEW";
          opt.appendChild(badge);
        } else if (isCurrentInstalled) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = t("УСТАНОВЛЕН", "INSTALLED");
          opt.appendChild(badge);
        } else if (index === 0) {
          const badge = document.createElement("span");
          badge.className = "opti-option-badge";
          badge.textContent = "LATEST";
          opt.appendChild(badge);
        }

        opt.addEventListener("click", () => {
          state.selectedXefgTag = rel.tag;
          labelEl.textContent = formatReleaseLabel(rel);
          menu.querySelectorAll(".opti-dropdown-option").forEach((el) => {
            const selected = el === opt;
            el.classList.toggle("active", selected);
            el.setAttribute("aria-selected", String(selected));
          });
          closeXefgMenu();
          renderXefgControlsOnly();
        });
        menu.appendChild(opt);
      });
    }

    if (pill) {
      if (updateAvailable) {
        pill.textContent = t(`НОВАЯ ВЕРСИЯ · ${list[0].tag}`, `NEW VERSION · ${list[0].tag}`);
        pill.classList.remove("hidden");
      } else {
        pill.classList.add("hidden");
      }
    }

    renderXefgControlsOnly();
  }

  function renderXefgControlsOnly() {
    const xefgBtn = $("opti-xefg-btn");
    const removeBtn = $("opti-xefg-remove-btn");
    const statusEl = $("opti-xefg-status");
    const installed = Boolean(state.game?.xefgInstalled);
    const installedVer = state.game?.xefgVersion || "";
    const dllName = state.game?.xefgDllName || "dlssg_to_xefg_intel_is_better.dll";
    const selectedTag = state.selectedXefgTag || state.xefgReleases[0]?.tag || "";
    const updateAvailable = hasXefgUpdate();
    const isDifferent = Boolean(
      installed && installedVer && selectedTag && selectedTag.toLowerCase() !== installedVer.toLowerCase()
    );

    if (xefgBtn) {
      xefgBtn.disabled = state.operating || !state.selectedExe;
      const showAction = !installed || updateAvailable || isDifferent;
      xefgBtn.classList.toggle("hidden", !showAction);
      xefgBtn.classList.toggle("opti-btn-update", installed && (updateAvailable || isDifferent));
      if (!installed) {
        xefgBtn.textContent = t("Установить DLL", "Install DLL");
      } else if (updateAvailable && selectedTag.toLowerCase() === (state.xefgReleases[0]?.tag || "").toLowerCase()) {
        xefgBtn.textContent = t(`Обновить до ${selectedTag}`, `Update to ${selectedTag}`);
      } else if (isDifferent) {
        xefgBtn.textContent = t(`Установить ${selectedTag}`, `Install ${selectedTag}`);
      }
    }
    if (removeBtn) {
      removeBtn.classList.toggle("hidden", !installed);
      removeBtn.disabled = state.operating || !state.selectedExe;
    }
    if (statusEl) {
      const verNote = installedVer ? ` (${installedVer})` : "";
      statusEl.innerHTML = installed
        ? t(
            `Установлен <code>${dllName}</code>${verNote} в <code>optiscaler\\custom\\FakeMichau\\dlssg</code>.`,
            `Installed <code>${dllName}</code>${verNote} in <code>optiscaler\\custom\\FakeMichau\\dlssg</code>.`
          )
        : t(
            "Ставит DLL из архива в <code>optiscaler\\custom\\FakeMichau\\dlssg</code>.",
            "Extracts DLL from archive into <code>optiscaler\\custom\\FakeMichau\\dlssg</code>."
          );
    }
    renderAddonMode();
  }

  function renderAddonMode() {
    const mfgInstalled = Boolean(state.game?.mfgUnlockerInstalled);
    const xefgInstalled = Boolean(state.game?.xefgInstalled);
    const installedMfgVer = (state.game?.mfgUnlockerVersion || "").trim().toLowerCase();
    const installedXefgVer = (state.game?.xefgVersion || "").trim().toLowerCase();
    const selectedMfgTag = (state.selectedMfgTag || state.mfgReleases[0]?.tag || "").trim().toLowerCase();
    const selectedXefgTag = (state.selectedXefgTag || state.xefgReleases[0]?.tag || "").trim().toLowerCase();

    const bothBtn = $("opti-both-btn");
    const bothRemoveBtn = $("opti-both-remove-btn");
    const mfgUpdate = hasMfgUpdate();
    const xefgUpdate = hasXefgUpdate();
    const allInstalled = mfgInstalled && xefgInstalled;
    const anyUpdate = mfgUpdate || xefgUpdate;
    const mfgDifferent = Boolean(mfgInstalled && installedMfgVer && selectedMfgTag && selectedMfgTag !== installedMfgVer);
    const xefgDifferent = Boolean(xefgInstalled && installedXefgVer && selectedXefgTag && selectedXefgTag !== installedXefgVer);
    const anyDifferent = mfgDifferent || xefgDifferent;

    if (bothBtn) {
      const showBtn = !allInstalled || anyUpdate || anyDifferent;
      bothBtn.classList.toggle("hidden", !showBtn);
      bothBtn.disabled = state.operating || !state.selectedExe;
      bothBtn.classList.toggle("opti-btn-update", allInstalled && (anyUpdate || anyDifferent));
      if (!allInstalled) {
        bothBtn.textContent = t("Установить модули FG", "Install FG add-ons");
      } else if (anyUpdate) {
        bothBtn.textContent = t("Обновить модули FG", "Update FG add-ons");
      } else {
        bothBtn.textContent = t("Установить выбранную версию", "Install selected version");
      }
    }
    if (bothRemoveBtn) {
      bothRemoveBtn.classList.toggle("hidden", !allInstalled);
      bothRemoveBtn.disabled = state.operating || !state.selectedExe;
      bothRemoveBtn.textContent = t("Удалить модули FG", "Remove FG add-ons");
    }
    renderProfileCards();
  }

  async function loadXefgReleases(refresh = false) {
    if (!invoke || state.xefgReleasesLoading) return;
    state.xefgReleasesLoading = true;
    state.xefgReleasesError = "";
    renderXefgReleases();
    try {
      const res = await invoke("optiscaler_xefg_releases", { refresh });
      state.xefgReleases = Array.isArray(res?.releases) ? res.releases : [];
      state.xefgReleasesLoaded = true;
      state.xefgReleasesError = res?.stale && res?.error ? res.error : "";
    } catch (err) {
      state.xefgReleasesError = errorText(err);
    } finally {
      state.xefgReleasesLoading = false;
      renderXefgReleases();
      if (state.libraryScanned) renderLibrary();
      refreshCacheInfo();
    }
  }

  async function loadReleases(channel = state.channel, refresh = false) {
    if (!invoke || state.releasesLoading[channel]) return;
    state.releasesLoading[channel] = true;
    state.releasesError = "";
    renderReleases();
    try {
      const res = await invoke("optiscaler_releases", { channel, refresh });
      state.releases[channel] = Array.isArray(res?.releases) ? res.releases : [];
      state.releasesLoaded[channel] = true;
      state.releasesError = res?.stale && res?.error ? res.error : "";
    } catch (err) {
      state.releasesError = errorText(err);
    } finally {
      state.releasesLoading[channel] = false;
      renderReleases();
      if (state.libraryScanned) renderLibrary();
      refreshCacheInfo();
    }
  }

  function renderProxies() {
    const container = $("opti-proxy-grid");
    const note = $("opti-proxy-note");
    const dest = $("opti-proxy-destination");
    if (!container) return;

    const exe = currentExeObj();
    const conflicts = new Set((exe?.existingProxies || []).map((p) => p.toLowerCase()));
    container.replaceChildren();

    for (const proxy of PROXIES) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "opti-proxy-pill";
      btn.textContent = proxy;
      const isActive = state.proxy.toLowerCase() === proxy;
      const isConflict = conflicts.has(proxy);
      btn.classList.toggle("active", isActive);
      btn.classList.toggle("conflict", isConflict);
      btn.setAttribute("aria-pressed", String(isActive));
      btn.addEventListener("click", () => {
        state.proxy = proxy;
        renderProxies();
      });
      container.appendChild(btn);
    }

    if (dest) {
      dest.textContent = exe?.installDir ? `${exe.installDir}\\${state.proxy}` : "—";
    }
    if (note) {
      const isVulkan = Boolean(state.game?.isVulkan);
      if (conflicts.has(state.proxy.toLowerCase())) {
        note.textContent = t(
          `В папке уже есть сторонний ${state.proxy}. Перед заменой будет создана резервная копия в .cgs-optiscaler-backup, либо выберите другой proxy DLL.`,
          `A foreign ${state.proxy} already exists in this folder. A backup will be saved in .cgs-optiscaler-backup before replacing, or choose another proxy DLL.`
        );
        note.className = "opti-note warning";
      } else if (isVulkan && state.proxy.toLowerCase() === "winmm.dll") {
        note.textContent = t(
          "Обнаружена игра на Vulkan — автоматически выбран winmm.dll для корректной работы OptiScaler и всех функций плагинов.",
          "Vulkan game detected — winmm.dll selected automatically so OptiScaler and all plugin features work properly."
        );
        note.className = "opti-note opti-note-info";
      } else if (isVulkan) {
        note.textContent = t(
          "Обнаружена игра на Vulkan — с dxgi.dll OptiScaler и плагины могут не работать. Рекомендуется выбрать winmm.dll.",
          "Vulkan game detected — OptiScaler and plugins may not work with dxgi.dll. Selecting winmm.dll is recommended."
        );
        note.className = "opti-note warning";
      } else {
        note.textContent = t(
          "dxgi.dll — для большинства игр.\nwinmm.dll — для игр на Vulkan, чтобы работал OptiScaler и все функции плагинов, а также если dxgi.dll занят ReShade.",
          "dxgi.dll — for most games.\nwinmm.dll — for Vulkan games so OptiScaler and all plugin features work, or if dxgi.dll is used by ReShade."
        );
        note.className = "opti-note";
      }
    }
  }

  function isUnity() { return state.game?.profile ? state.game.profile==="unity" : state.game?.engine==="Unity"; }

  function renderFgOptions(select, choices, value) {
    select.replaceChildren(...Object.entries(choices).map(([v,label]) => new Option(label,v)));
    // Keep an existing INI value visible without offering it as a new choice.
    if (!Object.hasOwn(choices,value)) {
      const current = new Option(value,value);
      current.hidden = current.disabled = true;
      select.add(current);
    }
    select.value = value;
  }

  function renderFg() {
    for (const [field, , id, choices] of window.cgsFgFields(isUnity())) {
      const select = $(id);
      const value = state.config[field] || "auto";
      renderFgOptions(select, choices, value);
      select.disabled = state.operating;
    }
    $("opti-fg-nvgx-hint").textContent = t("Изменения FG могут потребовать перезапуска игры.", "FG changes may require restarting the game.");
  }

  let pendingFg = Promise.resolve();
  function changeFg(field, value) {
    const exe = state.selectedExe;
    const game = state.game;
    const previous = state.config[field];
    state.config[field] = value;
    renderFg();
    renderProfileCards();
    if (!invoke || !game?.installed || !exe || state.operating) return;
    pendingFg = pendingFg.then(async () => {
      try {
        const raw = await invoke("optiscaler_fg_change", {exe, resolved:null, field, value});
        if (game !== state.game || exe !== state.selectedExe) return;
        game.rawIni = raw;
        if ($("opti-raw-ini")) $("opti-raw-ini").value = raw;
        flashAutosaveBadge(t("Сохранено","Saved"));
      } catch(err) {
        if (game === state.game && exe === state.selectedExe && state.config[field] === value) {
          state.config[field] = previous;
          renderFg();
        }
        toast(errorText(err),"error");
      }
    });
  }

  function renderConfigControls() {
    const upscaler = $("opti-upscaler");
    if (upscaler) upscaler.value = "auto";
    const spoofing = $("opti-spoofing");
    if (spoofing) spoofing.value = state.config.spoofing || "auto";
    const fgEnabled = $("opti-fg-enabled");
    if (fgEnabled) renderFgOptions(fgEnabled, {true:t("Включено","On")}, state.config.fgEnabled || "auto");
    renderFg();
    renderMfgControlsOnly();
    renderXefgControlsOnly();
    const shortcut = $("opti-shortcut");
    if (shortcut) shortcut.value = state.config.shortcutKey || "0x2D";
    const overlay = $("opti-overlay-menu");
    if (overlay) overlay.checked = state.config.overlayMenu !== false;
    const fps = $("opti-show-fps");
    if (fps) fps.checked = Boolean(state.config.showFps);
    const logToFile = $("opti-log-to-file");
    if (logToFile) logToFile.checked = Boolean(state.config.logToFile);
    renderProfileCards();
  }

  function renderProfileCards() {
    const mode = state.addonMode || "mfg";
    const needMfg = mode === "mfg" || mode === "both";
    const needXefg = mode === "xefg" || mode === "both";
    const installed = Boolean(
      state.game?.installed &&
      (!needMfg || state.game?.mfgUnlockerInstalled) &&
      (!needXefg || state.game?.xefgInstalled)
    );
    const fgIn = (state.config.fgInput || "").toLowerCase();
    const fgOut = (state.config.fgOutput || "").toLowerCase();
    const fgNvgx = (state.config.fgNvgx || "").toLowerCase();
    document.querySelectorAll("[data-opti-profile]").forEach((btn) => {
      const id = btn.dataset.optiProfile;
      btn.disabled = state.operating || !state.selectedExe;
      const isActive =
        installed &&
        fgNvgx === "mfgunlocker" &&
        ((id === "no_fg" && fgIn === "upscaler" && fgOut === "dlssg") ||
          (id === "with_fg" && fgIn === "nvngxfg"));
      btn.classList.toggle("active", isActive);
    });
  }

  function renderDetail() {
    const game = state.game;
    if (!game) return;

    const sceneInstalled=game.installedChannel==="scene-feed";
    const scene=game.profile ? game.profile==="scene-feed" : !isUnity() && (sceneInstalled || (!game.installed && game.sceneFeedAvailable));
    $("opti-workspace").classList.toggle("scene-game", Boolean(scene));
    $("scene-pack").classList.toggle("hidden", !scene);
    renderSceneButton(game);
    $("scene-description").textContent=sceneInstalled
      ? game.installedVersion + " · " + t("Proxy DLL и MFGUnlocker обновляются вместе. Настройки сохраняются.","Proxy DLL and MFGUnlocker update together. Settings are preserved.")
      : t("Для игр без встроенного апскейлера. Плагин ищет данные для масштабирования и генерации кадров. Совместимость зависит от игры. Перед установкой закройте игру.","For games without native upscaling. The plugin looks for data for upscaling and frame generation. Compatibility varies. Close the game first.");
    $("scene-components").textContent=t("Nightly с полным набором Streamline, специальной Proxy DLL и одним плагином MFGUnlocker.asi.","Nightly with full Streamline, a matched proxy DLL and MFGUnlocker.asi as the only plugin.");
    $("opti-workspace").classList.toggle("unity-game", isUnity());
    $("unity-pack").classList.toggle("hidden", !isUnity());
    if (isUnity()) {
      if (rr.open) showTools(false);
      $("unity-pack-status").textContent = game.unityBridgeInstalled && game.mfgUnlockerInstalled && game.xefgInstalled
        ? [t("Комплект установлен","Bundle installed"), game.bridgeVersion && "Bridge "+game.bridgeVersion, game.mfgUnlockerVersion && "MFGUnlocker " + game.mfgUnlockerVersion,
           game.xefgVersion && "dlssg-to-xefg " + game.xefgVersion].filter(Boolean).join(" · ")
        : t("Все три компонента установятся вместе с OptiScaler.", "All three components will install with OptiScaler.");
      $("unity-pack-note").textContent = "Upscaler → DLSS-G → MFGUnlocker · " +
        t("При установке загружаются последние версии компонентов.", "Installation downloads the latest component versions.");
    }
    const titleEl = $("opti-game-title");
    if (titleEl) titleEl.textContent = game.gameName;
    const engineEl = $("opti-engine-value");
    if (engineEl) engineEl.textContent = game.engine || "—";
    const exeCountEl = $("opti-exe-count");
    if (exeCountEl) exeCountEl.textContent = String(game.exes?.length || 0);

    const stateChip = $("opti-state-chip");
    if (stateChip) {
      if (game.installed) {
        const ver = game.installedVersion ? ` ${game.installedVersion}` : "";
        const prx = game.installedProxy ? ` · ${game.installedProxy}` : "";
        stateChip.textContent = t(`УСТАНОВЛЕН${ver}${prx}`, `INSTALLED${ver}${prx}`);
        stateChip.classList.add("installed");
      } else {
        stateChip.textContent = t("НЕ УСТАНОВЛЕН", "NOT INSTALLED");
        stateChip.classList.remove("installed");
      }
    }

    const tags = $("opti-upscaler-tags");
    if (tags) {
      tags.replaceChildren();
      const list = game.detectedUpscalers || [];
      if (!list.length) {
        const span = document.createElement("span");
        span.className = "opti-upscaler-tag";
        span.textContent = t("Встроенные апскейлеры не обнаружены", "No built-in upscalers detected");
        tags.appendChild(span);
      } else {
        list.forEach((label) => {
          const span = document.createElement("span");
          span.className = `opti-tech-badge ${label.toLowerCase()}`;
          span.textContent = label;
          tags.appendChild(span);
        });
      }
    }

    const exeSelect = $("opti-exe-select");
    if (exeSelect) {
      exeSelect.replaceChildren();
      if (!game.exes?.length) {
        const opt = document.createElement("option");
        opt.value = "";
        opt.textContent = t("EXE-файлы не найдены", "No EXE files found");
        exeSelect.appendChild(opt);
        exeSelect.disabled = true;
      } else {
        exeSelect.disabled = false;
        game.exes.forEach((exe) => {
          const opt = document.createElement("option");
          opt.value = exe.path;
          const tag = exe.hasOptiscaler ? ` [${exe.installedVersion || "OptiScaler"}]` : "";
          opt.textContent = `${exe.relativePath}${tag}`;
          exeSelect.appendChild(opt);
        });
        exeSelect.value = state.selectedExe || game.exes[0].path;
      }
    }

    const rawIni = $("opti-raw-ini");
    if (rawIni) rawIni.value = game.rawIni || "";

    $("opti-uninstall-btn")?.classList.toggle("hidden", !game.installed);

    const installBtn = $("opti-install-btn");
    if (installBtn) {
      installBtn.disabled = state.operating || !game.exes?.length;
      const span = installBtn.querySelector("span");
      if (span) {
        span.textContent = isUnity()
          ? (game.installed ? t("Обновить комплект Unity", "Update Unity bundle") : t("Установить комплект Unity", "Install Unity bundle"))
          : game.installed
          ? t("Обновить / переустановить OptiScaler", "Update / Reinstall OptiScaler")
          : t("Установить OptiScaler", "Install OptiScaler");
      }
    }

    renderProxies();
    renderConfigControls();
    renderReleases();
    renderMfgReleases();
    renderXefgReleases();
  }

  async function inspectGame(path, displayName = "", previous = null) {
    if (!invoke || !path || state.inspecting || rr.busy) return;
    state.inspecting = true;
    renderUpdateAllButton();
    reportBusy("opti-inspect", true);
    try {
      const result = await invoke("optiscaler_inspect", { path });
      if (previous && result.selectedExe === path) {
        result.gameDir = previous.gameDir;
        result.exes = previous.exes.map(item=>item.path===path ? (result.exes.find(x=>x.path===path) || item) : item);
      }
      if (displayName) result.gameName = displayName;
      state.game = result;
      if (result.installedChannel==="scene-feed") checkSceneVersion().then(()=>{
        if(state.game===result) renderSceneButton(result);
        if(state.libraryScanned && !state.batchUpdating) renderLibrary();
      });
      state.selectedExe = result.selectedExe || result.exes?.[0]?.path || "";
      const detectedProxy = (result.installedProxy || "").toLowerCase();
      state.proxy = PROXIES.includes(detectedProxy)
        ? detectedProxy
        : result.isVulkan || (result.sceneFeedAvailable && result.exes?.find(x=>x.path===state.selectedExe)?.existingProxies?.includes("dxgi.dll"))
          ? "winmm.dll"
          : "dxgi.dll";
      if (result.config) {
        state.config = {
          gpuPreset: "auto",
          upscaler: "auto",
          spoofing: result.config.spoofing || "auto",
          shortcutKey: result.config.shortcutKey || "0x2D",
          overlayMenu: result.config.overlayMenu !== false,
          showFps: Boolean(result.config.showFps),
          fgEnabled: result.config.fgEnabled || "auto",
          fgInput: result.config.fgInput || "auto",
          fgOutput: result.config.fgOutput || "auto",
          fgNvgx: result.config.fgNvgx || "auto",
          loadAsiPlugins: Boolean(result.config.loadAsiPlugins),
          logToFile: Boolean(result.config.logToFile),
        };
      }
      if (isUnity() && !result.installed) {
        Object.assign(state.config,{fgInput:"upscaler",fgOutput:"dlssg",fgNvgx:"MFGUnlocker"});
      }
      setLogs([]);
      setDetailMode(true);
      renderDetail();
      if(rr.open) loadTools();
      if (!state.releasesLoaded[state.channel]) {
        loadReleases(state.channel, false);
      }
      if (!state.mfgReleasesLoaded) {
        loadMfgReleases(false);
      }
      if (!state.xefgReleasesLoaded) {
        loadXefgReleases(false);
      }
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      state.inspecting = false;
      renderUpdateAllButton();
      reportBusy("opti-inspect", false);
    }
  }

  function setProgress(visible, text = "", meta = "", percent = null) {
    const wrap = $("opti-progress-wrap");
    const textEl = $("opti-progress-text");
    const metaEl = $("opti-progress-meta");
    const bar = $("opti-progress-bar");
    if (!wrap) return;
    wrap.classList.toggle("hidden", !visible);
    $("opti-action-dock")?.classList.toggle("opti-busy", visible);
    if (!visible) return;
    if (textEl) textEl.textContent = text;
    if (metaEl) metaEl.textContent = meta;
    if (bar) {
      if (percent === null || percent === undefined) {
        bar.removeAttribute("value");
      } else {
        bar.value = Math.max(0, Math.min(100, percent));
      }
    }
  }

  function setOperatingUi(operating) {
    state.operating = operating;
    $("scene-install").disabled = operating;
    for (const [, , id] of window.cgsFgFields()) $(id).disabled = operating;
    $("rr-main").disabled = $("rr-tools").disabled = $("opti-back").disabled = operating;
    const cancelBtn = $("opti-cancel-btn");
    const installBtn = $("opti-install-btn");
    const uninstallBtn = $("opti-uninstall-btn");
    const saveBtn = $("opti-save-cfg-btn");
    if (cancelBtn) {
      cancelBtn.classList.toggle("hidden", !operating);
      cancelBtn.disabled = false;
      cancelBtn.textContent = t("Отменить", "Cancel");
    }
    if (installBtn) installBtn.disabled = operating || !state.game?.exes?.length;
    if (uninstallBtn) uninstallBtn.disabled = operating;
    if (saveBtn) saveBtn.disabled = operating;
    const updateBtn = $("opti-update-btn");
    if (updateBtn) updateBtn.disabled = operating || !state.selectedExe;
    renderProfileCards();
    renderAddonMode();
    renderCacheBar();
    renderUpdateAllButton();
  }

  function renderSceneButton(game) {
    const update=window.cgsSceneUpdate(game.installedVersion,sceneLatest);
    $("scene-install").textContent=game.installedChannel==="scene-feed"
      ? (update ? t("Обновить до ","Update to ")+sceneLatest : t("Проверить и обновить","Check and update"))
      : t("Установить Scene Feed","Install Scene Feed");
  }

  async function installScene() {
    const updating=state.game?.installedChannel==="scene-feed";
    if (!invoke || state.operating || state.inspecting || isUnity() || (!updating && !state.game?.sceneFeedAvailable) || !state.selectedExe) return;
    const exe=state.selectedExe, name=state.game.gameName, game=state.game;
    clearTimeout(autosaveTimer);
    setOperatingUi(true);
    reportBusy("opti-profile",true);
    setProgress(true,"Scene Feed · MFGUnlocker","",null);
    try {
      const result=updating ? await invoke("optiscaler_scene_update",{exe})
        : await invoke("optiscaler_scene_feed",{exe,proxy:state.proxy});
      toast(result.title);
      await inspectGame(exe,name,game);
      const badges=await invoke("optiscaler_scan_badges",{gameDirs:[game.gameDir]});
      for (const badge of badges || []) state.badges.set(badge.gameDir,badge);
      renderLibrary();
    } catch(error) {
      toast(errorText(error),"error");
    } finally {
      setProgress(false);
      reportBusy("opti-profile",false);
      setOperatingUi(false);
      renderDetail();
    }
  }

  async function applyQuickProfile(profileId) {
    if (!invoke || state.operating || !state.selectedExe) return;
    if (isUnity()) return;
    if (profileId !== "no_fg" && profileId !== "with_fg") return;

    const mode = state.addonMode || "mfg";
    const needMfg = mode === "mfg" || mode === "both";
    const needXefg = mode === "xefg" || mode === "both";
    const totalSteps = 1 + (needMfg ? 1 : 0) + (needXefg ? 1 : 0);
    let currentStep = 0;

    const label = profileId === "no_fg" ? t("БЕЗ FG", "No FG") : t("С FG", "With FG");
    setOperatingUi(true);
    reportBusy("opti-profile", true);
    setLogs([]);
    const combinedLogs = [];

    try {
      // 1. Switch to Nightly channel and ensure latest Nightly release is loaded
      state.channel = "nightly";
      state.localArchivePath = "";
      localStorage.setItem("optiChannel", "nightly");

      if (!state.releases.nightly.length) {
        setProgress(
          true,
          t("Загрузка списка Nightly-релизов OptiScaler…", "Loading OptiScaler Nightly releases…"),
          "",
          null
        );
        const relRes = await invoke("optiscaler_releases", { channel: "nightly", refresh: false });
        state.releases.nightly = Array.isArray(relRes?.releases) ? relRes.releases : [];
        state.releasesLoaded.nightly = true;
      }

      const nightlyRel = state.releases.nightly[0];
      if (!nightlyRel) {
        throw new Error(
          t(
            "Не удалось получить последнюю Nightly-сборку OptiScaler с GitHub.",
            "Could not fetch the latest OptiScaler Nightly build from GitHub."
          )
        );
      }
      state.selectedReleaseTag = nightlyRel.tag;
      renderReleases();

      // 2. Ensure selected FG add-on release lists are loaded (non-fatal fallback to latest)
      let mfgRel = null;
      if (needMfg) {
        if (!state.mfgReleases.length) {
          try {
            const mfgListRes = await invoke("optiscaler_mfg_releases", { refresh: false });
            state.mfgReleases = Array.isArray(mfgListRes?.releases) ? mfgListRes.releases : [];
            state.mfgReleasesLoaded = true;
          } catch (_) {}
        }
        mfgRel = state.mfgReleases.find((r) => r.tag === state.selectedMfgTag) || state.mfgReleases[0] || null;
        if (mfgRel) {
          state.selectedMfgTag = mfgRel.tag;
          renderMfgReleases();
        }
      }

      let xefgRel = null;
      if (needXefg) {
        if (!state.xefgReleases.length) {
          try {
            const xefgListRes = await invoke("optiscaler_xefg_releases", { refresh: false });
            state.xefgReleases = Array.isArray(xefgListRes?.releases) ? xefgListRes.releases : [];
            state.xefgReleasesLoaded = true;
          } catch (_) {}
        }
        xefgRel = state.xefgReleases.find((r) => r.tag === state.selectedXefgTag) || state.xefgReleases[0] || null;
        if (xefgRel) {
          state.selectedXefgTag = xefgRel.tag;
          renderXefgReleases();
        }
      }

      // 3. Prepare profile OptiScaler.ini configuration
      const nextConfig = {
        ...state.config,
        fgInput: profileId === "no_fg" ? "upscaler" : "nvngxfg",
        fgOutput: profileId === "no_fg" ? "dlssg" : "auto",
        fgNvgx: "MFGUnlocker",
        loadAsiPlugins: true,
      };
      state.config = nextConfig;
      renderConfigControls();

      // 4. Install latest Nightly OptiScaler (also installs OptiPatcher.asi + Streamline + libxess_fg.dll)
      currentStep += 1;
      setProgress(
        true,
        t(
          `Профиль «${label}» (${currentStep}/${totalSteps}): установка OptiScaler ${nightlyRel.tag}…`,
          `Profile “${label}” (${currentStep}/${totalSteps}): installing OptiScaler ${nightlyRel.tag}…`
        ),
        "",
        null
      );
      const installRes = await invoke("optiscaler_install", {
        request: {
          exePath: state.selectedExe,
          channel: "nightly",
          version: nightlyRel.tag,
          assetName: nightlyRel.assetName,
          downloadUrl: nightlyRel.downloadUrl,
          localArchivePath: null,
          proxyDll: state.proxy,
          config: nextConfig,
        },
      });
      nightlyRel.cached = true;
      if (Array.isArray(installRes?.logs)) combinedLogs.push(...installRes.logs);

      // 5. Install MFG Unlocker if selected (mfg or both)
      if (needMfg) {
        currentStep += 1;
        setProgress(
          true,
          t(
            `Профиль «${label}» (${currentStep}/${totalSteps}): установка MFG Unlocker${mfgRel ? ` ${mfgRel.tag}` : ""}…`,
            `Profile “${label}” (${currentStep}/${totalSteps}): installing MFG Unlocker${mfgRel ? ` ${mfgRel.tag}` : ""}…`
          ),
          "",
          null
        );
        const mfgRes = await invoke("optiscaler_install_mfg_unlocker", {
          exePath: state.selectedExe,
          version: mfgRel ? mfgRel.tag : null,
          assetName: mfgRel ? mfgRel.assetName : null,
          downloadUrl: mfgRel ? mfgRel.downloadUrl : null,
        });
        if (mfgRel) mfgRel.cached = true;
        if (Array.isArray(mfgRes?.logs)) combinedLogs.push(...mfgRes.logs);
      }

      // 6. Install dlssg-to-xefg DLL if selected (xefg or both)
      if (needXefg) {
        currentStep += 1;
        setProgress(
          true,
          t(
            `Профиль «${label}» (${currentStep}/${totalSteps}): установка dlssg-to-xefg${xefgRel ? ` ${xefgRel.tag}` : ""}…`,
            `Profile “${label}” (${currentStep}/${totalSteps}): installing dlssg-to-xefg${xefgRel ? ` ${xefgRel.tag}` : ""}…`
          ),
          "",
          null
        );
        const xefgRes = await invoke("optiscaler_install_xefg", {
          exePath: state.selectedExe,
          version: xefgRel ? xefgRel.tag : null,
          assetName: xefgRel ? xefgRel.assetName : null,
          downloadUrl: xefgRel ? xefgRel.downloadUrl : null,
        });
        if (xefgRel) xefgRel.cached = true;
        if (Array.isArray(xefgRes?.logs)) combinedLogs.push(...xefgRes.logs);
      }

      // 7. Write final OptiScaler.ini with all profile FG options guaranteed
      await invoke("optiscaler_save_config", {
        request: { exePath: state.selectedExe, config: nextConfig },
      });
      combinedLogs.push(
        t(
          `Применён профиль «${label}» в OptiScaler.ini.`,
          `Applied “${label}” profile to OptiScaler.ini.`
        )
      );

      setProgress(false);
      setLogs(combinedLogs);
      toast(
        t(`Профиль «${label}» установлен и настроен`, `Profile “${label}” installed and configured`),
        "success"
      );

      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      if (state.games.length) {
        invoke("optiscaler_scan_badges", { gameDirs: state.games.map((g) => g.gameDir) })
          .then((badges) => {
            state.badges.clear();
            (badges || []).forEach((b) => state.badges.set(b.gameDir, b));
            renderLibrary();
          })
          .catch(() => {});
      }
    } catch (err) {
      setProgress(false);
      const msg = errorText(err);
      combinedLogs.push(msg);
      setLogs(combinedLogs);
      toast(msg, msg.includes("отменена") ? "warning" : "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-profile", false);
      renderDetail();
      refreshCacheInfo();
    }
  }

  async function updateOptiscalerToLatest() {
    if (!invoke || state.operating || !state.selectedExe) return;
    const latestRel = state.releases.nightly?.[0];
    if (!latestRel) return;

    if (isUnity()) {
      state.selectedReleaseTag=latestRel.tag;
      state.localArchivePath="";
      return installOptiscaler();
    }
    const hadMfg = Boolean(state.game?.mfgUnlockerInstalled);
    const hadXefg = Boolean(state.game?.xefgInstalled);
    const updateMfg = hadMfg && hasMfgUpdate() && Boolean(state.mfgReleases[0]);
    const updateXefg = hadXefg && hasXefgUpdate() && Boolean(state.xefgReleases[0]);
    const totalSteps = 1 + (updateMfg ? 1 : 0) + (updateXefg ? 1 : 0);
    let step = 0;

    state.localArchivePath = "";
    state.selectedReleaseTag = latestRel.tag;
    renderReleases();

    const preservedConfig = { ...state.config };
    setOperatingUi(true);
    reportBusy("opti-update-btn", true);
    setLogs([]);
    const combinedLogs = [];

    try {
      step += 1;
      setProgress(
        true,
        t(
          `Обновление (${step}/${totalSteps}): OptiScaler ${latestRel.tag}…`,
          `Updating (${step}/${totalSteps}): OptiScaler ${latestRel.tag}…`
        ),
        "",
        null
      );
      const installRes = await invoke("optiscaler_install", {
        request: {
          exePath: state.selectedExe,
          channel: "nightly",
          version: latestRel.tag,
          assetName: latestRel.assetName,
          downloadUrl: latestRel.downloadUrl,
          localArchivePath: null,
          proxyDll: state.proxy,
          config: preservedConfig,
        },
      });
      latestRel.cached = true;
      if (Array.isArray(installRes?.logs)) combinedLogs.push(...installRes.logs);

      if (updateMfg) {
        step += 1;
        const mfgRel = state.mfgReleases[0];
        state.selectedMfgTag = mfgRel.tag;
        renderMfgReleases();
        setProgress(
          true,
          t(
            `Обновление (${step}/${totalSteps}): MFG Unlocker ${mfgRel.tag}…`,
            `Updating (${step}/${totalSteps}): MFG Unlocker ${mfgRel.tag}…`
          ),
          "",
          null
        );
        const mfgRes = await invoke("optiscaler_install_mfg_unlocker", {
          exePath: state.selectedExe,
          version: mfgRel.tag,
          assetName: mfgRel.assetName,
          downloadUrl: mfgRel.downloadUrl,
        });
        mfgRel.cached = true;
        if (Array.isArray(mfgRes?.logs)) combinedLogs.push(...mfgRes.logs);
      }

      if (updateXefg) {
        step += 1;
        const xefgRel = state.xefgReleases[0];
        state.selectedXefgTag = xefgRel.tag;
        renderXefgReleases();
        setProgress(
          true,
          t(
            `Обновление (${step}/${totalSteps}): dlssg-to-xefg ${xefgRel.tag}…`,
            `Updating (${step}/${totalSteps}): dlssg-to-xefg ${xefgRel.tag}…`
          ),
          "",
          null
        );
        const xefgRes = await invoke("optiscaler_install_xefg", {
          exePath: state.selectedExe,
          version: xefgRel.tag,
          assetName: xefgRel.assetName,
          downloadUrl: xefgRel.downloadUrl,
        });
        xefgRel.cached = true;
        if (Array.isArray(xefgRes?.logs)) combinedLogs.push(...xefgRes.logs);
      }

      if (!state.game?.managed) await invoke("optiscaler_save_config", {
        request: { exePath: state.selectedExe, config: preservedConfig },
      });

      setProgress(false);
      setLogs(combinedLogs);
      toast(
        t(`OptiScaler обновлён до ${latestRel.tag} (настройки FG и модули сохранены)`, `OptiScaler updated to ${latestRel.tag} (FG settings and modules preserved)`),
        "success"
      );

      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      refreshLibraryBadges();
    } catch (err) {
      setProgress(false);
      const msg = errorText(err);
      combinedLogs.push(msg);
      setLogs(combinedLogs);
      toast(msg, msg.includes("отменена") ? "warning" : "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-update-btn", false);
      renderDetail();
      refreshCacheInfo();
    }
  }

  async function installOptiscaler() {
    if (!invoke || state.operating || !state.selectedExe) return;
    const list = state.releases.nightly || [];
    const installedVer = (state.game?.installedVersion || "").trim().toLowerCase();
    if (
      !state.localArchivePath &&
      hasOptiUpdate() &&
      list[0] &&
      (!state.selectedReleaseTag || state.selectedReleaseTag.trim().toLowerCase() === installedVer)
    ) {
      state.selectedReleaseTag = list[0].tag;
      renderReleases();
    }
    const selectedRel = list.find((r) => r.tag === state.selectedReleaseTag) || list[0];

    if (!state.localArchivePath && !selectedRel) {
      toast(t("Выберите версию OptiScaler или локальный архив (.7z / .zip).", "Select an OptiScaler version or a local archive (.7z / .zip)."), "error");
      return;
    }

    setOperatingUi(true);
    reportBusy("opti-install-btn", true);
    setProgress(true, t("Подготовка установки OptiScaler…", "Preparing OptiScaler installation…"), "", null);
    setLogs([]);

    try {
      const versionLabel = state.localArchivePath
        ? (state.localArchivePath.split(/[\\/]/).pop() || "local").replace(/\.(7z|zip)$/i, "")
        : selectedRel.tag;
      const result = await invoke("optiscaler_install", {
        request: {
          exePath: state.selectedExe,
          channel: state.localArchivePath ? "local" : state.channel,
          version: versionLabel,
          assetName: state.localArchivePath ? null : selectedRel.assetName,
          downloadUrl: state.localArchivePath ? null : selectedRel.downloadUrl,
          localArchivePath: state.localArchivePath || null,
          proxyDll: state.proxy,
          config: state.config,
        },
      });
      setProgress(false);
      setLogs(result?.logs || []);
      toast(result?.message || t("OptiScaler установлен", "OptiScaler installed"), "success");
      if (!state.localArchivePath && selectedRel) {
        selectedRel.cached = true;
      }
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      if (state.games.length) {
        invoke("optiscaler_scan_badges", { gameDirs: state.games.map((g) => g.gameDir) })
          .then((badges) => {
            state.badges.clear();
            (badges || []).forEach((b) => state.badges.set(b.gameDir, b));
            renderLibrary();
          })
          .catch(() => {});
      }
    } catch (err) {
      setProgress(false);
      const msg = errorText(err);
      setLogs([msg]);
      toast(msg, msg.includes("отменена") ? "warning" : "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-install-btn", false);
      renderDetail();
      refreshCacheInfo();
    }
  }

  async function cancelInstall() {
    if (!invoke || !state.operating) return;
    const cancelBtn = $("opti-cancel-btn");
    if (cancelBtn) {
      cancelBtn.disabled = true;
      cancelBtn.textContent = t("Отменяем…", "Cancelling…");
    }
    try {
      await invoke("optiscaler_cancel_install");
    } catch (_) {}
  }

  async function installMfgUnlocker() {
    if (!invoke || state.operating || !state.selectedExe) return;
    const selectedRel = state.mfgReleases.find((r) => r.tag === state.selectedMfgTag) || state.mfgReleases[0] || null;
    setOperatingUi(true);
    reportBusy("opti-mfg-btn", true);
    setProgress(
      true,
      t(
        `Загрузка и установка MFG Unlocker${selectedRel ? ` ${selectedRel.tag}` : ""}…`,
        `Downloading and installing MFG Unlocker${selectedRel ? ` ${selectedRel.tag}` : ""}…`
      ),
      "",
      null
    );
    try {
      const result = await invoke("optiscaler_install_mfg_unlocker", {
        exePath: state.selectedExe,
        version: selectedRel ? selectedRel.tag : null,
        assetName: selectedRel ? selectedRel.assetName : null,
        downloadUrl: selectedRel ? selectedRel.downloadUrl : null,
      });
      setProgress(false);
      setLogs(result?.logs || []);
      if (selectedRel) selectedRel.cached = true;
      toast(result?.message || t("Плагин установлен", "Plugin installed"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      refreshLibraryBadges();
    } catch (err) {
      setProgress(false);
      const msg = errorText(err);
      setLogs([msg]);
      toast(msg, msg.includes("отменена") ? "warning" : "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-mfg-btn", false);
      renderDetail();
      refreshCacheInfo();
    }
  }

  async function uninstallMfgUnlocker() {
    if (!invoke || state.operating || !state.selectedExe) return;
    setOperatingUi(true);
    reportBusy("opti-mfg-remove-btn", true);
    try {
      const result = await invoke("optiscaler_uninstall_mfg_unlocker", { exePath: state.selectedExe });
      setLogs(result?.logs || []);
      toast(result?.message || t("Плагин удалён", "Plugin removed"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      refreshLibraryBadges();
    } catch (err) {
      const msg = errorText(err);
      setLogs([msg]);
      toast(msg, "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-mfg-remove-btn", false);
      renderDetail();
    }
  }

  async function installXefg() {
    if (!invoke || state.operating || !state.selectedExe) return;
    const selectedRel = state.xefgReleases.find((r) => r.tag === state.selectedXefgTag) || state.xefgReleases[0] || null;
    setOperatingUi(true);
    reportBusy("opti-xefg-btn", true);
    setProgress(
      true,
      t(
        `Загрузка и установка dlssg-to-xefg${selectedRel ? ` ${selectedRel.tag}` : ""}…`,
        `Downloading and installing dlssg-to-xefg${selectedRel ? ` ${selectedRel.tag}` : ""}…`
      ),
      "",
      null
    );
    try {
      const result = await invoke("optiscaler_install_xefg", {
        exePath: state.selectedExe,
        version: selectedRel ? selectedRel.tag : null,
        assetName: selectedRel ? selectedRel.assetName : null,
        downloadUrl: selectedRel ? selectedRel.downloadUrl : null,
      });
      setProgress(false);
      setLogs(result?.logs || []);
      if (selectedRel) selectedRel.cached = true;
      toast(result?.message || t("DLL dlssg-to-xefg установлен", "dlssg-to-xefg DLL installed"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      refreshLibraryBadges();
    } catch (err) {
      setProgress(false);
      const msg = errorText(err);
      setLogs([msg]);
      toast(msg, msg.includes("отменена") ? "warning" : "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-xefg-btn", false);
      renderDetail();
      refreshCacheInfo();
    }
  }

  async function uninstallXefg() {
    if (!invoke || state.operating || !state.selectedExe) return;
    setOperatingUi(true);
    reportBusy("opti-xefg-remove-btn", true);
    try {
      const result = await invoke("optiscaler_uninstall_xefg", { exePath: state.selectedExe });
      setLogs(result?.logs || []);
      toast(result?.message || t("DLL dlssg-to-xefg удалён", "dlssg-to-xefg DLL removed"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      refreshLibraryBadges();
    } catch (err) {
      const msg = errorText(err);
      setLogs([msg]);
      toast(msg, "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-xefg-remove-btn", false);
      renderDetail();
    }
  }

  async function installBothAddons() {
    if (!invoke || state.operating || !state.selectedExe) return;
    const installedMfgVer = (state.game?.mfgUnlockerVersion || "").trim().toLowerCase();
    const installedXefgVer = (state.game?.xefgVersion || "").trim().toLowerCase();
    if (
      hasMfgUpdate() &&
      state.mfgReleases[0] &&
      (!state.selectedMfgTag || state.selectedMfgTag.trim().toLowerCase() === installedMfgVer)
    ) {
      state.selectedMfgTag = state.mfgReleases[0].tag;
      renderMfgReleases();
    }
    if (
      hasXefgUpdate() &&
      state.xefgReleases[0] &&
      (!state.selectedXefgTag || state.selectedXefgTag.trim().toLowerCase() === installedXefgVer)
    ) {
      state.selectedXefgTag = state.xefgReleases[0].tag;
      renderXefgReleases();
    }
    const mfgRel = state.mfgReleases.find((r) => r.tag === state.selectedMfgTag) || state.mfgReleases[0] || null;
    const xefgRel = state.xefgReleases.find((r) => r.tag === state.selectedXefgTag) || state.xefgReleases[0] || null;
    setOperatingUi(true);
    reportBusy("opti-both-btn", true);
    const combinedLogs = [];
    try {
      setProgress(
        true,
        t(
          `Установка (1/2): MFG Unlocker${mfgRel ? ` ${mfgRel.tag}` : ""}…`,
          `Installing (1/2): MFG Unlocker${mfgRel ? ` ${mfgRel.tag}` : ""}…`
        ),
        "",
        null
      );
      const mfgRes = await invoke("optiscaler_install_mfg_unlocker", {
        exePath: state.selectedExe,
        version: mfgRel ? mfgRel.tag : null,
        assetName: mfgRel ? mfgRel.assetName : null,
        downloadUrl: mfgRel ? mfgRel.downloadUrl : null,
      });
      if (mfgRel) mfgRel.cached = true;
      if (Array.isArray(mfgRes?.logs)) combinedLogs.push(...mfgRes.logs);

      setProgress(
        true,
        t(
          `Установка (2/2): dlssg-to-xefg${xefgRel ? ` ${xefgRel.tag}` : ""}…`,
          `Installing (2/2): dlssg-to-xefg${xefgRel ? ` ${xefgRel.tag}` : ""}…`
        ),
        "",
        null
      );
      const xefgRes = await invoke("optiscaler_install_xefg", {
        exePath: state.selectedExe,
        version: xefgRel ? xefgRel.tag : null,
        assetName: xefgRel ? xefgRel.assetName : null,
        downloadUrl: xefgRel ? xefgRel.downloadUrl : null,
      });
      if (xefgRel) xefgRel.cached = true;
      if (Array.isArray(xefgRes?.logs)) combinedLogs.push(...xefgRes.logs);

      setProgress(false);
      setLogs(combinedLogs);
      toast(t("MFG Unlocker и dlssg-to-xefg установлены", "MFG Unlocker and dlssg-to-xefg installed"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      refreshLibraryBadges();
    } catch (err) {
      setProgress(false);
      const msg = errorText(err);
      combinedLogs.push(msg);
      setLogs(combinedLogs);
      toast(msg, msg.includes("отменена") ? "warning" : "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-both-btn", false);
      renderDetail();
      refreshCacheInfo();
    }
  }

  async function uninstallBothAddons() {
    if (!invoke || state.operating || !state.selectedExe) return;
    setOperatingUi(true);
    reportBusy("opti-both-remove-btn", true);
    const combinedLogs = [];
    try {
      if (state.game?.mfgUnlockerInstalled) {
        const mfgRes = await invoke("optiscaler_uninstall_mfg_unlocker", { exePath: state.selectedExe });
        if (Array.isArray(mfgRes?.logs)) combinedLogs.push(...mfgRes.logs);
      }
      if (state.game?.xefgInstalled) {
        const xefgRes = await invoke("optiscaler_uninstall_xefg", { exePath: state.selectedExe });
        if (Array.isArray(xefgRes?.logs)) combinedLogs.push(...xefgRes.logs);
      }
      setLogs(combinedLogs);
      toast(t("MFG Unlocker и dlssg-to-xefg удалены", "MFG Unlocker and dlssg-to-xefg removed"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      refreshLibraryBadges();
    } catch (err) {
      const msg = errorText(err);
      combinedLogs.push(msg);
      setLogs(combinedLogs);
      toast(msg, "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-both-remove-btn", false);
      renderDetail();
    }
  }

  let autosaveTimer = null;
  let badgeTimer = null;

  function flashAutosaveBadge(text) {
    const badge = $("opti-autosave-badge");
    if (!badge) return;
    badge.textContent = text;
    badge.classList.add("visible");
    clearTimeout(badgeTimer);
    badgeTimer = setTimeout(() => badge.classList.remove("visible"), 1800);
  }

  function scheduleAutosaveConfig() {
    if (!invoke || !state.game?.installed || !state.selectedExe || state.operating) return;
    clearTimeout(autosaveTimer);
    autosaveTimer = setTimeout(async () => {
      if (!invoke || !state.game?.installed || !state.selectedExe || state.operating) return;
      try {
        await invoke("optiscaler_save_config", {
          request: { exePath: state.selectedExe, config: state.config },
        });
        flashAutosaveBadge(t("Сохранено", "Saved"));
        // Keep raw INI editor synced without resetting scroll/focus
        const refreshed = await invoke("optiscaler_inspect", { path: state.game.gameDir || state.selectedExe });
        if (refreshed?.rawIni) {
          state.game.rawIni = refreshed.rawIni;
          const rawEl = $("opti-raw-ini");
          if (rawEl && document.activeElement !== rawEl) rawEl.value = refreshed.rawIni;
        }
      } catch (err) {
        toast(errorText(err), "error");
      }
    }, 180);
  }

  async function saveConfig(useRaw = false) {
    if (!invoke || state.operating || !state.selectedExe) return;
    setOperatingUi(true);
    reportBusy("opti-save-cfg-btn", true);
    try {
      const payload = useRaw
        ? { exePath: state.selectedExe, rawIni: $("opti-raw-ini")?.value || "" }
        : { exePath: state.selectedExe, config: state.config };
      const result = await invoke("optiscaler_save_config", { request: payload });
      setLogs(result?.logs || []);
      toast(result?.message || t("Настройки сохранены", "Settings saved"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-save-cfg-btn", false);
      renderDetail();
    }
  }

  async function uninstallOptiscaler() {
    if (!invoke || state.operating || !state.selectedExe) return;
    setOperatingUi(true);
    reportBusy("opti-uninstall-btn", true);
    try {
      const result = await invoke("optiscaler_uninstall", { exePath: state.selectedExe });
      setLogs(result?.logs || []);
      toast(result?.message || t("OptiScaler удалён", "OptiScaler removed"), "success");
      const prevName = state.game?.gameName || "";
      await inspectGame(state.game?.gameDir || state.selectedExe, prevName);
      if (state.games.length) {
        invoke("optiscaler_scan_badges", { gameDirs: state.games.map((g) => g.gameDir) })
          .then((badges) => {
            state.badges.clear();
            (badges || []).forEach((b) => state.badges.set(b.gameDir, b));
            renderLibrary();
          })
          .catch(() => {});
      }
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-uninstall-btn", false);
      renderDetail();
    }
  }

  const rr = {open:false, busy:false, seq:0, local:null, releases:{}, error:""};
  const providers = [
    ["openrr","OpenRR","OpenNeuralRendering","openrr-amd"],
    ["otterrr","OtterRR","TheAutomatic","OtterRR"]
  ];

  function showTools(open) {
    if (open && isUnity()) return;
    rr.open=open;
    for(const [id,selected] of [["rr-main",!open],["rr-tools",open]]) {
      $(id).classList.toggle("active",selected);
      $(id).setAttribute("aria-pressed",String(selected));
    }
    $("rr-panel").classList.toggle("hidden",!open);
    $("rr-main-panel").classList.toggle("hidden",open);
    $("opti-action-dock").classList.toggle("hidden",open);
    if(open) loadTools();
    else rr.seq++;
  }

  async function loadTools() {
    const seq=++rr.seq, exe=state.selectedExe;
    rr.local=null;
    rr.error=exe?"":t("Выберите EXE игры","Select the game EXE");
    rr.releases={};
    renderTools();
    if(!exe || !invoke) return;
    const valid=()=>seq===rr.seq && exe===state.selectedExe && rr.open;
    const local=invoke("rr_status",{exe}).then(data=>{
      if(valid()) rr.local=data;
    }).catch(e=>{ if(valid()) rr.error=errorText(e); });
    const versions=providers.map(async ([tool])=>{
      let release;
      try { release={tag:await invoke("rr_latest",{tool})}; }
      catch(e) { release={error:errorText(e)}; }
      if(valid()) { rr.releases[tool]=release; renderTools(); }
    });
    await local;
    if(valid()) renderTools();
    await Promise.all(versions);
  }

  function renderTools() {
    $("rr-tools-label").textContent=t("Инструменты","Tools");
    if(!rr.open) return;
    $("rr-refresh").textContent=t("Проверить обновления","Check for updates");
    $("rr-refresh").disabled=rr.busy || (!rr.error && (!rr.local || providers.some(([id])=>!rr.releases[id])));
    $("rr-game").textContent=state.game?.gameName || "OPTISCALER";
    $("rr-exe").textContent=state.selectedExe;
    $("rr-cancel").textContent=t("Отменить","Cancel");
    const local=rr.local;
    const device=$("rr-device");
    device.classList.toggle("rr-warning",!!(rr.error || (local && (!local.rdna || !local.ready))));
    device.textContent=rr.error || (!local?t("Проверяем видеокарту…","Checking graphics adapters…"):
      [local.gpu.join(" · ") || t("Видеокарта не определена","GPU not detected"),
       local.rdna?"RDNA "+local.rdna:t("Требуется AMD RDNA 3 или 4","AMD RDNA 3 or 4 required"),
       local.ready?"":t("Сначала установите OptiScaler","Install OptiScaler first")].filter(Boolean).join("  ·  "));
    const cards=$("rr-cards");
    cards.replaceChildren();
    for(const [id,name,author,stem] of providers) {
      const row=local?.tools.find(r=>r.id===id);
      const conflict=local?.tools.find(r=>r.id!==id && r.active);
      const release=rr.releases[id];
      const card=document.createElement("section");
      card.className="premium-panel opti-card rr-card";
      const add=(parent,tag,cls,label)=>{
        const el=document.createElement(tag);el.className=cls;el.textContent=label;parent.append(el);return el;
      };
      const head=add(card,"div","opti-card-head","");
      const title=add(head,"div","","");
      add(title,"span","coming-label",author);
      add(title,"h3","",name);
      const versions=add(card,"div","rr-versions","");
      for(const [label,value] of [
        [t("Установлено","Installed"),row?.active?row.version||t("Вручную","Manual"):"—"],
        [t("Последняя версия","Latest release"),release?.tag || (release?.error?"—":"…")]
      ]) {
        const cell=add(versions,"div","","");
        add(cell,"span","",label);
        add(cell,"strong","",value);
      }
      add(card,"code","rr-path",t("Папка игрового EXE","Game EXE folder")+"\n├─ OptiScaler\\plugins\\"+stem+".asi\n├─ "+stem+"\\\n└─ "+stem+".ini");
      const updated=row?.active && release?.tag && row.version===release.tag;
      const note=row?.foreign?t("Обнаружена ручная установка. Файлы защищены от замены.","Manual installation detected. Files are protected."):
        conflict?t("Сначала удалите ","Remove first: ")+providers.find(([key])=>key===conflict.id)[1]:
        release?.error || (id==="openrr" && local?.rdna===3?t("RDNA 3 · экспериментальные шейдеры GFX11 загрузятся автоматически.","RDNA 3 · experimental GFX11 shaders download automatically."):
          t("Загрузка ASI-плагинов включится автоматически.","ASI plugin loading will be enabled automatically."));
      add(card,"p","rr-note",note);
      const controls=add(card,"div","rr-actions","");
      const install=add(controls,"button","opti-action-btn",updated?t("Установлена последняя версия","Up to date"):
        row?.active?t("Обновить","Update"):t("Установить","Install"));
      install.disabled=!!(rr.busy || !row || !local?.rdna || !local.ready || conflict || row.foreign || !release?.tag || updated);
      install.onclick=()=>applyTool(id,false);
      if(row?.version){
        const remove=add(controls,"button","uninstall-button",t("Удалить","Remove"));
        remove.disabled=rr.busy;
        remove.onclick=()=>applyTool(id,true);
      }
      cards.append(card);
    }
  }

  async function applyTool(tool,remove) {
    if(state.operating || rr.busy || !state.selectedExe) return;
    const exe=state.selectedExe;
    rr.busy=true;
    setOperatingUi(true);
    reportBusy("rr-tool",true);
    $("rr-message").textContent=remove?t("Удаление…","Removing…"):t("Проверяем последний релиз…","Checking latest release…");
    $("rr-bar").removeAttribute("value");
    $("rr-progress").classList.remove("hidden");
    $("rr-cancel").disabled=remove;
    renderTools();
    try {
      await invoke("rr_apply",{tool,remove,exe});
      toast(remove?t("RR-плагин удалён","RR plugin removed"):t("RR-плагин установлен","RR plugin installed"),"success");
      if(!remove) state.config.loadAsiPlugins=true;
      const game=await invoke("optiscaler_inspect",{path:exe}).catch(()=>null);
      if(game?.rawIni && state.selectedExe===exe) {
        state.game.rawIni=game.rawIni;
        $("opti-raw-ini").value=game.rawIni;
      }
    } catch(e) {toast(errorText(e),"error");}
    finally {
      $("rr-progress").classList.add("hidden");
      rr.busy=false;
      setOperatingUi(false);
      reportBusy("rr-tool",false);
      if(rr.open) loadTools();
    }
  }

  function bindEvents() {
    $("rr-main").onclick = () => showTools(false);
    $("rr-tools").onclick = () => showTools(true);
    $("rr-refresh").onclick = () => loadTools();
    $("rr-cancel").onclick = () => cancelInstall();
    window.addEventListener("cgs:language-changed", renderTools);
    renderTools();
    $("scene-install").addEventListener("click",installScene);
    $("opti-library-scan")?.addEventListener("click", scanSteamLibrary);
    $("opti-library-search")?.addEventListener("input", renderLibrary);
    const steamPlugin = $("opti-steam-plugin");
    if (steamPlugin) {
      const translatePlugin = () => {
        steamPlugin.title = t("Установить или обновить Crocodile OptiScaler в Millennium", "Install or update Crocodile OptiScaler in Millennium");
        steamPlugin.querySelector("span").textContent = t("Плагин Steam","Steam plugin");
      };
      translatePlugin();
      window.addEventListener("cgs:language-changed", translatePlugin);
      steamPlugin.onclick = async () => {
        if (!invoke || steamPlugin.disabled) return;
        steamPlugin.disabled = true;
        try {
          await invoke("millennium_install_opti");
          toast(t("Перезапустите Steam и включите Crocodile OptiScaler в плагинах Millennium.", "Restart Steam and enable Crocodile OptiScaler in Millennium plugins."));
        } catch (error) { toast(String(error), "error"); }
        finally { steamPlugin.disabled = false; }
      };
    }
    $("opti-library-folder")?.addEventListener("click", async () => {
      if (!invoke) return;
      try {
        const picked = await invoke("pick_game_directory");
        if (!picked) return;
        state.extraLibrary = picked;
        localStorage.setItem("optiExtraLibrary", picked);
        await scanSteamLibrary();
      } catch (err) {
        toast(errorText(err), "error");
      }
    });

    $("opti-browse-button")?.addEventListener("click", async () => {
      if (!invoke) return;
      try {
        const picked = await invoke("pick_game_directory");
        if (!picked) return;
        $("opti-path").value = picked;
        await inspectGame(picked);
      } catch (err) {
        toast(errorText(err), "error");
      }
    });

    $("opti-scan-button")?.addEventListener("click", () => {
      const value = ($("opti-path")?.value || "").trim();
      if (value) inspectGame(value);
    });
    $("opti-path")?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        const value = e.target.value.trim();
        if (value) inspectGame(value);
      }
    });

    $("opti-back")?.addEventListener("click", () => setDetailMode(false));
    $("opti-rescan-button")?.addEventListener("click", () => {
      if (state.game?.gameDir) inspectGame(state.game.gameDir, state.game.gameName);
    });

    document.querySelectorAll("[data-opti-channel]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const next = btn.dataset.optiChannel;
        if (next !== "stable" && next !== "nightly") return;
        state.channel = next;
        localStorage.setItem("optiChannel", next);
        renderReleases();
        if (!state.releasesLoaded[next]) loadReleases(next, false);
      });
    });

    $("opti-release-refresh")?.addEventListener("click", () => loadReleases(state.channel, true));
    $("opti-release-trigger")?.addEventListener("click", (e) => {
      e.stopPropagation();
      const wrap = $("opti-release-dropdown");
      const menu = $("opti-release-menu");
      const trigger = $("opti-release-trigger");
      if (!wrap || !menu || !trigger || trigger.disabled) return;
      const opening = menu.classList.contains("hidden");
      menu.classList.toggle("hidden", !opening);
      wrap.classList.toggle("open", opening);
      trigger.setAttribute("aria-expanded", String(opening));
      if (opening) {
        const active = menu.querySelector(".opti-dropdown-option.active");
        if (active) active.scrollIntoView({ block: "nearest" });
      }
    });
    document.addEventListener("click", (e) => {
      const wrap = $("opti-release-dropdown");
      if (wrap && !wrap.contains(e.target)) closeReleaseMenu();
      const mfgWrap = $("opti-mfg-dropdown");
      if (mfgWrap && !mfgWrap.contains(e.target)) closeMfgMenu();
      const xefgWrap = $("opti-xefg-dropdown");
      if (xefgWrap && !xefgWrap.contains(e.target)) closeXefgMenu();
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        closeReleaseMenu();
        closeMfgMenu();
        closeXefgMenu();
      }
    });

    document.querySelectorAll("[data-opti-addon]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const next = btn.dataset.optiAddon;
        if (!["mfg", "xefg", "both"].includes(next)) return;
        state.addonMode = next;
        localStorage.setItem("optiAddonMode", next);
        renderAddonMode();
        if ((next === "xefg" || next === "both") && !state.xefgReleasesLoaded) {
          loadXefgReleases(false);
        }
      });
    });

    $("opti-mfg-refresh")?.addEventListener("click", () => loadMfgReleases(true));
    $("opti-mfg-trigger")?.addEventListener("click", (e) => {
      e.stopPropagation();
      const wrap = $("opti-mfg-dropdown");
      const menu = $("opti-mfg-menu");
      const trigger = $("opti-mfg-trigger");
      if (!wrap || !menu || !trigger || trigger.disabled) return;
      const opening = menu.classList.contains("hidden");
      closeReleaseMenu();
      closeXefgMenu();
      menu.classList.toggle("hidden", !opening);
      wrap.classList.toggle("open", opening);
      trigger.setAttribute("aria-expanded", String(opening));
      if (opening) {
        const active = menu.querySelector(".opti-dropdown-option.active");
        if (active) active.scrollIntoView({ block: "nearest" });
      }
    });

    $("opti-xefg-refresh")?.addEventListener("click", () => loadXefgReleases(true));
    $("opti-xefg-trigger")?.addEventListener("click", (e) => {
      e.stopPropagation();
      const wrap = $("opti-xefg-dropdown");
      const menu = $("opti-xefg-menu");
      const trigger = $("opti-xefg-trigger");
      if (!wrap || !menu || !trigger || trigger.disabled) return;
      const opening = menu.classList.contains("hidden");
      closeReleaseMenu();
      closeMfgMenu();
      menu.classList.toggle("hidden", !opening);
      wrap.classList.toggle("open", opening);
      trigger.setAttribute("aria-expanded", String(opening));
      if (opening) {
        const active = menu.querySelector(".opti-dropdown-option.active");
        if (active) active.scrollIntoView({ block: "nearest" });
      }
    });

    $("opti-pick-local")?.addEventListener("click", async () => {
      if (!invoke) return;
      try {
        const picked = await invoke("optiscaler_pick_archive");
        if (!picked) return;
        state.localArchivePath = picked;
        renderReleases();
      } catch (err) {
        toast(errorText(err), "error");
      }
    });

    $("opti-clear-local")?.addEventListener("click", () => {
      state.localArchivePath = "";
      renderReleases();
    });

    $("opti-exe-select")?.addEventListener("change", (e) => {
      clearTimeout(autosaveTimer);
      inspectGame(e.target.value, state.game?.gameName, state.game);
    });

    $("opti-spoofing")?.addEventListener("change", (e) => {
      state.config.spoofing = e.target.value;
      scheduleAutosaveConfig();
    });
    $("opti-fg-enabled")?.addEventListener("change", (e) => {
      state.config.fgEnabled = e.target.value;
      scheduleAutosaveConfig();
    });
    for (const [field, , id] of window.cgsFgFields()) {
      $(id).addEventListener("change", e => changeFg(field, e.target.value));
    }
    $("opti-shortcut")?.addEventListener("change", (e) => {
      state.config.shortcutKey = e.target.value;
      scheduleAutosaveConfig();
    });
    $("opti-overlay-menu")?.addEventListener("change", (e) => {
      state.config.overlayMenu = e.target.checked;
      scheduleAutosaveConfig();
    });
    $("opti-show-fps")?.addEventListener("change", (e) => {
      state.config.showFps = e.target.checked;
      scheduleAutosaveConfig();
    });
    $("opti-log-to-file")?.addEventListener("change", (e) => {
      state.config.logToFile = e.target.checked;
      scheduleAutosaveConfig();
    });

    $("opti-install-btn")?.addEventListener("click", installOptiscaler);
    $("opti-update-btn")?.addEventListener("click", updateOptiscalerToLatest);
    $("opti-cancel-btn")?.addEventListener("click", cancelInstall);
    $("opti-mfg-btn")?.addEventListener("click", installMfgUnlocker);
    $("opti-mfg-remove-btn")?.addEventListener("click", uninstallMfgUnlocker);
    $("opti-xefg-btn")?.addEventListener("click", installXefg);
    $("opti-xefg-remove-btn")?.addEventListener("click", uninstallXefg);
    $("opti-both-btn")?.addEventListener("click", installBothAddons);
    $("opti-both-remove-btn")?.addEventListener("click", uninstallBothAddons);
    document.querySelectorAll("[data-opti-profile]").forEach((btn) => {
      btn.addEventListener("click", () => applyQuickProfile(btn.dataset.optiProfile));
    });
    $("opti-save-cfg-btn")?.addEventListener("click", () => saveConfig(false));
    $("opti-save-raw-btn")?.addEventListener("click", () => saveConfig(true));
    $("opti-uninstall-btn")?.addEventListener("click", uninstallOptiscaler);
    $("opti-cache-clear")?.addEventListener("click", clearOptiscalerCache);
    $("opti-update-all-btn")?.addEventListener("click", updateAllOutdatedGames);
    $("opti-batch-cancel")?.addEventListener("click", async () => {
      if (!state.batchUpdating) return;
      state.batchCancelled = true;
      const btn = $("opti-batch-cancel");
      if (btn) {
        btn.disabled = true;
        btn.textContent = t("Отменяем…", "Cancelling…");
      }
      try {
        await invoke?.("optiscaler_cancel_install");
      } catch (_) {}
    });

    const ctxSmart = $("opti-ctx-smart");
    const smartLabel = () => $("smart-label").textContent = t("Умное ПКМ · мини-меню у курсора для EXE, ярлыков и папок", "Smart menu · popup at cursor for EXEs, shortcuts and folders");
    smartLabel();
    window.addEventListener("cgs:language-changed", smartLabel);
    const ctxMaster = $("opti-ctx-master");
    const ctxGroupsWrap = $("opti-ctx-groups");
    const ctxChipsWrap = $("opti-ctx-chips");
    const ctxResetOrderBtn = $("opti-ctx-reset-order");
    const DEFAULT_CTX_ORDER = ["noFg", "withFg", "update", "uninstall", "hvAdd", "backupSaves", "openGameDir"];
    const getCtxSubInputs = () => Array.from(document.querySelectorAll("#opti-context-menu-card input[data-ctx-action]"));
    const getCtxInputs = () => [ctxMaster, ctxSmart, ...getCtxSubInputs()].filter(Boolean);

    function syncCtxSubVisibility() {
      if (ctxGroupsWrap) ctxGroupsWrap.classList.toggle("hidden", !ctxMaster?.checked);
    }

    function applyCtxOrder(order) {
      if (!ctxChipsWrap || !Array.isArray(order) || !order.length) return;
      const byAction = new Map();
      ctxChipsWrap.querySelectorAll(".ctx-chip[data-ctx-chip]").forEach((chip) => {
        byAction.set(chip.dataset.ctxChip, chip);
      });
      const seen = new Set();
      for (const act of [...order, ...DEFAULT_CTX_ORDER]) {
        if (seen.has(act)) continue;
        const chip = byAction.get(act);
        if (chip) {
          ctxChipsWrap.appendChild(chip);
          seen.add(act);
        }
      }
    }

    function currentCtxOrder() {
      if (!ctxChipsWrap) return [...DEFAULT_CTX_ORDER];
      return Array.from(ctxChipsWrap.querySelectorAll(".ctx-chip[data-ctx-chip]"))
        .map((chip) => chip.dataset.ctxChip)
        .filter(Boolean);
    }

    function applyCtxConfig(cfg) {
      const folderOn = Boolean(cfg?.optiscalerFolder);
      const shortcutsOn = Boolean(cfg?.desktopShortcuts);
      const anyEnabled = folderOn || shortcutsOn;
      ctxSmart.checked = Boolean(cfg?.smart);
      if (ctxMaster) ctxMaster.checked = anyEnabled;
      if (Array.isArray(cfg?.itemOrder) && cfg.itemOrder.length) {
        applyCtxOrder(cfg.itemOrder);
      }

      const stateByAction = {
        noFg: !anyEnabled || (folderOn && Boolean(cfg?.folderNoFg)) || (shortcutsOn && Boolean(cfg?.shortcutNoFg)),
        withFg: !anyEnabled || (folderOn && Boolean(cfg?.folderWithFg)) || (shortcutsOn && Boolean(cfg?.shortcutWithFg)),
        update: !anyEnabled || (folderOn && Boolean(cfg?.folderUpdate)) || (shortcutsOn && Boolean(cfg?.shortcutUpdate)),
        uninstall: !anyEnabled || (folderOn && Boolean(cfg?.folderUninstall)) || (shortcutsOn && Boolean(cfg?.shortcutUninstall)),
        hvAdd: !anyEnabled || ((shortcutsOn || (folderOn && cfg.smart)) && Boolean(cfg?.shortcutHvAdd)),
        backupSaves: !anyEnabled || (shortcutsOn && Boolean(cfg?.shortcutBackupSaves)),
        openGameDir: !anyEnabled || (shortcutsOn && Boolean(cfg?.shortcutOpenGameDir)),
      };
      for (const el of getCtxSubInputs()) {
        const act = el.dataset.ctxAction;
        if (act && act in stateByAction) el.checked = stateByAction[act];
      }
      syncCtxSubVisibility();
    }

    async function refreshContextMenuToggle() {
      if (!invoke || !getCtxInputs().length) return;
      try {
        const cfg = await invoke("optiscaler_context_menu_config");
        applyCtxConfig(cfg);
      } catch (_) {}
    }

    async function saveContextMenuConfig(evt, customToast = null) {
      if (!invoke) return;
      const target = evt?.target;
      const subInputs = getCtxSubInputs();
      if (target === ctxMaster && ctxMaster.checked) {
        if (subInputs.every((el) => !el.checked)) {
          subInputs.forEach((el) => { el.checked = true; });
        }
      }
      const masterOn = Boolean(ctxMaster?.checked);
      const on = (act) => Boolean(subInputs.find((el) => el.dataset.ctxAction === act)?.checked);
      const noFg = on("noFg");
      const withFg = on("withFg");
      const update = on("update");
      const uninstall = on("uninstall");
      const hvAdd = on("hvAdd");
      const backupSaves = on("backupSaves");
      const openGameDir = on("openGameDir");

      let message = customToast;
      if (!message) {
        if (target === ctxMaster) {
          message = masterOn
            ? t("Контекстное меню (ПКМ) включено", "Context menu (RMB) enabled")
            : t("Контекстное меню (ПКМ) отключено", "Context menu (RMB) disabled");
        } else if (target?.dataset?.ctxAction) {
          const label = target.closest(".ctx-chip")?.querySelector("span")?.textContent?.trim() || "";
          message = target.checked
            ? t(`«${label}» включён в ПКМ`, `“${label}” enabled in context menu`)
            : t(`«${label}» отключён в ПКМ`, `“${label}” disabled in context menu`);
        } else {
          message = t("Настройки контекстного меню обновлены", "Context menu settings updated");
        }
      }

      const desired = {
        smart: ctxSmart.checked,
        optiscalerFolder: masterOn && (noFg || withFg || update || uninstall || (ctxSmart.checked && (hvAdd || backupSaves))),
        desktopShortcuts: masterOn && (noFg || withFg || update || uninstall || hvAdd || backupSaves || openGameDir),
        folderNoFg: noFg,
        folderWithFg: withFg,
        folderUpdate: update,
        folderUninstall: uninstall,
        shortcutNoFg: noFg,
        shortcutWithFg: withFg,
        shortcutUpdate: update,
        shortcutUninstall: uninstall,
        shortcutHvAdd: hvAdd,
        shortcutBackupSaves: backupSaves,
        shortcutOpenGameDir: openGameDir,
        itemOrder: currentCtxOrder(),
      };
      syncCtxSubVisibility();
      const allInputs = getCtxInputs();
      allInputs.forEach((el) => { el.disabled = true; });
      if (ctxResetOrderBtn) ctxResetOrderBtn.disabled = true;
      try {
        const actual = await invoke("optiscaler_set_context_menu_config", { config: desired });
        applyCtxConfig(actual);
        toast(message, "success");
      } catch (err) {
        toast(errorText(err), "error");
        await refreshContextMenuToggle();
      } finally {
        allInputs.forEach((el) => { el.disabled = false; });
        if (ctxResetOrderBtn) ctxResetOrderBtn.disabled = false;
      }
    }

    if (ctxChipsWrap) {
      let suppressNextClick = false;
      ctxChipsWrap.addEventListener("click", (e) => {
        if (suppressNextClick) {
          suppressNextClick = false;
          e.preventDefault();
          e.stopPropagation();
        }
      }, true);

      ctxChipsWrap.addEventListener("pointerdown", (e) => {
        if (e.button !== 0) return;
        const chip = e.target.closest(".ctx-chip");
        if (!chip || chip.querySelector("input")?.disabled) return;
        const startX = e.clientX;
        const startY = e.clientY;
        const initialOrder = currentCtxOrder().join(",");
        let dragging = false;

        const onMove = (ev) => {
          if (!dragging) {
            if (Math.hypot(ev.clientX - startX, ev.clientY - startY) < 6) return;
            dragging = true;
            chip.classList.add("dragging");
          }
          const siblings = Array.from(ctxChipsWrap.querySelectorAll(".ctx-chip"));
          for (const other of siblings) {
            if (other === chip) continue;
            const r = other.getBoundingClientRect();
            if (ev.clientX >= r.left && ev.clientX <= r.right && ev.clientY >= r.top && ev.clientY <= r.bottom) {
              const after = ev.clientX > r.left + r.width / 2;
              if (after) {
                if (other.nextElementSibling !== chip) other.after(chip);
              } else {
                if (other.previousElementSibling !== chip) other.before(chip);
              }
              break;
            }
          }
        };

        const onUp = () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onUp);
          window.removeEventListener("pointercancel", onUp);
          if (dragging) {
            chip.classList.remove("dragging");
            suppressNextClick = true;
            setTimeout(() => { suppressNextClick = false; }, 120);
            if (currentCtxOrder().join(",") !== initialOrder) {
              saveContextMenuConfig(null, t("Порядок пунктов ПКМ обновлён", "Context menu order updated"));
            }
          }
        };

        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
        window.addEventListener("pointercancel", onUp);
      });
    }

    ctxResetOrderBtn?.addEventListener("click", () => {
      applyCtxOrder(DEFAULT_CTX_ORDER);
      saveContextMenuConfig(null, t("Порядок пунктов ПКМ сброшен", "Context menu order reset"));
    });

    if (getCtxInputs().length) {
      refreshContextMenuToggle();
      getCtxInputs().forEach((el) => el.addEventListener("change", (e) => saveContextMenuConfig(e)));
    }

    if (listen) {
      listen("optiscaler:progress", ({ payload }) => {
        if (!state.operating || !payload) return;
        const { phase, message, downloaded, total, percent, speedBps } = payload;
        const text = message ? (window.cgsI18n?.t(message) || message) : "";
        if (rr.busy) {
          $("rr-message").textContent = text || t("Загрузка…","Downloading…");
          if (phase==="download" && total>0) {
            $("rr-bar").value=percent;
            $("rr-message").textContent+=" · "+Math.round(percent)+"%";
          } else $("rr-bar").removeAttribute("value");
          $("rr-cancel").disabled=phase==="install";
          return;
        }
        if (state.batchUpdating) {
          const prefix = state.batchPrefix ? `${state.batchPrefix} · ` : "";
          if (phase === "download" && total > 0) {
            const speedMb = speedBps > 0 ? ` · ${(speedBps / (1024 * 1024)).toFixed(1)} MB/s` : "";
            const meta = `${formatSize(downloaded)} / ${formatSize(total)} (${Math.round(percent)}%)${speedMb}`;
            setBatchProgress(true, `${prefix}${text || t("Загрузка…", "Downloading…")}`, meta, percent);
          } else {
            setBatchProgress(true, `${prefix}${text || t("Обновление…", "Updating…")}`, "", null);
          }
          return;
        }
        if (phase === "download" && total > 0) {
          const speedMb = speedBps > 0 ? ` · ${(speedBps / (1024 * 1024)).toFixed(1)} MB/s` : "";
          const meta = `${formatSize(downloaded)} / ${formatSize(total)} (${Math.round(percent)}%)${speedMb}`;
          setProgress(true, text || t("Загрузка OptiScaler…", "Downloading OptiScaler…"), meta, percent);
        } else if (phase === "download" && downloaded > 0) {
          const speedMb = speedBps > 0 ? ` · ${(speedBps / (1024 * 1024)).toFixed(1)} MB/s` : "";
          setProgress(true, text || t("Загрузка OptiScaler…", "Downloading OptiScaler…"), `${formatSize(downloaded)}${speedMb}`, null);
        } else {
          setProgress(true, text || t("Установка OptiScaler…", "Installing OptiScaler…"), "", null);
        }
      }).catch(() => {});
    }

    window.addEventListener("cgs:view-changed", ({ detail }) => {
      if (detail === "settings") {
        refreshContextMenuToggle();
      }
      if (detail === "optiscaler") {
        refreshCacheInfo();
        if (!state.releasesLoaded.nightly) loadReleases("nightly", false);
        if (!state.mfgReleasesLoaded) loadMfgReleases(false);
        if (!state.xefgReleasesLoaded) loadXefgReleases(false);
        if (!state.libraryScanned) scanSteamLibrary();
      }
    });

    window.addEventListener("cgs:optiscaler-drop", ({ detail }) => {
      const first = detail?.paths?.[0];
      if (!first) return;
      if (/\.(7z|zip)$/i.test(first)) {
        state.localArchivePath = first;
        renderReleases();
        toast(t("Выбран локальный архив OptiScaler", "Local OptiScaler archive selected"), "success");
      } else {
        const input = $("opti-path");
        if (input) input.value = first;
        inspectGame(first);
      }
    });

    window.addEventListener("cgs:language-changed", () => {
      renderLibrary();
      renderCacheBar();
      if (state.detail) renderDetail();
      else renderReleases();
    });
  }

  bindEvents();
})();
