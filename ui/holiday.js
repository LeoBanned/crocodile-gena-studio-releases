(() => {
  "use strict";
  const root = document.documentElement;
  const badge = document.createElement("div");
  badge.className = "holiday-season";
  badge.setAttribute("data-i18n-skip", "");
  const season = document.createElement("span");
  const greeting = document.createElement("span");
  greeting.className = "holiday-greeting";
  badge.append(season, greeting);
  document.querySelector(".page-topbar")?.append(badge);

  function holidayMessage(now, english) {
    if (now.getMonth() === 0 && now.getDate() <= 7) {
      return english ? "Happy New Year!" : "С Новым годом!";
    }
    if (now.getMonth() !== 11) return "";
    // Calendar days to local January 1, independent of the time of day.
    const days = 32 - now.getDate();
    if (english) return `${days} ${days === 1 ? "day" : "days"} until New Year`;
    const form = new Intl.PluralRules("ru").select(days);
    const unit = { one: "день", few: "дня", many: "дней" }[form];
    return `${days} ${unit} до Нового года`;
  }

  let midnight;
  function updateSeason() {
    clearTimeout(midnight);
    if (root.dataset.uiHoliday !== "on" || document.hidden) return;
    const now = new Date();
    const english = window.cgsI18n?.language === "en";
    const year = now.getFullYear() + (now.getMonth() === 0 ? 0 : 1);
    season.textContent = `${english ? "Winter edition" : "Новогодний сезон"} · ${year}`;
    greeting.textContent = holidayMessage(now, english);
    const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
    midnight = setTimeout(updateSeason, tomorrow - now + 100);
  }
  updateSeason();
  window.addEventListener("cgs:language-changed", updateSeason);
  document.addEventListener("visibilitychange", updateSeason);
  new MutationObserver(updateSeason).observe(root, { attributes: true, attributeFilter: ["data-ui-holiday"] });

  const canvas = document.createElement("canvas");
  canvas.className = "holiday-snow";
  canvas.setAttribute("aria-hidden", "true");
  document.body.append(canvas);
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  // Cache the two crystal cuts and powder once per palette.
  function sprite(color, cut) {
    const tile = document.createElement("canvas");
    tile.width = tile.height = 64;
    const c = tile.getContext("2d");
    c.translate(32, 32);
    if (!cut) {
      const powder = c.createRadialGradient(0, 0, 0, 0, 0, 32);
      powder.addColorStop(0, color);
      powder.addColorStop(.33, color);
      powder.addColorStop(1, "transparent");
      c.fillStyle = powder;
      c.fillRect(-32, -32, 64, 64);
      return tile;
    }
    c.strokeStyle = color;
    c.lineWidth = cut === 1 ? 3.7 : 2.8;
    c.lineCap = "round";
    c.beginPath();
    for (let i = 0; i < 6; i++) {
      c.rotate(Math.PI / 3);
      c.moveTo(0, 0);
      c.lineTo(0, -29);
      for (const y of cut === 1 ? [15] : [12, 21]) {
        const d = y === 21 ? 5 : 8;
        c.moveTo(-d, -y - d);
        c.lineTo(0, -y);
        c.lineTo(d, -y - d);
      }
      if (cut === 2) {
        c.moveTo(0, -12);
        c.lineTo(7, -13);
        c.lineTo(10.4, -6);
      }
    }
    c.stroke();
    return tile;
  }

  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let width, height, previous, frame, palette, sprites;
  let pointerX = -1000, pointerY = -1000;
  const snow = [];
  function flake(i) {
    const layer = i % 9;
    const cut = layer === 0 ? 2 : layer === 1 ? 1 : 0;
    return {
      x: Math.random(), y: Math.random(), cut,
      size: [1.8, 8, 15][cut] + Math.random() * [3, 5, 9][cut],
      speed: [10, 19, 26][cut] + Math.random() * 14,
      sway: 6 + Math.random() * 11 + 5 * cut,
      phase: Math.random() * 2 * Math.PI,
      spin: (Math.random() - .5) * .68,
      opacity: .21 + Math.random() * .42,
    };
  }

  function draw(now) {
    frame = requestAnimationFrame(draw);
    const elapsed = now - previous;
    if (elapsed < 1000 / 40) return;
    previous = now;
    const delta = Math.min(elapsed / 1000, .08);
    const t = now / 1000;
    const wind = 4 + 8 * Math.sin(t * .22);
    ctx.clearRect(0, 0, width, height);
    for (const f of snow) {
      f.y += f.speed * delta / height;
      f.x += wind * delta / width;
      if (f.y > 1.04) {
        f.y = -.04;
        f.x = Math.random();
      }
      if (f.x > 1.04) f.x = -.04;
      if (f.x < -.04) f.x = 1.04;
      const x = f.x * width + Math.sin(t * .57 + f.phase) * f.sway;
      const y = f.y * height;
      // Keep the pointer and the area being read clear of falling crystals.
      const distance = Math.hypot(x - pointerX, y - pointerY);
      const fade = Math.max(0, Math.min(1, (distance - 40) / 90));
      if (!fade) continue;
      ctx.globalAlpha = f.opacity * fade;
      const r = f.size / 2;
      if (f.cut) {
        ctx.save();
        ctx.translate(x, y);
        ctx.rotate(f.phase + t * f.spin);
        ctx.drawImage(sprites[f.cut], -r, -r, f.size, f.size);
        ctx.restore();
      } else {
        ctx.drawImage(sprites[0], x - r, y - r, f.size, f.size);
      }
    }
  }

  function sync() {
    cancelAnimationFrame(frame);
    const intensity = root.dataset.uiSnowfall;
    if (root.dataset.uiHoliday !== "on" || intensity === "off" || root.dataset.uiMotion !== "on" ||
        root.dataset.uiContrast === "high" || reduced.matches || document.hidden) {
      canvas.width = canvas.height = 0;
      return;
    }
    // No continuous painting behind a modal or an inactive window.
    if (root.classList.contains("ui-background") ||
        document.querySelector("dialog[open], .modal-backdrop:not(.hidden), .archive-backdrop")) return;
    const rect = canvas.getBoundingClientRect();
    width = rect.width;
    height = rect.height;
    if (!width || !height) return;
    const ratio = Math.min(devicePixelRatio, 1.5);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    const color = root.dataset.uiTheme === "white" ? "#438fbd" : "#e2f8ff";
    if (color !== palette) {
      palette = color;
      sprites = [0, 1, 2].map(cut => sprite(color, cut));
    }
    const density = { light: .4, normal: 1, heavy: 1.65 }[intensity] ?? 1;
    const count = Math.round(Math.min(180, width * height / 10800) * density);
    while (snow.length < count) snow.push(flake(snow.length));
    snow.length = count;
    previous = 0;
    frame = requestAnimationFrame(draw);
  }

  window.addEventListener("pointermove", e => {
    pointerX = e.clientX;
    pointerY = e.clientY - (window.innerHeight - height);
  }, { passive: true });
  document.addEventListener("pointerleave", () => { pointerX = pointerY = -1000; });
  const observer = new MutationObserver(sync);
  observer.observe(root, {
    attributes: true,
    attributeFilter: ["data-ui-holiday", "data-ui-snowfall", "data-ui-motion", "data-ui-contrast", "data-ui-theme", "class", "style"],
  });
  for (const modal of document.querySelectorAll("dialog, .modal-backdrop")) {
    observer.observe(modal, { attributes: true, attributeFilter: ["open", "class"] });
  }
  // The archive preview is created and removed as a direct child of body.
  observer.observe(document.body, { childList: true });
  document.addEventListener("visibilitychange", sync);
  window.addEventListener("resize", sync);
  reduced.addEventListener("change", sync);
  sync();
})();
