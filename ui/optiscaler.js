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
    channel: localStorage.getItem("optiChannel") === "nightly" ? "nightly" : "stable",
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
    },
    logs: [],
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
      return Boolean(badge?.installed || (badge?.upscalers && badge.upscalers.length > 0));
    });
    const filtered = compatible.filter((g) =>
      `${g.name} ${g.appid || ""} ${g.launcherName || ""} ${g.gameDir} ${(state.badges.get(g.gameDir)?.upscalers || []).join(" ")}`.toLowerCase().includes(query)
    );
    if (count) count.textContent = String(filtered.length);

    clearCovers();
    list.replaceChildren();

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
        btn.disabled = state.inspecting;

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
          img.src = game.headerImage;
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
        for (const tech of badge?.upscalers || []) {
          const techPill = document.createElement("span");
          techPill.className = `opti-tech-badge ${tech.toLowerCase()}`;
          techPill.textContent = tech;
          badgeRow.appendChild(techPill);
        }
        if (badge?.installed) {
          const chip = document.createElement("span");
          chip.className = "opti-library-badge";
          chip.textContent = badge.version
            ? `OptiScaler ${badge.version}${badge.proxyDll ? ` · ${badge.proxyDll}` : ""}`
            : t("OptiScaler установлен", "OptiScaler installed");
          badgeRow.appendChild(chip);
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
    if (!invoke || state.libraryScanning) return;
    state.libraryScanning = true;
    reportBusy("opti-library-scan", true);
    const btn = $("opti-library-scan");
    if (btn) btn.disabled = true;
    const status = $("opti-library-status");
    if (status) {
      status.textContent = t(
        "Сканируем Steam, Epic Games, GOG, Xbox, EA и Ubisoft и проверяем апскейлеры…",
        "Scanning Steam, Epic Games, GOG, Xbox, EA & Ubisoft and checking upscalers…"
      );
    }
    try {
      const [steamRes, otherRes] = await Promise.all([
        invoke("scan_installed_steam_games", { extraLibrary: state.extraLibrary || null }).catch(() => ({ games: [] })),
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
      state.libraryScanned = true;
      const compatibleCount = state.games.filter((g) => {
        const b = state.badges.get(g.gameDir);
        return Boolean(b?.installed || (b?.upscalers && b.upscalers.length > 0));
      }).length;
      if (status) {
        status.textContent = t(
          `Найдено игр с апскейлерами: ${compatibleCount}. Игры сгруппированы по лаунчерам.`,
          `Games with upscalers found: ${compatibleCount}. Grouped by launcher.`
        );
      }
      renderLibrary();
    } catch (err) {
      if (status) status.textContent = errorText(err);
      toast(errorText(err), "error");
    } finally {
      state.libraryScanning = false;
      reportBusy("opti-library-scan", false);
      if (btn) btn.disabled = false;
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

  function renderReleases() {
    const trigger = $("opti-release-trigger");
    const labelEl = $("opti-release-label");
    const menu = $("opti-release-menu");
    const status = $("opti-release-status");
    const channelBtns = document.querySelectorAll("[data-opti-channel]");
    channelBtns.forEach((b) => {
      const active = b.dataset.optiChannel === state.channel;
      b.classList.toggle("active", active);
      b.setAttribute("aria-pressed", String(active));
    });

    if (!trigger || !labelEl || !menu) return;
    const list = state.releases[state.channel] || [];
    menu.replaceChildren();
    closeReleaseMenu();

    const isChannelLoading = Boolean(state.releasesLoading[state.channel]);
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
      for (const rel of list) {
        const opt = document.createElement("button");
        opt.type = "button";
        opt.role = "option";
        opt.className = "opti-dropdown-option";
        const isActive = rel.tag === state.selectedReleaseTag;
        opt.classList.toggle("active", isActive);
        opt.setAttribute("aria-selected", String(isActive));
        opt.textContent = formatReleaseLabel(rel);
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
        const repoLabel = state.channel === "nightly" ? "optiscaler/OptiScaler-nightly" : "optiscaler/OptiScaler";
        status.textContent = t(`Источник: ${repoLabel}`, `Source: ${repoLabel}`);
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
      if (conflicts.has(state.proxy.toLowerCase())) {
        note.textContent = t(
          `В папке уже есть сторонний ${state.proxy}. Перед заменой будет создана резервная копия в .cgs-optiscaler-backup, либо выберите другой proxy DLL.`,
          `A foreign ${state.proxy} already exists in this folder. A backup will be saved in .cgs-optiscaler-backup before replacing, or choose another proxy DLL.`
        );
        note.className = "opti-note warning";
      } else {
        note.textContent = t(
          "dxgi.dll подходит для большинства игр. Если он занят ReShade или игра не запускается — выберите winmm.dll.",
          "dxgi.dll works for most games. If ReShade uses it or the game fails to start, try winmm.dll."
        );
        note.className = "opti-note";
      }
    }
  }

  function renderConfigControls() {
    const upscaler = $("opti-upscaler");
    if (upscaler) upscaler.value = "auto";
    const spoofing = $("opti-spoofing");
    if (spoofing) spoofing.value = state.config.spoofing || "auto";
    const fgEnabled = $("opti-fg-enabled");
    if (fgEnabled) fgEnabled.value = state.config.fgEnabled || "auto";
    const fgInput = $("opti-fg-input");
    if (fgInput) {
      const val = state.config.fgInput || "auto";
      fgInput.value = [...fgInput.options].some((o) => o.value === val) ? val : "auto";
    }
    const fgOutput = $("opti-fg-output");
    if (fgOutput) {
      const val = state.config.fgOutput || "auto";
      fgOutput.value = [...fgOutput.options].some((o) => o.value === val) ? val : "auto";
    }
    const fgNvgx = $("opti-fg-nvgx");
    const fgHint = $("opti-fg-nvgx-hint");
    const pluginsReady = Boolean(state.game?.fgPluginsInstalled);
    if (fgNvgx) {
      fgNvgx.disabled = !pluginsReady;
      const val = state.config.fgNvgx || "auto";
      fgNvgx.value = [...fgNvgx.options].some((o) => o.value === val) ? val : "auto";
    }
    if (fgHint) {
      fgHint.textContent = pluginsReady
        ? t("FG-плагины обнаружены — доступно для выбора.", "FG plugins detected — available.")
        : t("Доступно после установки FG-плагинов.", "Available after installing FG plugins.");
    }
    renderMfgControlsOnly();
    const shortcut = $("opti-shortcut");
    if (shortcut) shortcut.value = state.config.shortcutKey || "0x2D";
    const overlay = $("opti-overlay-menu");
    if (overlay) overlay.checked = state.config.overlayMenu !== false;
    const fps = $("opti-show-fps");
    if (fps) fps.checked = Boolean(state.config.showFps);
  }

  function renderDetail() {
    const game = state.game;
    if (!game) return;

    $("opti-game-title").textContent = game.gameName;
    $("opti-engine-value").textContent = game.engine || "—";
    $("opti-exe-count").textContent = String(game.exes?.length || 0);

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
        span.textContent = game.installed
          ? t("Обновить / переустановить OptiScaler", "Update / Reinstall OptiScaler")
          : t("Установить OptiScaler", "Install OptiScaler");
      }
    }

    renderProxies();
    renderConfigControls();
    renderReleases();
    renderMfgReleases();
  }

  async function inspectGame(path, displayName = "") {
    if (!invoke || !path || state.inspecting) return;
    state.inspecting = true;
    reportBusy("opti-inspect", true);
    try {
      const result = await invoke("optiscaler_inspect", { path });
      if (displayName) result.gameName = displayName;
      state.game = result;
      state.selectedExe = result.selectedExe || result.exes?.[0]?.path || "";
      const detectedProxy = (result.installedProxy || "").toLowerCase();
      state.proxy = PROXIES.includes(detectedProxy) ? detectedProxy : "dxgi.dll";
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
        };
      }
      setLogs([]);
      setDetailMode(true);
      renderDetail();
      if (!state.releasesLoaded[state.channel]) {
        loadReleases(state.channel, false);
      }
      if (!state.mfgReleasesLoaded) {
        loadMfgReleases(false);
      }
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      state.inspecting = false;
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
  }

  async function installOptiscaler() {
    if (!invoke || state.operating || !state.selectedExe) return;
    const list = state.releases[state.channel] || [];
    const selectedRel = list.find((r) => r.tag === state.selectedReleaseTag);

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
    } catch (err) {
      setProgress(false);
      const msg = errorText(err);
      setLogs([msg]);
      toast(msg, msg.includes("отменена") ? "warning" : "error");
    } finally {
      setOperatingUi(false);
      reportBusy("opti-mfg-btn", false);
      renderDetail();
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

  function bindEvents() {
    $("opti-library-scan")?.addEventListener("click", scanSteamLibrary);
    $("opti-library-search")?.addEventListener("input", renderLibrary);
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
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        closeReleaseMenu();
        closeMfgMenu();
      }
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
      state.selectedExe = e.target.value;
      const exe = currentExeObj();
      if (exe?.installedProxy) state.proxy = exe.installedProxy;
      renderProxies();
    });

    $("opti-spoofing")?.addEventListener("change", (e) => {
      state.config.spoofing = e.target.value;
      scheduleAutosaveConfig();
    });
    $("opti-fg-enabled")?.addEventListener("change", (e) => {
      state.config.fgEnabled = e.target.value;
      scheduleAutosaveConfig();
    });
    $("opti-fg-input")?.addEventListener("change", (e) => {
      state.config.fgInput = e.target.value;
      scheduleAutosaveConfig();
    });
    $("opti-fg-output")?.addEventListener("change", (e) => {
      state.config.fgOutput = e.target.value;
      scheduleAutosaveConfig();
    });
    $("opti-fg-nvgx")?.addEventListener("change", (e) => {
      state.config.fgNvgx = e.target.value;
      scheduleAutosaveConfig();
    });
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

    $("opti-install-btn")?.addEventListener("click", installOptiscaler);
    $("opti-cancel-btn")?.addEventListener("click", cancelInstall);
    $("opti-mfg-btn")?.addEventListener("click", installMfgUnlocker);
    $("opti-mfg-remove-btn")?.addEventListener("click", uninstallMfgUnlocker);
    $("opti-save-cfg-btn")?.addEventListener("click", () => saveConfig(false));
    $("opti-save-raw-btn")?.addEventListener("click", () => saveConfig(true));
    $("opti-uninstall-btn")?.addEventListener("click", uninstallOptiscaler);

    if (listen) {
      listen("optiscaler:progress", ({ payload }) => {
        if (!state.operating || !payload) return;
        const { phase, message, downloaded, total, percent, speedBps } = payload;
        if (phase === "download" && total > 0) {
          const speedMb = speedBps > 0 ? ` · ${(speedBps / (1024 * 1024)).toFixed(1)} MB/s` : "";
          const meta = `${formatSize(downloaded)} / ${formatSize(total)} (${Math.round(percent)}%)${speedMb}`;
          setProgress(true, message || t("Загрузка OptiScaler…", "Downloading OptiScaler…"), meta, percent);
        } else if (phase === "download" && downloaded > 0) {
          const speedMb = speedBps > 0 ? ` · ${(speedBps / (1024 * 1024)).toFixed(1)} MB/s` : "";
          setProgress(true, message || t("Загрузка OptiScaler…", "Downloading OptiScaler…"), `${formatSize(downloaded)}${speedMb}`, null);
        } else {
          setProgress(true, message || t("Установка OptiScaler…", "Installing OptiScaler…"), "", null);
        }
      }).catch(() => {});
    }

    window.addEventListener("cgs:view-changed", ({ detail }) => {
      if (detail === "optiscaler") {
        if (!state.releasesLoaded[state.channel]) loadReleases(state.channel, false);
        if (!state.mfgReleasesLoaded) loadMfgReleases(false);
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
      if (state.detail) renderDetail();
      else renderReleases();
    });
  }

  bindEvents();
})();
