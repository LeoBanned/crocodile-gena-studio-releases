(() => {
  "use strict";
  const root = document.documentElement;

  /* 1. Full-width top festive garland under titlebar */
  const garland = document.createElement("div");
  garland.className = "holiday-garland";
  garland.setAttribute("aria-hidden", "true");
  const bulbPalette = ["c-gold", "c-ice", "c-rose", "c-mint", "c-gold", "c-violet"];
  const segments = 8;
  const segWidth = 180;
  const totalW = segments * segWidth;
  let wirePath = "M0 3";
  let bulbsSvg = "";
  let bulbIdx = 0;
  for (let s = 0; s < segments; s++) {
    const x0 = s * segWidth;
    const xMid = x0 + segWidth / 2;
    const x1 = x0 + segWidth;
    wirePath += ` Q${xMid} 24 ${x1} 3`;
    for (let k = 1; k <= 3; k++) {
      const t = k / 4;
      const bx = x0 + segWidth * t;
      // Quadratic Bezier Y for P0=3, P1=24, P2=3 -> y(t) = 3 + 2*t*(1-t)*21
      const by = 3 + 42 * t * (1 - t);
      const cls = bulbPalette[bulbIdx++ % bulbPalette.length];
      bulbsSvg +=
        `<circle class="holiday-garland-halo ${cls}" cx="${bx.toFixed(1)}" cy="${(by + 8.5).toFixed(1)}" r="9"/>` +
        `<rect class="holiday-garland-cap" x="${(bx - 2).toFixed(1)}" y="${(by - 0.5).toFixed(1)}" width="4" height="3.2" rx="1"/>` +
        `<ellipse class="holiday-garland-bulb ${cls}" cx="${bx.toFixed(1)}" cy="${(by + 7.2).toFixed(1)}" rx="3.1" ry="4.8"/>`;
    }
  }
  garland.innerHTML = `<svg viewBox="0 0 ${totalW} 44" preserveAspectRatio="xMidYMin slice"><path class="holiday-garland-wire" d="${wirePath}"/>${bulbsSvg}</svg>`;
  document.body.append(garland);

  /* 2. Frosted glass season pill in page topbar */
  const badge = document.createElement("div");
  badge.className = "holiday-season";
  badge.setAttribute("data-i18n-skip", "");
  badge.innerHTML =
    '<svg class="holiday-season-flake" viewBox="0 0 24 24" aria-hidden="true">' +
    '<path d="M12 2v20M2 12h20M4.9 4.9l14.2 14.2M19.1 4.9L4.9 19.1"/>' +
    '<path d="M9.5 4.5L12 7l2.5-2.5M9.5 19.5L12 17l2.5 2.5M4.5 9.5L7 12l-2.5 2.5M19.5 9.5L17 12l2.5 2.5"/>' +
    "</svg><span></span>";
  document.querySelector(".page-topbar")?.append(badge);

  function translate() {
    const now = new Date();
    const year = now.getMonth() === 0 ? now.getFullYear() : now.getFullYear() + 1;
    const span = badge.querySelector("span");
    if (span) {
      span.textContent = `${window.cgsI18n?.language === "en" ? "Winter edition" : "Новогодний сезон"} · ${year}`;
    }
  }
  translate();
  window.addEventListener("cgs:language-changed", translate);

  /* 3. Home hero winter aurora, frosted rim, glossy ornaments & twinkling stars */
  const scene = document.createElement("div");
  scene.className = "holiday-hero-scene";
  scene.setAttribute("aria-hidden", "true");
  scene.innerHTML = `
    <div class="holiday-aurora"></div>
    <div class="holiday-frost-edge"></div>
    <svg class="holiday-ornaments" viewBox="0 0 220 230">
      <defs>
        <linearGradient id="holiday-cap-grad" x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stop-color="#a88446"/>
          <stop offset="50%" stop-color="#f7e3ab"/>
          <stop offset="100%" stop-color="#8b6b33"/>
        </linearGradient>
        <radialGradient id="holiday-ball-gold" cx="32%" cy="28%" r="68%">
          <stop offset="0%" stop-color="#fff4cf"/>
          <stop offset="38%" stop-color="#e5b864"/>
          <stop offset="78%" stop-color="#9e6f29"/>
          <stop offset="100%" stop-color="#4e3512"/>
        </radialGradient>
        <radialGradient id="holiday-ball-accent" cx="32%" cy="28%" r="68%">
          <stop offset="0%" stop-color="#e8fff9"/>
          <stop offset="40%" stop-color="var(--accent)"/>
          <stop offset="82%" stop-color="#19594c"/>
          <stop offset="100%" stop-color="#0b2824"/>
        </radialGradient>
        <radialGradient id="holiday-ball-ice" cx="32%" cy="28%" r="68%">
          <stop offset="0%" stop-color="#f2fbff"/>
          <stop offset="40%" stop-color="#76ceff"/>
          <stop offset="80%" stop-color="#22689c"/>
          <stop offset="100%" stop-color="#0e2c48"/>
        </radialGradient>
      </defs>
      <g class="holiday-ornament holiday-ornament-one">
        <path class="holiday-ornament-string" d="M52 0V66"/>
        <rect class="holiday-ornament-cap" x="47" y="64" width="10" height="6" rx="2"/>
        <circle cx="52" cy="91" r="22" fill="url(#holiday-ball-gold)"/>
        <ellipse class="holiday-ball-shine" cx="44" cy="82" rx="6" ry="4" transform="rotate(-28 44 82)"/>
        <path class="holiday-ball-detail" d="M32 88Q52 101 72 88M33 96Q52 108 71 96"/>
      </g>
      <g class="holiday-ornament holiday-ornament-two">
        <path class="holiday-ornament-string" d="M126 0V108"/>
        <rect class="holiday-ornament-cap" x="120" y="106" width="12" height="7" rx="2"/>
        <circle cx="126" cy="140" r="28" fill="url(#holiday-ball-accent)"/>
        <ellipse class="holiday-ball-shine" cx="116" cy="128" rx="8" ry="5" transform="rotate(-28 116 128)"/>
        <path class="holiday-ball-detail" d="m126 123 3.5 11.5 11.5 3.5-11.5 3.5-3.5 11.5-3.5-11.5-11.5-3.5 11.5-3.5Z"/>
      </g>
      <g class="holiday-ornament holiday-ornament-three">
        <path class="holiday-ornament-string" d="M186 0V52"/>
        <rect class="holiday-ornament-cap" x="182" y="50" width="8" height="5" rx="1.5"/>
        <circle cx="186" cy="71" r="17" fill="url(#holiday-ball-ice)"/>
        <ellipse class="holiday-ball-shine" cx="180" cy="64" rx="4.5" ry="3" transform="rotate(-26 180 64)"/>
        <path class="holiday-ball-detail" d="M171 72Q186 82 201 72"/>
      </g>
      <path class="holiday-twinkle-star s1" d="M88 32l2.4 7.6 7.6 2.4-7.6 2.4L88 52l-2.4-7.6L78 42l7.6-2.4Z"/>
      <path class="holiday-twinkle-star s2" d="M164 114l1.8 5.6 5.6 1.8-5.6 1.8-1.8 5.6-1.8-5.6-5.6-1.8 5.6-1.8Z"/>
      <path class="holiday-twinkle-star s3" d="M24 128l1.6 4.8 4.8 1.6-4.8 1.6-1.6 4.8-1.6-4.8-4.8-1.6 4.8-1.6Z"/>
    </svg>`;
  document.querySelector(".home-hero")?.append(scene);

  /* 4. Multi-layer 60 FPS crystalline snowfall + stardust sparkles */
  const canvas = document.createElement("canvas");
  canvas.className = "holiday-snow";
  canvas.setAttribute("aria-hidden", "true");
  document.body.append(canvas);
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let frame = 0;
  let previous = 0;
  let width = 1;
  let height = 1;
  let isLight = false;
  let sprites = [];
  let pointerX = -9999;
  let pointerY = -9999;

  function buildCrystalSprite(size, color, variant) {
    const off = document.createElement("canvas");
    off.width = size;
    off.height = size;
    const c = off.getContext("2d");
    if (!c) return off;
    const half = size / 2;
    const r = half * 0.78;
    c.translate(half, half);
    c.strokeStyle = color;
    c.fillStyle = color;
    c.lineCap = "round";
    c.lineWidth = Math.max(1, size * 0.055);
    c.shadowColor = color;
    c.shadowBlur = size * 0.16;

    for (let i = 0; i < 6; i++) {
      c.save();
      c.rotate((i * Math.PI) / 3);
      c.beginPath();
      c.moveTo(0, 0);
      c.lineTo(0, -r);
      c.stroke();

      // Side crystalline branches
      const b1 = r * 0.48;
      const b2 = r * 0.74;
      const wing = variant === 0 ? r * 0.28 : r * 0.22;
      c.beginPath();
      c.moveTo(0, -b1);
      c.lineTo(-wing, -(b1 + wing * 0.85));
      c.moveTo(0, -b1);
      c.lineTo(wing, -(b1 + wing * 0.85));
      if (variant !== 2) {
        c.moveTo(0, -b2);
        c.lineTo(-wing * 0.7, -(b2 + wing * 0.58));
        c.moveTo(0, -b2);
        c.lineTo(wing * 0.7, -(b2 + wing * 0.58));
      }
      c.stroke();
      c.restore();
    }
    c.beginPath();
    c.arc(0, 0, Math.max(1, size * 0.065), 0, Math.PI * 2);
    c.fill();
    return off;
  }

  function buildSoftSprite(size, color) {
    const off = document.createElement("canvas");
    off.width = size;
    off.height = size;
    const c = off.getContext("2d");
    if (!c) return off;
    const half = size / 2;
    const g = c.createRadialGradient(half, half, 0, half, half, half);
    g.addColorStop(0, color);
    g.addColorStop(0.45, color);
    g.addColorStop(1, "rgba(255,255,255,0)");
    c.fillStyle = g;
    c.beginPath();
    c.arc(half, half, half, 0, Math.PI * 2);
    c.fill();
    return off;
  }

  function rebuildSprites() {
    isLight = root.dataset.uiTheme === "white";
    const crystalColor = isLight ? "rgba(65, 130, 178, 0.92)" : "rgba(232, 246, 255, 0.96)";
    const softColor = isLight ? "rgba(86, 146, 192, 0.78)" : "rgba(220, 240, 255, 0.9)";
    sprites = [
      buildSoftSprite(16, softColor),
      buildCrystalSprite(26, crystalColor, 0),
      buildCrystalSprite(24, crystalColor, 1),
      buildCrystalSprite(22, crystalColor, 2),
    ];
  }

  const flakes = Array.from({ length: 72 }, (_, idx) => {
    const layer = idx < 34 ? 0 : idx < 56 ? 1 : 2; // 0: distant bokeh, 1: mid snow, 2: foreground crystals
    const size =
      layer === 0 ? 2.6 + Math.random() * 2.8 :
      layer === 1 ? 5.2 + Math.random() * 4.2 :
      10 + Math.random() * 8;
    return {
      x: Math.random(),
      y: Math.random(),
      vx: 0,
      size,
      layer,
      sprite: layer === 0 ? 0 : 1 + (idx % 3),
      speed: layer === 0 ? 12 + Math.random() * 14 : layer === 1 ? 22 + Math.random() * 18 : 34 + Math.random() * 24,
      swayAmp: layer === 0 ? 10 + Math.random() * 12 : 18 + Math.random() * 22,
      swayFreq: 0.45 + Math.random() * 0.65,
      phase: Math.random() * Math.PI * 2,
      angle: Math.random() * Math.PI * 2,
      spin: (Math.random() - 0.5) * (layer === 2 ? 0.85 : 0.4),
      alpha: layer === 0 ? 0.22 + Math.random() * 0.24 : layer === 1 ? 0.34 + Math.random() * 0.28 : 0.45 + Math.random() * 0.32,
    };
  });

  const sparkles = Array.from({ length: 18 }, () => ({
    x: Math.random(),
    y: Math.random() * 0.85,
    phase: Math.random() * Math.PI * 2,
    speed: 0.9 + Math.random() * 1.4,
    size: 2.5 + Math.random() * 3.2,
    gold: Math.random() < 0.58,
  }));

  function resize() {
    width = canvas.clientWidth || window.innerWidth || 1;
    height = canvas.clientHeight || Math.max(1, window.innerHeight - 52);
    const ratio = Math.min(devicePixelRatio || 1, 1.5);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    rebuildSprites();
  }

  function enabled() {
    return (
      root.dataset.uiHoliday === "on" &&
      root.dataset.uiMotion === "on" &&
      root.dataset.uiContrast !== "high" &&
      !reduced.matches &&
      !document.hidden
    );
  }

  function drawSparkle(x, y, size, alpha, gold) {
    ctx.save();
    ctx.translate(x, y);
    ctx.globalAlpha = alpha;
    ctx.fillStyle = gold
      ? (isLight ? "#d49622" : "#ffe49e")
      : (isLight ? "#2f86bf" : "#9be4ff");
    ctx.beginPath();
    ctx.moveTo(0, -size);
    ctx.quadraticCurveTo(0, 0, size, 0);
    ctx.quadraticCurveTo(0, 0, 0, size);
    ctx.quadraticCurveTo(0, 0, -size, 0);
    ctx.quadraticCurveTo(0, 0, 0, -size);
    ctx.fill();
    ctx.restore();
  }

  function draw(time) {
    frame = 0;
    if (!enabled()) return;
    frame = requestAnimationFrame(draw);

    const delta = previous ? Math.min((time - previous) / 1000, 0.05) : 0.016;
    previous = time;
    const t = time * 0.001;
    const wind = Math.sin(t * 0.28) * 14 + Math.cos(t * 0.13) * 8;

    ctx.clearRect(0, 0, width, height);

    // Subtle twinkling winter stardust
    for (const s of sparkles) {
      const pulse = 0.5 + 0.5 * Math.sin(t * s.speed + s.phase);
      const alpha = Math.pow(pulse, 3) * (isLight ? 0.34 : 0.52);
      if (alpha > 0.04) {
        drawSparkle(s.x * width, s.y * height, s.size * (0.75 + pulse * 0.45), alpha, s.gold);
      }
    }

    // 3-layer snowfall with gentle cursor breeze
    for (const f of flakes) {
      f.y += (f.speed * delta) / height;
      const sway = Math.sin(t * f.swayFreq + f.phase) * f.swayAmp;
      let px = f.x * width + sway + wind * (0.35 + f.layer * 0.35) * 0.4;
      let py = f.y * height;

      // Gentle breeze deflection around cursor
      const dx = px - pointerX;
      const dy = py - pointerY;
      const distSq = dx * dx + dy * dy;
      if (distSq < 11000 && distSq > 1) {
        const push = (1 - Math.sqrt(distSq) / 105) * (f.layer === 2 ? 26 : 14);
        f.vx += (dx / Math.sqrt(distSq)) * push * delta;
      }
      f.vx *= 0.94;
      f.x += (f.vx * delta + (wind * 0.22 * (0.5 + f.layer * 0.3) * delta)) / width;

      if (f.y > 1.04) {
        f.y = -0.04;
        f.x = Math.random();
        f.vx = 0;
      }
      if (f.x > 1.06) f.x = -0.05;
      if (f.x < -0.06) f.x = 1.05;

      px = f.x * width + sway;
      py = f.y * height;
      f.angle += f.spin * delta;

      const sprite = sprites[f.sprite] || sprites[0];
      if (!sprite) continue;

      ctx.save();
      ctx.globalAlpha = f.alpha;
      ctx.translate(px, py);
      if (f.layer > 0) ctx.rotate(f.angle);
      const half = f.size / 2;
      ctx.drawImage(sprite, -half, -half, f.size, f.size);
      ctx.restore();
    }
  }

  function sync() {
    cancelAnimationFrame(frame);
    frame = 0;
    previous = 0;
    resize();
    ctx.clearRect(0, 0, width, height);
    if (enabled()) frame = requestAnimationFrame(draw);
  }

  window.addEventListener(
    "pointermove",
    (e) => {
      pointerX = e.clientX;
      pointerY = e.clientY - 52;
    },
    { passive: true }
  );
  window.addEventListener(
    "pointerleave",
    () => {
      pointerX = -9999;
      pointerY = -9999;
    },
    { passive: true }
  );

  new MutationObserver(sync).observe(root, {
    attributes: true,
    attributeFilter: ["data-ui-holiday", "data-ui-motion", "data-ui-contrast", "data-ui-theme", "style"],
  });
  window.addEventListener("resize", sync);
  document.addEventListener("visibilitychange", sync);
  reduced.addEventListener("change", sync);
  sync();
})();
