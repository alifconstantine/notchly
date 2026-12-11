(() => {
  "use strict";

  // ==================== IPC Bridge (Local Windows Named Pipe via wry) ====================
  let nextReqId = 1;
  const pending = new Map();

  window.__notchlyResolve = (id, response) => {
    const entry = pending.get(id);
    if (!entry) return;
    pending.delete(id);
    entry.resolve(response);
  };

  function sendIpc(req) {
    return new Promise((resolve, reject) => {
      const id = nextReqId++;
      pending.set(id, { resolve, reject });
      try {
        window.ipc.postMessage(JSON.stringify({ id, req }));
      } catch (err) {
        pending.delete(id);
        reject(err);
      }
      setTimeout(() => {
        if (pending.has(id)) {
          pending.delete(id);
          resolve({ type: "error", payload: "IPC timeout" });
        }
      }, 4000);
    });
  }

  // ==================== i18n Catalog (EN / ID / ZH-CN / JA) ====================
  const I18N = {
    en: {
      mode_simple: "Simple",
      mode_advanced: "Advanced",
      search: "Search",
      nav_home: "Home",
      nav_appearance: "Appearance",
      nav_studio: "Liquid Glass",
      nav_island: "Dynamic Island",
      nav_general: "General",
      nav_about: "About & Diagnostics",
    },
    id: {
      mode_simple: "Simpel",
      mode_advanced: "Lanjutan",
      search: "Cari",
      nav_home: "Beranda",
      nav_appearance: "Tampilan",
      nav_studio: "Liquid Glass",
      nav_island: "Dynamic Island",
      nav_general: "Umum",
      nav_about: "Tentang & Diagnostik",
    },
    "zh-CN": {
      mode_simple: "简洁",
      mode_advanced: "高级",
      search: "搜索",
      nav_home: "主页",
      nav_appearance: "外观",
      nav_studio: "液态玻璃",
      nav_island: "灵动岛",
      nav_general: "通用",
      nav_about: "关于与诊断",
    },
    ja: {
      mode_simple: "シンプル",
      mode_advanced: "詳細",
      search: "検索",
      nav_home: "ホーム",
      nav_appearance: "外観",
      nav_studio: "Liquid Glass",
      nav_island: "Dynamic Island",
      nav_general: "一般",
      nav_about: "情報と診断",
    },
  };

  function tr(key) {
    const loc = state.config?.locale || "en";
    return (I18N[loc] && I18N[loc][key]) || I18N.en[key] || key;
  }

  // ==================== State & Navigation History ====================
  const state = {
    page: "home",
    history: ["home"],
    historyIdx: 0,
    config: null,
    diagnostics: null,
    wallpaperPalette: [],
    wallpaperPreviewUrl: null,
    saveTimer: null,
    diagTimer: null,
  };

  // 6 Clean macOS System Settings Sidebar Items (NO Profiles, NO Widgets/Rainmeter/Tweaks)
  const PAGES = [
    { id: "home", labelKey: "nav_home", color: "#0A84FF", group: 0, icon: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m3 9 9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/></svg>` },
    { id: "appearance", labelKey: "nav_appearance", color: "#5E5CE6", group: 0, icon: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3v18"/><path d="M12 8h7"/><path d="M12 12h9"/><path d="M12 16h7"/></svg>` },
    { id: "studio", labelKey: "nav_studio", color: "#32ADE6", group: 0, icon: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2.69l5.66 5.66a8 8 0 1 1-11.31 0z"/></svg>` },
    { id: "island", labelKey: "nav_island", color: "#AF52DE", group: 1, icon: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="7" width="18" height="10" rx="5"/><circle cx="9" cy="12" r="1.2" fill="currentColor"/><circle cx="15" cy="12" r="1.2" fill="currentColor"/></svg>` },
    { id: "general", labelKey: "nav_general", color: "#8E8E93", group: 2, icon: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>` },
    { id: "about", labelKey: "nav_about", color: "#30D158", group: 2, icon: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>` },
  ];

  const APPLE_SWATCHES = [
    { name: "Blue", rgb: [10, 132, 255] },
    { name: "Purple", rgb: [191, 90, 242] },
    { name: "Pink", rgb: [255, 55, 95] },
    { name: "Red", rgb: [255, 69, 58] },
    { name: "Orange", rgb: [255, 159, 10] },
    { name: "Yellow", rgb: [255, 214, 10] },
    { name: "Green", rgb: [48, 209, 88] },
    { name: "Graphite", rgb: [142, 142, 147] },
  ];

  const TAB_NAMES = ["Media", "System", "Controls", "Focus", "Calendar", "Notes", "Clipboard", "Shelf"];

  const SEARCH_INDEX = [
    { page: "home", label: "Show Dynamic Island", desc: "Turn the Dynamic Island on or off" },
    { page: "home", label: "Show preview", desc: "Expand Island, Side Bubble, Volume HUD, Screenshot" },
    { page: "appearance", label: "Appearance (Light / Dark / Auto)", desc: "Choose light, dark, or automatic ink contrast" },
    { page: "appearance", label: "Accent colour & Match wallpaper", desc: "Follow desktop wallpaper accent automatically or pick a swatch" },
    { page: "appearance", label: "Live Glass & Glass surface", desc: "Liquid Frosted, Liquid Clear, Windows 11 WGC Live Glass" },
    { page: "appearance", label: "Reduce motion", desc: "Calmer motion feel" },
    { page: "studio", label: "Liquid Glass Editor", desc: "Refraction, depth, frost, chromatic dispersion, specular, rim, shadow" },
    { page: "island", label: "Position (Top Left / Top Center / Top Right)", desc: "Anchor Dynamic Island or Notch to top center or corners" },
    { page: "island", label: "Shape (Capsule / MacBook Notch)", desc: "Floating pill or corner/top-attached Notch with concave ears" },
    { page: "island", label: "Auto-hide Dynamic Island", desc: "Hide completely until cursor touches the top screen edge" },
    { page: "island", label: "Collapsed capsule items", desc: "Time, Date, Now Playing, Active Timer, Download Activity" },
    { page: "island", label: "Live activities & previews", desc: "Volume HUD, Battery, Caps Lock, Privacy Mic/Cam, Downloads, Copied, Reminders" },
    { page: "island", label: "Expanded panels (8 tabs)", desc: "Enable or disable individual Dynamic Island tabs" },
    { page: "island", label: "Expand on hover", desc: "Open the Dynamic Island when hovering the collapsed pill" },
    { page: "general", label: "Auto-hide Dynamic Island", desc: "Quick access to Auto-hide in General settings" },
    { page: "general", label: "Language (i18n)", desc: "English, Bahasa Indonesia, Mandarin, Japanese" },
    { page: "general", label: "Start with Windows", desc: "Per-user sign-in launch without admin rights" },
    { page: "general", label: "24-hour clock", desc: "Switch between 24-hour and 12-hour AM/PM clock" },
    { page: "general", label: "Privacy & Network Gate", desc: "Zero telemetry; master offline switch" },
    { page: "about", label: "Resource use (live)", desc: "Daemon RAM, CPU, GPU adapter, frames rendered" },
    { page: "about", label: "Network ledger", desc: "Zero outbound telemetry verification" },
  ];

  // ==================== Helpers ====================
  function rgbToHex([r, g, b]) {
    return "#" + [r, g, b].map((v) => Math.max(0, Math.min(255, v)).toString(16).padStart(2, "0")).join("");
  }

  function hexToRgb(hex) {
    const clean = hex.replace("#", "");
    if (clean.length !== 6) return [10, 132, 255];
    return [
      parseInt(clean.slice(0, 2), 16) || 0,
      parseInt(clean.slice(2, 4), 16) || 0,
      parseInt(clean.slice(4, 6), 16) || 0,
    ];
  }

  function applyThemeCss() {
    if (!state.config) return;
    const [r, g, b] = state.config.accent_rgb || [10, 132, 255];
    document.documentElement.style.setProperty("--accent", `rgb(${r}, ${g}, ${b})`);
    document.documentElement.style.setProperty("--accent-rgb", `${r}, ${g}, ${b}`);
    document.body.classList.toggle("advanced-mode", !!state.config.advanced_settings);
    document.getElementById("modeSimpleBtn").classList.toggle("active", !state.config.advanced_settings);
    document.getElementById("modeAdvancedBtn").classList.toggle("active", !!state.config.advanced_settings);
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = tr(el.dataset.i18n);
    });
    document.getElementById("searchInput").placeholder = tr("search");
  }

  let toastTimer = null;
  function showToast(msg) {
    const el = document.getElementById("toast");
    el.textContent = msg;
    el.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 2200);
  }

  function pushConfigLive(immediate = false) {
    applyThemeCss();
    clearTimeout(state.saveTimer);
    const send = async () => {
      const resp = await sendIpc({ type: "apply_config", payload: state.config });
      if (resp?.type === "error") showToast(resp.payload);
    };
    if (immediate) send();
    else state.saveTimer = setTimeout(send, 40);
  }

  async function runAction(action, arg, refreshAfter = false) {
    const payload = arg !== undefined ? { action, arg } : { action };
    const resp = await sendIpc({ type: "run_action", payload });
    if (resp?.type === "ack" && resp.payload?.message) showToast(resp.payload.message);
    if (resp?.type === "error") showToast(resp.payload);
    if (refreshAfter) await loadSnapshot(true);
  }

  async function loadSnapshot(rerender = true) {
    const resp = await sendIpc({ type: "get_snapshot" });
    if (resp?.type === "snapshot" && resp.payload) {
      state.config = resp.payload.config;
      state.diagnostics = resp.payload.diagnostics;
      state.wallpaperPalette = resp.payload.wallpaper_palette || [];
      state.wallpaperPreviewUrl = resp.payload.wallpaper_preview_data_url || null;
      const badge = document.getElementById("liveStatusBadge");
      const text = document.getElementById("liveStatusText");
      const standalone = (state.diagnostics.gpu_adapter || "").includes("Standalone");
      badge.classList.toggle("offline", standalone);
      text.textContent = standalone ? "Standalone" : "Live";
      applyThemeCss();
      if (rerender) {
        renderNav();
        renderPage();
      }
    }
  }

  // ==================== Navigation & History ====================
  function updateHistoryButtons() {
    document.getElementById("navBackBtn").disabled = state.historyIdx <= 0;
    document.getElementById("navFwdBtn").disabled = state.historyIdx >= state.history.length - 1;
  }

  function renderNav() {
    const nav = document.getElementById("sidebarNav");
    let html = "";
    let lastGroup = 0;
    PAGES.forEach((p, idx) => {
      if (idx > 0 && p.group !== lastGroup) {
        html += `<div class="nav-divider"></div>`;
      }
      lastGroup = p.group;
      html += `
        <button class="nav-btn ${state.page === p.id ? "active" : ""}" data-page="${p.id}" type="button">
          <span class="nav-icon-badge" style="background:${p.color}">${p.icon}</span>
          <span>${tr(p.labelKey)}</span>
        </button>`;
    });
    nav.innerHTML = html;
    nav.querySelectorAll(".nav-btn").forEach((btn) => {
      btn.addEventListener("click", () => selectPage(btn.dataset.page));
    });
    updateHistoryButtons();
  }

  function selectPage(pageId, highlightLabel = null, recordHistory = true) {
    if (recordHistory && state.page !== pageId) {
      state.history = state.history.slice(0, state.historyIdx + 1);
      state.history.push(pageId);
      state.historyIdx = state.history.length - 1;
    }
    state.page = pageId;
    renderNav();
    renderPage();
    clearInterval(state.diagTimer);
    if (pageId === "about") {
      state.diagTimer = setInterval(() => loadSnapshot(true), 2000);
    }
    if (highlightLabel) {
      setTimeout(() => {
        const rows = [...document.querySelectorAll(".row")];
        const keyword = highlightLabel.toLowerCase().split(" ")[0];
        const hit = rows.find((r) => r.textContent.toLowerCase().includes(keyword));
        if (hit) {
          hit.scrollIntoView({ behavior: "smooth", block: "center" });
          hit.classList.add("flash");
          setTimeout(() => hit.classList.remove("flash"), 1400);
        }
      }, 60);
    }
  }

  function wireSearch() {
    const input = document.getElementById("searchInput");
    const popup = document.getElementById("searchPopup");
    const hide = () => popup.classList.add("hidden");

    input.addEventListener("input", () => {
      const q = input.value.trim().toLowerCase();
      if (q.length < 2) return hide();
      const hits = SEARCH_INDEX.filter(
        (h) => h.label.toLowerCase().includes(q) || h.desc.toLowerCase().includes(q) || h.page.includes(q)
      ).slice(0, 7);
      if (!hits.length) return hide();
      popup.innerHTML = hits
        .map(
          (h, i) => `
          <button class="search-item" data-idx="${i}" type="button">
            <span class="search-item-title">${h.label}</span>
            <span class="search-item-meta">${h.page.toUpperCase()} · ${h.desc}</span>
          </button>`
        )
        .join("");
      popup.classList.remove("hidden");
      popup.querySelectorAll(".search-item").forEach((btn) => {
        btn.addEventListener("mousedown", (e) => {
          e.preventDefault();
          const hit = hits[Number(btn.dataset.idx)];
          input.value = "";
          hide();
          selectPage(hit.page, hit.label);
        });
      });
    });

    input.addEventListener("blur", () => setTimeout(hide, 120));
    window.addEventListener("keydown", (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        input.focus();
        input.select();
      }
    });
  }

  // ==================== Control Helpers ====================
  function toggleHtml(id, checked) {
    return `<label class="switch"><input id="${id}" type="checkbox" ${checked ? "checked" : ""} /><span class="switch-track"></span></label>`;
  }

  function sliderHtml(id, min, max, step, val, fmt) {
    return `
      <div class="slider-wrap">
        <input id="${id}" class="slider" type="range" min="${min}" max="${max}" step="${step}" value="${val}" />
        <span id="${id}_val" class="slider-val">${fmt(val)}</span>
      </div>`;
  }

  function bindToggle(id, onChange) {
    const el = document.getElementById(id);
    if (el) el.addEventListener("change", () => onChange(el.checked));
  }

  function bindSlider(id, fmt, onChange) {
    const el = document.getElementById(id);
    const valEl = document.getElementById(`${id}_val`);
    if (!el) return;
    el.addEventListener("input", () => {
      const v = parseFloat(el.value);
      if (valEl) valEl.textContent = fmt(v);
      onChange(v);
    });
  }

  function bindSegmented(groupId, onSelect) {
    const wrap = document.getElementById(groupId);
    if (!wrap) return;
    wrap.querySelectorAll(".seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        wrap.querySelectorAll(".seg-btn").forEach((b) => b.classList.remove("active"));
        btn.classList.add("active");
        onSelect(btn.dataset.val);
      });
    });
  }

  function bannerBgStyle() {
    if (state.wallpaperPreviewUrl) {
      return `background-image: linear-gradient(180deg, rgba(0,0,0,0.08) 0%, rgba(0,0,0,0.42) 100%), url('${state.wallpaperPreviewUrl}');`;
    }
    return `background-image: linear-gradient(135deg, #2b3556 0%, #44315e 52%, #1d2c40 100%);`;
  }

  function applyGlassPillStyle(el, g) {
    if (!el) return;
    const blurPx = Math.max(1, g.frost * 1.15);
    const borderA = Math.min(0.60, g.hairline * 1.4 + g.specular * 0.25);
    el.style.backdropFilter = `blur(${blurPx.toFixed(1)}px) saturate(${(1.1 + g.dispersion * 0.6).toFixed(2)})`;
    el.style.background = `rgba(22, 24, 32, ${(0.20 + g.tint_strength * 0.8).toFixed(2)})`;
    el.style.border = `1px solid rgba(255, 255, 255, ${borderA.toFixed(2)})`;
    el.style.boxShadow = `0 8px 24px rgba(0, 0, 0, ${(g.shadow_opacity * 1.5).toFixed(2)})`;
  }

  // ==================== Page Renderers ====================
  function renderPage() {
    const pageMeta = PAGES.find((p) => p.id === state.page) || PAGES[0];
    document.getElementById("pageTitle").textContent = tr(pageMeta.labelKey);

    const host = document.getElementById("pageContent");
    host.scrollTop = 0;
    if (!state.config) {
      host.innerHTML = `<section class="section"><div class="card"><div class="row"><div class="row-info"><div class="row-label">Connecting to Notchly...</div></div></div></div></section>`;
      return;
    }

    switch (state.page) {
      case "home": renderHome(host); break;
      case "appearance": renderAppearance(host); break;
      case "studio": renderStudio(host); break;
      case "island": renderIsland(host); break;
      case "general": renderGeneral(host); break;
      case "about": renderAbout(host); break;
    }
  }

  function renderHome(host) {
    const c = state.config;
    const d = state.diagnostics || {};
    host.innerHTML = `
      <section class="section">
        <div class="card">
          <div style="padding:14px 15px">
            <div class="glass-banner" style="${bannerBgStyle()}">
              <div class="glass-banner-overlay-bar" style="justify-content:${c.position === "top_left" ? "flex-start" : c.position === "top_right" ? "flex-end" : "center"}">
                <div id="homePreviewPill" class="glass-banner-pill">
                  <span>Notchly</span>
                  <span style="opacity:0.65">·</span>
                  <span style="opacity:0.85">${c.shape === "notch" ? "MacBook Notch" : "Capsule"}</span>
                </div>
              </div>
              <div style="display:flex;align-items:flex-end;justify-content:space-between;gap:12px">
                <div>
                  <div class="glass-banner-caption">Notchly Desktop</div>
                  <div style="font-size:11.5px;color:rgba(255,255,255,0.82)">${c.live_glass ? "Live Glass (WGC)" : "Wallpaper Glass"} · ${c.preset === "clear" ? "Liquid Clear" : "Liquid Frosted"}</div>
                </div>
                <div class="row-control">
                  <button id="homeExpandBtn" class="btn btn-primary" type="button">Show Preview</button>
                  <button id="homeBubbleBtn" class="btn" type="button">Side Bubble</button>
                  <button id="homeShotBtn" class="btn" type="button">Screenshot</button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Quick toggles</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Dynamic Island</div>
              <div class="row-desc">Show or hide the Liquid Glass Dynamic Island on your desktop.</div>
            </div>
            <div class="row-control">${toggleHtml("homeIslandOn", c.island_enabled)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Auto-hide Dynamic Island</div>
              <div class="row-desc">Hide completely when idle; touch the top screen edge to bring it back.</div>
            </div>
            <div class="row-control">${toggleHtml("homeAutoHide", c.auto_hide)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Wallpaper accent colour</div>
              <div class="row-desc">Automatically match active controls and highlights to your Windows wallpaper.</div>
            </div>
            <div class="row-control">${toggleHtml("homeWpAccent", c.accent_from_wallpaper)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Live Glass (Windows 11 WGC)</div>
              <div class="row-desc">Refract windows behind the Dynamic Island in real time.</div>
            </div>
            <div class="row-control">${toggleHtml("homeLiveGlass", c.live_glass)}</div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Status & privacy</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Offline by design (${d.network_requests || 0} network calls)</div>
              <div class="row-desc">Zero telemetry. Daemon RAM: ${(d.ram_mb || 0).toFixed(1)} MB · Settings frees 100% WebView2 RAM on close.</div>
            </div>
            <div class="row-control">
              <button id="homeReviewAbout" class="btn" type="button">Diagnostics</button>
            </div>
          </div>
        </div>
      </section>
    `;

    applyGlassPillStyle(document.getElementById("homePreviewPill"), c.glass);
    document.getElementById("homeExpandBtn").onclick = () => runAction("expand_tab", 2);
    document.getElementById("homeBubbleBtn").onclick = () => runAction("preview_bubble", "caps");
    document.getElementById("homeShotBtn").onclick = () => runAction("take_screenshot");
    document.getElementById("homeReviewAbout").onclick = () => selectPage("about");
    bindToggle("homeIslandOn", (v) => { c.island_enabled = v; pushConfigLive(true); });
    bindToggle("homeAutoHide", (v) => { c.auto_hide = v; pushConfigLive(true); });
    bindToggle("homeWpAccent", (v) => {
      c.accent_from_wallpaper = v;
      if (v && state.wallpaperPalette.length) c.accent_rgb = state.wallpaperPalette[0];
      pushConfigLive(true);
    });
    bindToggle("homeLiveGlass", (v) => { c.live_glass = v; pushConfigLive(true); renderPage(); });
  }

  function renderAppearance(host) {
    const c = state.config;
    const curHex = rgbToHex(c.accent_rgb);
    const activeSwatch = APPLE_SWATCHES.find((s) => rgbToHex(s.rgb).toLowerCase() === curHex.toLowerCase());
    const activeName = c.accent_from_wallpaper ? "Wallpaper" : (activeSwatch ? activeSwatch.name : "Custom");

    host.innerHTML = `
      <section class="section">
        <div class="card">
          <div class="appearance-row">
            <div class="row-label" style="padding-top:4px">Appearance</div>
            <div class="theme-thumbs">
              <button class="theme-thumb-btn ${c.theme_mode === "light" ? "active" : ""}" data-theme="light" type="button">
                <div class="theme-thumb-box thumb-light"><div class="thumb-win"></div></div>
                <span>Light</span>
              </button>
              <button class="theme-thumb-btn ${c.theme_mode === "dark" ? "active" : ""}" data-theme="dark" type="button">
                <div class="theme-thumb-box thumb-dark"><div class="thumb-win"></div></div>
                <span>Dark</span>
              </button>
              <button class="theme-thumb-btn ${c.theme_mode === "auto" ? "active" : ""}" data-theme="auto" type="button">
                <div class="theme-thumb-box thumb-auto"><div class="thumb-win"></div></div>
                <span>Auto</span>
              </button>
            </div>
          </div>

          <div class="glass-preview-row">
            <div>
              <div class="row-label">Liquid Glass</div>
              <div class="row-desc" style="margin-top:4px">Adjust glass frost & clarity live on your desktop.</div>
            </div>
            <div>
              <div class="glass-banner" style="${bannerBgStyle()}">
                <div class="glass-banner-overlay-bar">
                  <div id="appGlassPillA" class="glass-banner-pill">16:45 · Fri, 11 Dec</div>
                  <div id="appGlassPillB" class="glass-banner-pill" style="padding:0 12px">Notchly</div>
                </div>
                <div class="glass-banner-caption">${c.live_glass ? "Live Glass" : "Wallpaper Glass"} · ${c.preset === "clear" ? "Clear" : "Frosted"}</div>
              </div>
              <div class="glass-banner-slider">
                <span style="font-size:11px;color:var(--text-3)">Clear</span>
                <input id="appFrostQuick" class="slider" type="range" min="1" max="22" step="0.5" value="${c.glass.frost}" />
                <span style="font-size:11px;color:var(--text-3)">Frosted</span>
              </div>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Theme & Accent Colour</div>
        <div class="card">
          <div class="row" style="align-items:flex-start">
            <div class="row-info">
              <div class="row-label">Color</div>
              <div class="row-desc">Active: ${activeName}</div>
            </div>
            <div class="row-control">
              <div class="swatch-list">
                <div class="swatch-item">
                  <button id="swatchAutoWp" class="swatch-btn swatch-wheel ${c.accent_from_wallpaper ? "active" : ""}" title="Match my wallpaper" type="button"></button>
                  ${c.accent_from_wallpaper ? `<span class="swatch-caption">Auto</span>` : ""}
                </div>
                ${APPLE_SWATCHES.map((s) => {
                  const hex = rgbToHex(s.rgb);
                  const isAct = !c.accent_from_wallpaper && hex.toLowerCase() === curHex.toLowerCase();
                  return `
                    <div class="swatch-item">
                      <button class="swatch-btn ${isAct ? "active" : ""}" style="background:${hex}" data-hex="${hex}" title="${s.name}" type="button"></button>
                      ${isAct ? `<span class="swatch-caption">${s.name}</span>` : ""}
                    </div>`;
                }).join("")}
                <input id="customAccent" class="color-input" type="color" value="${curHex}" title="Custom colour" />
              </div>
            </div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Match my wallpaper</div>
              <div class="row-desc">Automatically picks your accent colour from the current Windows wallpaper and updates when it changes.</div>
            </div>
            <div class="row-control">${toggleHtml("appMatchWp", c.accent_from_wallpaper)}</div>
          </div>
          ${state.wallpaperPalette.length ? `
          <div class="row">
            <div class="row-info">
              <div class="row-label">Use a wallpaper colour</div>
              <div class="row-desc">Colours extracted from your current desktop wallpaper.</div>
            </div>
            <div class="row-control">
              <div class="swatch-list">
                ${state.wallpaperPalette.map((rgb) => {
                  const hex = rgbToHex(rgb);
                  return `<button class="swatch-btn" style="background:${hex}" data-wphex="${hex}" title="${hex}" type="button"></button>`;
                }).join("")}
              </div>
            </div>
          </div>` : ""}
        </div>
      </section>

      <section class="section">
        <div class="section-title">Glass & Motion</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Live glass</div>
              <div class="row-desc">Refracts live windows behind the Dynamic Island using Windows 11 WGC.</div>
            </div>
            <div class="row-control">${toggleHtml("appLiveGlass", c.live_glass)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Surface preset</div>
              <div class="row-desc">Switch quickly between Liquid Frosted and Liquid Clear, or open the full Glass Editor.</div>
            </div>
            <div class="row-control">
              <div id="appPresetSeg" class="segmented">
                <button class="seg-btn ${c.preset !== "clear" ? "active" : ""}" data-val="frosted" type="button">Frosted</button>
                <button class="seg-btn ${c.preset === "clear" ? "active" : ""}" data-val="clear" type="button">Clear</button>
              </div>
              <button id="appOpenStudio" class="btn" type="button">Edit glass</button>
            </div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Reduce motion</div>
              <div class="row-desc">Reduces spring movement across the Dynamic Island without changing its glass look.</div>
            </div>
            <div class="row-control">${toggleHtml("appReduceMotion", c.reduce_motion)}</div>
          </div>
        </div>
      </section>
    `;

    const refreshPreviewPills = () => {
      applyGlassPillStyle(document.getElementById("appGlassPillA"), c.glass);
      applyGlassPillStyle(document.getElementById("appGlassPillB"), c.glass);
    };
    refreshPreviewPills();

    host.querySelectorAll("[data-theme]").forEach((btn) => {
      btn.onclick = () => { c.theme_mode = btn.dataset.theme; pushConfigLive(true); renderPage(); };
    });
    const quickFrost = document.getElementById("appFrostQuick");
    quickFrost.addEventListener("input", () => {
      const v = parseFloat(quickFrost.value);
      c.glass.use_custom = true;
      c.glass.frost = v;
      c.preset = v < 6.5 ? "clear" : "frosted";
      refreshPreviewPills();
      pushConfigLive(false);
    });
    document.getElementById("swatchAutoWp").onclick = () => {
      c.accent_from_wallpaper = true;
      if (state.wallpaperPalette.length) c.accent_rgb = state.wallpaperPalette[0];
      pushConfigLive(true);
      renderPage();
    };
    host.querySelectorAll("[data-hex]").forEach((btn) => {
      btn.onclick = () => {
        c.accent_from_wallpaper = false;
        c.accent_rgb = hexToRgb(btn.dataset.hex);
        pushConfigLive(true);
        renderPage();
      };
    });
    host.querySelectorAll("[data-wphex]").forEach((btn) => {
      btn.onclick = () => {
        c.accent_from_wallpaper = false;
        c.accent_rgb = hexToRgb(btn.dataset.wphex);
        pushConfigLive(true);
        renderPage();
      };
    });
    const picker = document.getElementById("customAccent");
    picker.addEventListener("input", () => {
      c.accent_from_wallpaper = false;
      c.accent_rgb = hexToRgb(picker.value);
      pushConfigLive(false);
    });
    bindToggle("appMatchWp", (v) => {
      c.accent_from_wallpaper = v;
      if (v && state.wallpaperPalette.length) c.accent_rgb = state.wallpaperPalette[0];
      pushConfigLive(true);
      renderPage();
    });
    bindToggle("appLiveGlass", (v) => { c.live_glass = v; pushConfigLive(true); renderPage(); });
    bindSegmented("appPresetSeg", (v) => {
      c.preset = v;
      c.glass.use_custom = false;
      c.glass.frost = v === "clear" ? 3.5 : 11.0;
      pushConfigLive(true);
      renderPage();
    });
    document.getElementById("appOpenStudio").onclick = () => selectPage("studio");
    bindToggle("appReduceMotion", (v) => { c.reduce_motion = v; pushConfigLive(true); });
  }

  function renderStudio(host) {
    const c = state.config;
    const g = c.glass;
    const updatePill = () => applyGlassPillStyle(document.getElementById("studioPill"), g);

    host.innerHTML = `
      <section class="section">
        <div class="card">
          <div style="padding:14px 15px">
            <div class="glass-banner" style="${bannerBgStyle()};height:148px;align-items:center;justify-content:center">
              <div id="studioPill" class="glass-banner-pill" style="height:56px;padding:0 26px;border-radius:20px;font-size:14px">
                Notchly Liquid Glass · al1h3n/liquid-rust
              </div>
            </div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Starting presets</div>
              <div class="row-desc">Apply a calibrated glass optical preset, then fine-tune any slider live.</div>
            </div>
            <div class="row-control">
              <button class="btn" data-gpreset="frosted" type="button">Apple Frosted</button>
              <button class="btn" data-gpreset="clear" type="button">Apple Clear</button>
              <button class="btn" data-gpreset="crystal" type="button">Crystal</button>
              <button class="btn" data-gpreset="smoked" type="button">Smoked</button>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Material</div>
        <div class="card">
          <div class="row"><div class="row-info"><div class="row-label">Refraction</div><div class="row-desc">Snell lens bend at the curved glass edge.</div></div><div class="row-control">${sliderHtml("gRef", 0, 1.2, 0.02, g.refraction, (v) => v.toFixed(2))}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Optical depth</div><div class="row-desc">Apparent thickness of the glass lens.</div></div><div class="row-control">${sliderHtml("gDepth", 4, 44, 1, g.depth, (v) => `${Math.round(v)} pt`)}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Frost / Blur</div><div class="row-desc">Background blur softness behind the glass.</div></div><div class="row-control">${sliderHtml("gFrost", 0, 28, 0.5, g.frost, (v) => v.toFixed(1))}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Chromatic dispersion</div><div class="row-desc">RGB spectral split along curved rims.</div></div><div class="row-control">${sliderHtml("gDisp", 0, 1, 0.02, g.dispersion, (v) => v.toFixed(2))}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Tint & album wash</div></div><div class="row-control">${sliderHtml("gTint", 0, 0.45, 0.01, g.tint_strength, (v) => `${Math.round(v * 100)}%`)}</div></div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Light & depth</div>
        <div class="card">
          <div class="row"><div class="row-info"><div class="row-label">Specular highlight</div></div><div class="row-control">${sliderHtml("gSpec", 0, 1, 0.02, g.specular, (v) => `${Math.round(v * 100)}%`)}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Edge rim glow</div></div><div class="row-control">${sliderHtml("gRim", 0, 0.8, 0.02, g.rim, (v) => `${Math.round(v * 100)}%`)}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Hairline border</div></div><div class="row-control">${sliderHtml("gHair", 0, 0.6, 0.02, g.hairline, (v) => `${Math.round(v * 100)}%`)}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Shadow opacity</div></div><div class="row-control">${sliderHtml("gShadow", 0, 0.5, 0.01, g.shadow_opacity, (v) => `${Math.round(v * 100)}%`)}</div></div>
        </div>
      </section>
    `;

    updatePill();
    const wire = (id, key, fmt) =>
      bindSlider(id, fmt, (v) => {
        g.use_custom = true;
        g[key] = v;
        updatePill();
        pushConfigLive(false);
      });
    wire("gRef", "refraction", (v) => v.toFixed(2));
    wire("gDepth", "depth", (v) => `${Math.round(v)} pt`);
    wire("gFrost", "frost", (v) => v.toFixed(1));
    wire("gDisp", "dispersion", (v) => v.toFixed(2));
    wire("gTint", "tint_strength", (v) => `${Math.round(v * 100)}%`);
    wire("gSpec", "specular", (v) => `${Math.round(v * 100)}%`);
    wire("gRim", "rim", (v) => `${Math.round(v * 100)}%`);
    wire("gHair", "hairline", (v) => `${Math.round(v * 100)}%`);
    wire("gShadow", "shadow_opacity", (v) => `${Math.round(v * 100)}%`);

    host.querySelectorAll("[data-gpreset]").forEach((btn) => {
      btn.onclick = () => {
        const p = btn.dataset.gpreset;
        if (p === "frosted") {
          c.preset = "frosted";
          Object.assign(g, { use_custom: false, refraction: 0.78, depth: 22, frost: 11, dispersion: 0.28, specular: 0.48, rim: 0.24, hairline: 0.18, tint_strength: 0.18, shadow_opacity: 0.24 });
        } else if (p === "clear") {
          c.preset = "clear";
          Object.assign(g, { use_custom: false, refraction: 0.86, depth: 26, frost: 3.5, dispersion: 0.36, specular: 0.56, rim: 0.28, hairline: 0.20, tint_strength: 0.14, shadow_opacity: 0.24 });
        } else if (p === "crystal") {
          c.preset = "clear";
          Object.assign(g, { use_custom: true, refraction: 1.05, depth: 32, frost: 1.5, dispersion: 0.72, specular: 0.76, rim: 0.42, hairline: 0.30, tint_strength: 0.10, shadow_opacity: 0.22 });
        } else if (p === "smoked") {
          c.preset = "frosted";
          Object.assign(g, { use_custom: true, refraction: 0.58, depth: 18, frost: 18, dispersion: 0.12, specular: 0.28, rim: 0.16, hairline: 0.16, tint_strength: 0.32, shadow_opacity: 0.34 });
        }
        pushConfigLive(true);
        renderPage();
      };
    });
  }

  function renderIsland(host) {
    const c = state.config;
    const isNotch = c.shape === "notch";
    const shapeCls = isNotch ? "mini-notch" : "mini-capsule";

    host.innerHTML = `
      <section class="section">
        <div class="section-title">Placement & shape</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Show the Dynamic Island</div>
              <div class="row-desc">Enable or disable the floating overlay on your desktop.</div>
            </div>
            <div class="row-control">
              <button id="islExpandNow" class="btn" type="button">Expand now</button>
              ${toggleHtml("islEnabled", c.island_enabled)}
            </div>
          </div>

          <div class="pos-grid">
            <button class="visual-card ${c.position === "top_left" ? "active" : ""}" data-pos="top_left" type="button">
              <div class="mini-screen"><div class="${shapeCls} left"></div></div>
              <div class="row-label">Top Left Corner</div>
            </button>
            <button class="visual-card ${c.position === "top_center" || !c.position ? "active" : ""}" data-pos="top_center" type="button">
              <div class="mini-screen"><div class="${shapeCls} center"></div></div>
              <div class="row-label">Top Center</div>
            </button>
            <button class="visual-card ${c.position === "top_right" ? "active" : ""}" data-pos="top_right" type="button">
              <div class="mini-screen"><div class="${shapeCls} right"></div></div>
              <div class="row-label">Top Right Corner</div>
            </button>
          </div>

          <div class="shape-grid" style="border-top:1px solid var(--stroke)">
            <button class="visual-card ${!isNotch ? "active" : ""}" data-shape="capsule" type="button">
              <div class="mini-screen"><div class="mini-capsule ${c.position === "top_left" ? "left" : c.position === "top_right" ? "right" : "center"}"></div></div>
              <div>
                <div class="row-label">Capsule (Pill)</div>
                <div class="row-desc">Floating superellipse pill — works cleanly at center or either top corner.</div>
              </div>
            </button>
            <button class="visual-card ${isNotch ? "active" : ""}" data-shape="notch" type="button">
              <div class="mini-screen"><div class="mini-notch ${c.position === "top_left" ? "left" : c.position === "top_right" ? "right" : "center"}"></div></div>
              <div>
                <div class="row-label">MacBook Notch</div>
                <div class="row-desc">Flush top bezel with concave flared ears adapted for Center, Left, or Right corner.</div>
              </div>
            </button>
          </div>

          <div class="row">
            <div class="row-info">
              <div class="row-label">Collapsed width</div>
              <div class="row-desc">Adjust the width of the collapsed pill or MacBook Notch.</div>
            </div>
            <div class="row-control">
              ${sliderHtml("islWidth", 0.85, 1.35, 0.02, c.pill_width_scale || 1.0, (v) => `${Math.round(v * 100)}%`)}
              <button id="islResetPos" class="btn" type="button">Reset</button>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Behaviour</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Auto-hide Dynamic Island</div>
              <div class="row-desc">Hides completely out of view when idle; touch the top screen edge to bring it back.</div>
            </div>
            <div class="row-control">${toggleHtml("islAutoHide", c.auto_hide)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Hide during fullscreen apps and games</div>
              <div class="row-desc">Automatically hides the island and pauses Live Glass during fullscreen video or games.</div>
            </div>
            <div class="row-control">${toggleHtml("islFullscreen", c.fullscreen_auto_hide)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Expand on hover</div>
              <div class="row-desc">Opens automatically when you move your pointer over the collapsed pill.</div>
            </div>
            <div class="row-control">${toggleHtml("islExpandHover", c.expand_on_hover)}</div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Collapsed capsule</div>
        <div class="section-desc">Choose what appears inside the compact idle pill.</div>
        <div class="card">
          <div class="row"><div class="row-info"><div class="row-label">Time</div></div><div class="row-control">${toggleHtml("capTime", c.show_time)}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Date</div></div><div class="row-control">${toggleHtml("capDate", c.show_date)}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Now playing</div></div><div class="row-control">${toggleHtml("capMedia", c.show_media)}</div></div>
          <div class="row"><div class="row-info"><div class="row-label">Active Focus timer</div></div><div class="row-control">${toggleHtml("capTimer", c.show_timer)}</div></div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Live activities & Side Bubbles</div>
        <div class="section-desc">Hardware & desktop alerts split out smoothly via al1h3n/liquid-rust.</div>
        <div class="card">
          <div class="row">
            <div class="row-info"><div class="row-label">Volume & brightness meter</div><div class="row-desc">Shows a compact glass HUD when scrolling on the pill.</div></div>
            <div class="row-control"><button class="btn" data-preview="volume" type="button">Preview</button>${toggleHtml("actVol", c.bubble_volume_hud)}</div>
          </div>
          <div class="row">
            <div class="row-info"><div class="row-label">Charging and battery</div><div class="row-desc">Shows a brief toast on plug/unplug and low battery warning.</div></div>
            <div class="row-control"><button class="btn" data-preview="battery" type="button">Preview</button>${toggleHtml("actBat", c.bubble_battery)}</div>
          </div>
          <div class="row">
            <div class="row-info"><div class="row-label">Caps Lock & Num Lock</div><div class="row-desc">Liquid side bubble whenever Caps Lock or Num Lock switches.</div></div>
            <div class="row-control"><button class="btn" data-preview="caps" type="button">Preview</button>${toggleHtml("actLock", c.bubble_lock_keys)}</div>
          </div>
          <div class="row">
            <div class="row-info"><div class="row-label">Privacy Dots (Microphone & Camera)</div><div class="row-desc">Reads Windows ConsentStore status only (zero recording).</div></div>
            <div class="row-control"><button class="btn" data-preview="mic" type="button">Mic</button><button class="btn" data-preview="cam" type="button">Cam</button>${toggleHtml("actPriv", c.bubble_privacy_dots)}</div>
          </div>
          <div class="row">
            <div class="row-info"><div class="row-label">Download activity</div><div class="row-desc">Watches your Downloads folder locally for completed files.</div></div>
            <div class="row-control"><button class="btn" data-preview="download" type="button">Preview</button>${toggleHtml("actDl", c.bubble_downloads)}</div>
          </div>
          <div class="row">
            <div class="row-info"><div class="row-label">Copied notification</div></div>
            <div class="row-control"><button class="btn" data-preview="copied" type="button">Preview</button>${toggleHtml("actCopy", c.bubble_copied)}</div>
          </div>
          <div class="row">
            <div class="row-info"><div class="row-label">Calendar event reminders</div><div class="row-desc">${(c.calendar_events || []).length} local event(s) stored from .ics files.</div></div>
            <div class="row-control"><button class="btn" data-preview="reminder" type="button">Preview</button>${toggleHtml("actRem", c.bubble_reminders)}</div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Expanded panels</div>
        <div class="card">
          <div class="tab-grid">
            ${TAB_NAMES.map(
              (name, i) => `
              <div class="tab-item">
                <span class="row-label">${name}</span>
                <div class="row-control">
                  <button class="btn" data-opentab="${i}" type="button">Open</button>
                  ${toggleHtml(`tabSw_${i}`, c.enabled_tabs ? c.enabled_tabs[i] !== false : true)}
                </div>
              </div>`
            ).join("")}
          </div>
          <div class="row adv-only">
            <div class="row-info">
              <div class="row-label">Imported calendar events</div>
              <div class="row-desc">Drop any .ics file onto the Dynamic Island to import locally. Currently ${(c.calendar_events || []).length} event(s).</div>
            </div>
            <div class="row-control">
              <button id="islClearCal" class="btn btn-danger" type="button">Remove imported</button>
            </div>
          </div>
        </div>
      </section>
    `;

    document.getElementById("islExpandNow").onclick = () => runAction("expand_tab", 2);
    bindToggle("islEnabled", (v) => { c.island_enabled = v; pushConfigLive(true); });
    host.querySelectorAll("[data-pos]").forEach((btn) => {
      btn.onclick = () => { c.position = btn.dataset.pos; pushConfigLive(true); renderPage(); };
    });
    host.querySelectorAll("[data-shape]").forEach((btn) => {
      btn.onclick = () => { c.shape = btn.dataset.shape; pushConfigLive(true); renderPage(); };
    });
    bindSlider("islWidth", (v) => `${Math.round(v * 100)}%`, (v) => { c.pill_width_scale = v; pushConfigLive(false); });
    document.getElementById("islResetPos").onclick = () => runAction("reset_position", undefined, true);
    bindToggle("islAutoHide", (v) => { c.auto_hide = v; pushConfigLive(true); });
    bindToggle("islFullscreen", (v) => { c.fullscreen_auto_hide = v; pushConfigLive(true); });
    bindToggle("islExpandHover", (v) => { c.expand_on_hover = v; pushConfigLive(true); });
    bindToggle("capTime", (v) => { c.show_time = v; pushConfigLive(true); });
    bindToggle("capDate", (v) => { c.show_date = v; pushConfigLive(true); });
    bindToggle("capMedia", (v) => { c.show_media = v; pushConfigLive(true); });
    bindToggle("capTimer", (v) => { c.show_timer = v; pushConfigLive(true); });
    bindToggle("actVol", (v) => { c.bubble_volume_hud = v; pushConfigLive(true); });
    bindToggle("actBat", (v) => { c.bubble_battery = v; pushConfigLive(true); });
    bindToggle("actLock", (v) => { c.bubble_lock_keys = v; pushConfigLive(true); });
    bindToggle("actPriv", (v) => { c.bubble_privacy_dots = v; pushConfigLive(true); });
    bindToggle("actDl", (v) => { c.bubble_downloads = v; pushConfigLive(true); });
    bindToggle("actCopy", (v) => { c.bubble_copied = v; pushConfigLive(true); });
    bindToggle("actRem", (v) => { c.bubble_reminders = v; pushConfigLive(true); });
    host.querySelectorAll("[data-preview]").forEach((btn) => {
      btn.onclick = () => runAction("preview_bubble", btn.dataset.preview);
    });
    host.querySelectorAll("[data-opentab]").forEach((btn) => {
      btn.onclick = () => runAction("expand_tab", Number(btn.dataset.opentab));
    });
    TAB_NAMES.forEach((_, i) => {
      bindToggle(`tabSw_${i}`, (v) => {
        if (!Array.isArray(c.enabled_tabs) || c.enabled_tabs.length !== 8) {
          c.enabled_tabs = [true, true, true, true, true, true, true, true];
        }
        c.enabled_tabs[i] = v;
        if (!c.enabled_tabs.some(Boolean)) {
          c.enabled_tabs[i] = true;
          showToast("Keep at least one tab enabled");
          renderPage();
          return;
        }
        pushConfigLive(true);
      });
    });
    const clearCal = document.getElementById("islClearCal");
    if (clearCal) clearCal.onclick = () => runAction("clear_calendar_events", undefined, true);
  }

  function renderGeneral(host) {
    const c = state.config;
    const d = state.diagnostics || {};
    host.innerHTML = `
      <section class="section">
        <div class="section-title">Dynamic Island visibility</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Show Dynamic Island</div>
              <div class="row-desc">Turn the Dynamic Island on or off without quitting Notchly.</div>
            </div>
            <div class="row-control">${toggleHtml("genIsland", c.island_enabled)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Auto-hide Dynamic Island</div>
              <div class="row-desc">Off by default. When on, hides completely until your cursor touches the top screen edge.</div>
            </div>
            <div class="row-control">${toggleHtml("genAutoHide", c.auto_hide)}</div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Settings mode & language</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Settings mode</div>
              <div class="row-desc">Simple shows everyday controls. Advanced reveals extra options across pages.</div>
            </div>
            <div class="row-control">
              <div id="genModeSeg" class="segmented">
                <button class="seg-btn ${!c.advanced_settings ? "active" : ""}" data-val="simple" type="button">Simple</button>
                <button class="seg-btn ${c.advanced_settings ? "active" : ""}" data-val="advanced" type="button">Advanced</button>
              </div>
            </div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Language / Bahasa</div>
              <div class="row-desc">Applies live to both the native Rust Notch and this Settings window.</div>
            </div>
            <div class="row-control">
              <div id="genLocSeg" class="segmented">
                <button class="seg-btn ${c.locale === "en" ? "active" : ""}" data-val="en" type="button">English</button>
                <button class="seg-btn ${c.locale === "id" ? "active" : ""}" data-val="id" type="button">Indonesia</button>
                <button class="seg-btn ${c.locale === "zh-CN" ? "active" : ""}" data-val="zh-CN" type="button">中文</button>
                <button class="seg-btn ${c.locale === "ja" ? "active" : ""}" data-val="ja" type="button">日本語</button>
              </div>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">General</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Start with Windows</div>
              <div class="row-desc">Adds Notchly to your per-user sign-in apps (HKCU Run, no admin rights required).</div>
            </div>
            <div class="row-control">${toggleHtml("genStartup", !!c.startup_with_windows)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">24-hour clock</div>
              <div class="row-desc">Use 16:45 instead of 4:45 PM in the capsule and Calendar tab.</div>
            </div>
            <div class="row-control">${toggleHtml("gen24h", c.use_24h_clock !== false)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Pause & hide during fullscreen apps</div>
              <div class="row-desc">Stops Live Glass WGC and hides the Notch while fullscreen games or videos run.</div>
            </div>
            <div class="row-control">${toggleHtml("genFs", c.fullscreen_auto_hide)}</div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Privacy & data</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Allow optional online features (Network Gate)</div>
              <div class="row-desc">Off by default. Zero telemetry, zero analytics, and zero background sockets.</div>
            </div>
            <div class="row-control">${toggleHtml("genNet", !!c.network_allowed)}</div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Local configuration file</div>
              <div class="row-desc mono">${d.config_path || "%LOCALAPPDATA%\\Notchly\\config.json"}</div>
            </div>
            <div class="row-control">
              <button id="genOpenDir" class="btn" type="button">Open Folder</button>
              <button id="genCopyJson" class="btn" type="button">Copy JSON</button>
            </div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Reset settings to defaults</div>
              <div class="row-desc">Restores default Apple Blue accent, Top Center Capsule, and Liquid Frosted glass.</div>
            </div>
            <div class="row-control">
              <button id="genReset" class="btn btn-danger" type="button">Reset Defaults</button>
            </div>
          </div>
        </div>
      </section>
    `;

    bindToggle("genIsland", (v) => { c.island_enabled = v; pushConfigLive(true); });
    bindToggle("genAutoHide", (v) => { c.auto_hide = v; pushConfigLive(true); });
    bindSegmented("genModeSeg", (v) => { c.advanced_settings = v === "advanced"; pushConfigLive(true); });
    bindSegmented("genLocSeg", (v) => { c.locale = v; pushConfigLive(true); renderNav(); renderPage(); });
    bindToggle("genStartup", (v) => { c.startup_with_windows = v; runAction("set_startup", v); pushConfigLive(true); });
    bindToggle("gen24h", (v) => { c.use_24h_clock = v; pushConfigLive(true); });
    bindToggle("genFs", (v) => { c.fullscreen_auto_hide = v; pushConfigLive(true); });
    bindToggle("genNet", (v) => { c.network_allowed = v; pushConfigLive(true); });
    document.getElementById("genOpenDir").onclick = () => runAction("open_config_folder");
    document.getElementById("genCopyJson").onclick = async () => {
      try {
        await navigator.clipboard.writeText(JSON.stringify(c, null, 2));
        showToast("Copied config.json to clipboard");
      } catch {
        showToast("Clipboard unavailable");
      }
    };
    document.getElementById("genReset").onclick = () => runAction("reset_defaults", undefined, true);
  }

  function renderAbout(host) {
    const d = state.diagnostics || {};
    host.innerHTML = `
      <section class="section">
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Notchly v${d.version || "0.0.1"}</div>
              <div class="row-desc">100% clean-room Rust + wgpu (DX12 DirectComposition) + al1h3n/liquid-rust + on-demand WebView2 Settings. Free & open-source (MIT / Apache-2.0).</div>
            </div>
            <div class="row-control"><span class="status-badge"><span class="status-dot"></span>Clean-Room</span></div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Resource use (live)</div>
        <div class="stat-grid">
          <div class="stat-box"><span class="stat-kicker">Daemon RAM</span><span class="stat-val">${(d.ram_mb || 0).toFixed(1)} MB</span><span class="stat-sub">Native Rust</span></div>
          <div class="stat-box"><span class="stat-kicker">System CPU</span><span class="stat-val">${(d.cpu_percent || 0).toFixed(1)}%</span><span class="stat-sub">0% idle loop</span></div>
          <div class="stat-box"><span class="stat-kicker">GPU</span><span class="stat-val" style="font-size:12.5px;line-height:1.3">${d.gpu_adapter || "iGPU"}</span><span class="stat-sub">LowPower iGPU</span></div>
          <div class="stat-box"><span class="stat-kicker">Frames</span><span class="stat-val">${d.frames_rendered || 0}</span><span class="stat-sub">${d.monitor_width || 0}×${d.monitor_height || 0}</span></div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">What Notchly stores</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Local configuration</div>
              <div class="row-desc mono">${d.config_path || "%LOCALAPPDATA%\\Notchly\\config.json"}</div>
            </div>
            <div class="row-control"><button id="aboutOpenDir" class="btn" type="button">Open Folder</button></div>
          </div>
          <div class="row">
            <div class="row-info">
              <div class="row-label">Settings WebView2 lifecycle</div>
              <div class="row-desc">Isolated child process — exits completely on close (0 MB background RAM).</div>
            </div>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-title">Network ledger</div>
        <div class="card">
          <div class="row">
            <div class="row-info">
              <div class="row-label">Outbound network calls this session</div>
              <div class="row-desc">Zero telemetry, zero analytics, zero crash uploads. IPC uses local Windows Named Pipe only.</div>
            </div>
            <div class="row-control"><span class="status-badge"><span class="status-dot"></span>${d.network_requests || 0} requests</span></div>
          </div>
        </div>
      </section>
    `;

    document.getElementById("aboutOpenDir").onclick = () => runAction("open_config_folder");
  }

  // ==================== Boot ====================
  document.getElementById("modeSimpleBtn").onclick = () => {
    if (!state.config) return;
    state.config.advanced_settings = false;
    pushConfigLive(true);
  };
  document.getElementById("modeAdvancedBtn").onclick = () => {
    if (!state.config) return;
    state.config.advanced_settings = true;
    pushConfigLive(true);
  };
  document.getElementById("navBackBtn").onclick = () => {
    if (state.historyIdx > 0) {
      state.historyIdx--;
      selectPage(state.history[state.historyIdx], null, false);
    }
  };
  document.getElementById("navFwdBtn").onclick = () => {
    if (state.historyIdx < state.history.length - 1) {
      state.historyIdx++;
      selectPage(state.history[state.historyIdx], null, false);
    }
  };

  wireSearch();
  renderNav();
  loadSnapshot(true);
})();
