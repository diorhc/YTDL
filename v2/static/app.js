// YTDL v2 page. No framework; Motion (window.Motion) only for movement, i18n.js for words.
"use strict";

(() => {
  const i18n = window.YTDLi18n;
  const t = i18n.t;
  const $ = (id) => document.getElementById(id);
  const els = {
    form: $("urlForm"),
    url: $("url"),
    paste: $("pasteBtn"),
    go: $("goBtn"),
    siteChip: $("siteChip"),
    siteName: $("siteName"),
    modeChip: $("modeChip"),
    signinChip: $("signinChip"),
    dockHint: $("dockHint"),
    sheet: $("sheet"),
    intake: $("intake"),
    queue: $("queue"),
    rows: $("rows"),
    rowTpl: $("rowTpl"),
    theme: $("themeToggle"),
    historyBtn: $("historyBtn"),
    historyCount: $("historyCount"),
    history: $("history"),
    historyList: $("historyList"),
    historyEmpty: $("historyEmpty"),
    clearHistory: $("clearHistory"),
    closeHistory: $("closeHistory"),
    settingsBtn: $("settingsBtn"),
    settings: $("settings"),
    settingsBody: $("settingsBody"),
    closeSettings: $("closeSettings"),
    toasts: $("toasts"),
  };

  const HISTORY_KEY = "downloadHistory";
  const OPTIONS_KEY = "downloadOptions";
  const AUDIO_FORMATS = [
    { value: "mp3", label: "MP3" },
    { value: "m4a", label: "M4A" },
    { value: "opus", label: "Opus" },
    { value: "flac", label: "FLAC" },
    { value: "wav", label: "WAV" },
  ];
  const DEFAULT_OPTIONS = {
    container: "mp4",
    codec: "compatible",
    audioBitrate: "192",
    subtitleMode: "embed",
    subtitleLangs: [],
    sponsorblock: "off",
    sponsorCategories: ["sponsor", "selfpromo", "interaction"],
    chapters: true,
    thumbnail: true,
    metadata: true,
    maxFps: 0,
    hdr: false,
    loudness: false,
    splitChapters: false,
    archive: false,
    cookiesBrowser: "",
    proxy: "",
    rateLimit: "",
  };
  const SPONSOR_CATEGORIES = ["sponsor", "selfpromo", "interaction", "intro", "outro", "preview", "filler", "music_offtopic"];
  const IS_MAC = /Mac|iPhone|iPad/.test(navigator.userAgent);
  const BROWSERS = ["firefox", "chrome", "edge", "brave", "opera", "vivaldi", "chromium", ...(IS_MAC ? ["safari"] : [])];
  const RATE_LIMITS = [
    ["500K", "500 KB/s"],
    ["1M", "1 MB/s"],
    ["2M", "2 MB/s"],
    ["5M", "5 MB/s"],
    ["10M", "10 MB/s"],
  ];
  const QUALITIES = ["4k", "1440p", "1080p", "720p", "480p", "360p", "240p", "144p"];
  const PLAYLIST_QUALITIES = ["1080p", "720p", "480p", "360p"];
  const TERMINAL = new Set(["completed", "error", "cancelled", "skipped"]);
  // Hosts → the name the dock shows; anything else shows its own host name
  const SITES = [
    [["youtube.com", "youtu.be", "youtube-nocookie.com"], "YouTube"],
    [["music.youtube.com"], "YouTube Music"],
    [["vk.com", "vkvideo.ru", "vk.ru"], "VK Video"],
    [["rutube.ru"], "Rutube"],
    [["dzen.ru", "zen.yandex.ru"], "Dzen"],
    [["music.yandex.ru", "music.yandex.com"], "Yandex Music"],
    [["ok.ru"], "OK"],
    [["tiktok.com"], "TikTok"],
    [["instagram.com"], "Instagram"],
    [["x.com", "twitter.com"], "X"],
    [["vimeo.com"], "Vimeo"],
    [["twitch.tv"], "Twitch"],
    [["soundcloud.com"], "SoundCloud"],
    [["reddit.com"], "Reddit"],
    [["facebook.com", "fb.watch"], "Facebook"],
  ];
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const spring = { type: "spring", bounce: 0, duration: 0.5 };

  /** What the server said about this computer (GET /api/health). */
  const host = { local: false, impersonate: true, ffmpeg: true };

  /** Runs a Motion animation, or nothing when Motion is missing or motion is reduced. */
  function animate(target, keyframes, options) {
    const M = window.Motion;
    if (!M || reduceMotion.matches || !target) return Promise.resolve();
    return M.animate(target, keyframes, options).finished || Promise.resolve();
  }

  // ---------------------------------------------------------------- helpers

  /** Builds an element: h("p", {class: "x"}, "text", child). Text is never parsed as HTML. */
  function h(tag, attrs, ...children) {
    const el = document.createElement(tag);
    for (const [key, value] of Object.entries(attrs || {})) {
      if (value === false || value == null) continue;
      if (key === "class") el.className = value;
      else if (key === "dataset") Object.assign(el.dataset, value);
      else if (key.startsWith("on")) el.addEventListener(key.slice(2), value);
      else el.setAttribute(key, value === true ? "" : value);
    }
    for (const child of children.flat()) {
      if (child == null || child === false) continue;
      el.append(child instanceof Node ? child : String(child));
    }
    return el;
  }

  const SVG_NS = "http://www.w3.org/2000/svg";
  const ICONS = {
    x: ["M6 6l12 12M18 6 6 18"],
    retry: ["M20 12a8 8 0 1 1-2.4-5.7", "M20 4v4.5h-4.5"],
    music: ["M9 18V5l11-2v13", "M9 18a3 3 0 1 1-3-3 3 3 0 0 1 3 3Z", "M20 16a3 3 0 1 1-3-3 3 3 0 0 1 3 3Z"],
  };

  function icon(name) {
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("class", "i");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    for (const d of ICONS[name]) {
      const path = document.createElementNS(SVG_NS, "path");
      path.setAttribute("d", d);
      svg.append(path);
    }
    return svg;
  }

  function normalizeUrl(value) {
    const trimmed = (value || "").trim();
    if (!trimmed) return "";
    return /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
  }

  function isValidUrl(value) {
    try {
      const u = new URL(value);
      return (u.protocol === "http:" || u.protocol === "https:") && u.hostname.includes(".");
    } catch {
      return false;
    }
  }

  function siteName(value) {
    try {
      const hostName = new URL(value).hostname.toLowerCase().replace(/^www\.|^m\./, "");
      let best = "";
      let name = "";
      for (const [domains, label] of SITES) {
        for (const d of domains) {
          if ((hostName === d || hostName.endsWith(`.${d}`)) && d.length > best.length) {
            best = d;
            name = label;
          }
        }
      }
      return name || hostName;
    } catch {
      return "";
    }
  }

  /** Only this server's thumbnail proxy or plain https images are shown. */
  function safeImageSrc(value) {
    if (typeof value !== "string" || !value) return "";
    if (/^\/api\/thumbnail\/[0-9a-f]+$/i.test(value)) return value;
    try {
      return new URL(value).protocol === "https:" ? value : "";
    } catch {
      return "";
    }
  }

  function image(src, alt = "") {
    const safe = safeImageSrc(src);
    if (!safe) return null;
    const img = h("img", { src: safe, alt, loading: "lazy", decoding: "async", referrerpolicy: "no-referrer" });
    img.addEventListener("error", () => img.remove(), { once: true });
    return img;
  }

  function formatClock(total) {
    const s = Math.max(0, Math.round(total || 0));
    const hh = Math.floor(s / 3600);
    const mm = Math.floor((s % 3600) / 60);
    const ss = String(s % 60).padStart(2, "0");
    return hh ? `${hh}:${String(mm).padStart(2, "0")}:${ss}` : `${mm}:${ss}`;
  }

  /** "1:02:03", "2:03" or "45" → seconds; NaN when unreadable. */
  function parseClock(text) {
    const parts = String(text).trim().split(":");
    if (!parts.length || parts.length > 3 || parts.some((p) => !/^\d+(\.\d+)?$/.test(p))) return NaN;
    return parts.reduce((acc, p) => acc * 60 + Number(p), 0);
  }

  function formatBytes(bytes) {
    if (!Number.isFinite(bytes) || bytes <= 0) return "";
    const units = ["B", "KB", "MB", "GB"];
    let i = 0;
    let n = bytes;
    while (n >= 1024 && i < units.length - 1) {
      n /= 1024;
      i += 1;
    }
    const digits = n >= 100 || i === 0 ? 0 : 1;
    return `${new Intl.NumberFormat(i18n.code, { maximumFractionDigits: digits, minimumFractionDigits: digits }).format(n)} ${units[i]}`;
  }

  function formatViews(n) {
    if (!Number.isFinite(n) || n <= 0) return "";
    const short = new Intl.NumberFormat(i18n.code, { notation: "compact" }).format(n);
    return t("sheet.views", { count: n, n: short });
  }

  const browserName = (b) => b[0].toUpperCase() + b.slice(1);

  async function postJson(url, body) {
    const response = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    let data = {};
    try {
      data = await response.json();
    } catch {
      /* empty or non-JSON body */
    }
    return { ok: response.ok && !data.error, data, status: response.status };
  }

  // ---------------------------------------------------------------- toasts

  function toast(message, type = "info", ms = 4000) {
    const el = h("div", { class: `toast ${type}` }, h("span", { class: "dot" }), message);
    els.toasts.append(el);
    while (els.toasts.children.length > 3) els.toasts.firstElementChild.remove();
    animate(el, { opacity: [0, 1], y: [12, 0], scale: [0.98, 1] }, spring);
    setTimeout(async () => {
      await animate(el, { opacity: 0, y: 8 }, { duration: 0.2 });
      el.remove();
    }, ms);
  }

  // ---------------------------------------------------------------- options

  function loadOptions() {
    try {
      const saved = JSON.parse(localStorage.getItem(OPTIONS_KEY) || "{}");
      return { ...DEFAULT_OPTIONS, ...(saved && typeof saved === "object" ? saved : {}) };
    } catch {
      return { ...DEFAULT_OPTIONS };
    }
  }

  function saveOptions(options) {
    try {
      localStorage.setItem(OPTIONS_KEY, JSON.stringify(options));
    } catch {
      /* private mode: choices just aren't remembered */
    }
    paintDock();
  }

  // ---------------------------------------------------------------- theme

  function applyTheme(theme) {
    document.documentElement.dataset.theme = theme;
    els.theme.setAttribute("aria-label", theme === "dark" ? t("bar.themeLight") : t("bar.themeDark"));
    els.theme.title = els.theme.getAttribute("aria-label");
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.content = theme === "dark" ? "#131211" : "#f3f0ea";
  }

  els.theme.addEventListener("click", () => {
    const next = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
    applyTheme(next);
    try {
      localStorage.setItem("theme", next);
    } catch {
      /* storage blocked */
    }
  });

  // ---------------------------------------------------------------- dock

  /** The chips under the link: which site, what file, whose sign-in. */
  function paintDock() {
    const url = normalizeUrl(els.url.value);
    const name = isValidUrl(url) ? siteName(url) : "";
    els.siteChip.hidden = !name;
    els.siteName.textContent = name;
    const o = loadOptions();
    els.modeChip.textContent = t("dock.mode", { container: o.container.toUpperCase() });
    els.signinChip.hidden = !host.local;
    els.signinChip.textContent = o.cookiesBrowser ? t("dock.signin", { browser: browserName(o.cookiesBrowser) }) : t("dock.noSignin");
    els.signinChip.classList.toggle("on", Boolean(o.cookiesBrowser));
    els.dockHint.textContent = t("dock.pasteHint", { key: IS_MAC ? "⌘V" : "Ctrl+V" });
  }

  els.url.addEventListener("input", paintDock);
  els.signinChip.addEventListener("click", () => openSettings("signin"));

  // ---------------------------------------------------------------- intake

  let infoRequest = 0;
  /** What the sheet shows, so it can be drawn again in another language. */
  let shown = null;

  function setBusy(busy) {
    els.go.disabled = busy;
    els.go.classList.toggle("busy", busy);
    els.go.setAttribute("aria-label", busy ? t("intake.goBusy") : t("intake.go"));
  }

  /** Moves the intake from the middle to the top without a jump (FLIP). */
  function revealSheet(build) {
    const before = els.intake.getBoundingClientRect().top;
    const first = !document.body.classList.contains("has-sheet");
    build();
    els.sheet.hidden = false;
    document.body.classList.add("has-sheet");
    if (first) {
      const after = els.intake.getBoundingClientRect().top;
      animate(els.intake, { y: [before - after, 0] }, spring);
    }
    animate(els.sheet, { opacity: [0, 1], y: [16, 0], filter: ["blur(6px)", "blur(0px)"] }, { ...spring, delay: 0.05 });
    const M = window.Motion;
    const parts = els.sheet.querySelectorAll(".sheet-body > *");
    if (M && parts.length) {
      animate(parts, { opacity: [0, 1], y: [8, 0] }, { ...spring, delay: M.stagger(0.04, { startDelay: 0.12 }) });
    }
  }

  async function readLink() {
    const url = normalizeUrl(els.url.value);
    if (!url) {
      toast(t("toast.emptyLink"), "error");
      els.url.focus();
      return;
    }
    if (!isValidUrl(url)) {
      toast(t("toast.badLink"), "error");
      els.url.focus();
      return;
    }
    els.url.value = url;
    paintDock();
    const ticket = ++infoRequest;
    setBusy(true);
    try {
      const body = { url };
      const browser = loadOptions().cookiesBrowser;
      if (browser) body.cookies_browser = browser;
      const { ok, data } = await postJson("/api/video_info", body);
      if (ticket !== infoRequest) return;
      if (!ok && data.signin && data.local) {
        shown = { kind: "signin", data, url };
        revealSheet(() => renderSignin(data));
        return;
      }
      if (!ok) {
        toast(i18n.server(data.error) || t("toast.readFailed"), "error", 6000);
        return;
      }
      shown = { kind: "video", data, url };
      revealSheet(() => renderSheet(data, url));
    } catch {
      toast(t("toast.serverDown"), "error", 6000);
    } finally {
      if (ticket === infoRequest) setBusy(false);
    }
  }

  els.form.addEventListener("submit", (e) => {
    e.preventDefault();
    readLink();
  });

  els.url.addEventListener("paste", () => {
    // A pasted link is read right away
    setTimeout(() => {
      paintDock();
      if (isValidUrl(normalizeUrl(els.url.value))) readLink();
    }, 0);
  });

  els.paste.addEventListener("click", async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (!text.trim()) {
        toast(t("toast.clipboardEmpty"), "warning");
        return;
      }
      els.url.value = text.trim();
      readLink();
    } catch {
      // Clipboard access needs https or localhost
      els.url.focus();
      toast(t("toast.pasteManually"), "info");
    }
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "/" && document.activeElement !== els.url && !els.history.open && !els.settings.open) {
      e.preventDefault();
      els.url.focus();
      els.url.select();
    }
  });

  // ---------------------------------------------------------------- video sheet

  /** A track's language in the page's language; the site's own name when there is no better one. */
  function languageName(code, name) {
    const bare = String(code || "").replace(/-orig$/, "");
    try {
      const names = new Intl.DisplayNames([i18n.code], { type: "language" });
      const local = names.of(bare);
      if (local && local !== bare) return local;
    } catch {
      /* not a language code */
    }
    return String(name || code);
  }

  /** A row of radio buttons that looks like a segmented control. */
  function segmented(name, label, items, current, onChange) {
    return h(
      "div",
      { class: "seg", role: "radiogroup", "aria-label": label },
      items.map((item) =>
        h(
          "label",
          { class: "seg-opt", title: item.hint || false },
          h("input", {
            type: "radio",
            name,
            value: item.value,
            checked: item.value === current,
            onchange: () => onChange(item.value),
          }),
          h("span", {}, item.label),
        ),
      ),
    );
  }

  function setting(label, control, hint) {
    return h(
      "div",
      { class: "setting" },
      h("p", { class: "setting-label" }, label),
      h("div", { class: "setting-control" }, control, hint ? h("p", { class: "hint" }, hint) : null),
    );
  }

  /** On/off switch bound to a remembered option. */
  function optionToggle(opts, update, key, label) {
    return h(
      "label",
      { class: "toggle" },
      h("input", { type: "checkbox", checked: !!opts[key], onchange: (e) => update(key, e.target.checked) }),
      label,
    );
  }

  /** Checkbox chips; `chosen` is a Set that the chips keep current. */
  function chips(items, chosen, onChange) {
    return h(
      "div",
      { class: "chips" },
      items.map((item) =>
        h(
          "label",
          { class: "chip" },
          h("input", {
            type: "checkbox",
            checked: chosen.has(item.value),
            onchange: (e) => {
              if (e.target.checked) chosen.add(item.value);
              else chosen.delete(item.value);
              onChange();
            },
          }),
          h("span", {}, item.label, item.tag ? h("small", {}, item.tag) : null),
        ),
      ),
    );
  }

  /** "Link read → Choose quality → Saving": where this video is. */
  function buildSteps() {
    const items = ["read", "choose", "save"].map((key) => h("li", { class: "step", dataset: { step: key } }, t(`steps.${key}`)));
    const el = h("ol", { class: "steps", "aria-label": t("steps.label") }, items);
    const set = (current) => {
      const order = ["read", "choose", "save"];
      const at = order.indexOf(current);
      items.forEach((item, i) => {
        item.dataset.state = i < at ? "done" : i === at ? "current" : "next";
        if (i === at) item.setAttribute("aria-current", "step");
        else item.removeAttribute("aria-current");
      });
    };
    set("choose");
    return { el, set };
  }

  /** The cover, blurred and faint, behind the sheet. */
  function buildGlow(src) {
    const safe = safeImageSrc(src);
    if (!safe) return null;
    const glow = h("div", { class: "sheet-glow", "aria-hidden": "true" });
    glow.style.backgroundImage = `url("${safe.replace(/["\\]/g, "")}")`;
    return glow;
  }

  /**
   * The "Format and extras" panel, shared by a single video and a playlist.
   * Returns the element and `state`: choices that belong to this video only.
   */
  function buildMore(data, opts, update, { single, subtitleTracks, languages }) {
    const ffmpeg = data.ffmpeg !== false;
    const uid = `${Date.now()}${Math.random().toString(36).slice(2, 6)}`;
    const state = { subtitles: new Set(), extraAudio: new Set(), formatId: "", formatHasAudio: false };
    const rows = [];
    const section = (title) => rows.push(h("p", { class: "settings-head" }, title));

    if (single) {
      for (const tr of subtitleTracks) if (opts.subtitleLangs.includes(tr.code)) state.subtitles.add(tr.code);
    }

    if (ffmpeg) {
      section(t("more.video"));
      rows.push(
        setting(
          t("more.file"),
          segmented(`container-${uid}`, t("more.file"), [
            { value: "mp4", label: "MP4", hint: t("more.mp4Hint") },
            { value: "mkv", label: "MKV", hint: t("more.mkvHint") },
            { value: "webm", label: "WebM", hint: t("more.webmHint") },
          ], opts.container, (v) => update("container", v)),
        ),
        setting(
          t("more.codec"),
          segmented(`codec-${uid}`, t("more.codec"), [
            { value: "compatible", label: t("more.codecCompatible"), hint: t("more.codecCompatibleHint") },
            { value: "best", label: t("more.codecBest"), hint: t("more.codecBestHint") },
          ], opts.codec, (v) => update("codec", v)),
          t("more.codecHint"),
        ),
      );
      if (!single || data.high_fps) {
        rows.push(
          setting(
            t("more.frameRate"),
            segmented(`fps-${uid}`, t("more.frameRate"), [
              { value: "0", label: t("more.fpsHighest") },
              { value: "60", label: t("more.fpsUpTo", { n: 60 }) },
              { value: "30", label: t("more.fpsUpTo", { n: 30 }) },
            ], String(opts.maxFps || 0), (v) => update("maxFps", Number(v))),
          ),
        );
      }
      if (!single || data.has_hdr) {
        rows.push(setting("HDR", optionToggle(opts, update, "hdr", t("more.hdrToggle")), t("more.hdrHint")));
      }
      if (single && Array.isArray(data.formats) && data.formats.length) {
        const select = h(
          "select",
          { class: "select wide", "aria-label": t("more.exactFormat") },
          h("option", { value: "" }, t("more.exactAuto")),
          data.formats.map((f) => h("option", { value: String(f.id), dataset: { audio: f.audio ? "1" : "" } }, String(f.label))),
        );
        select.addEventListener("change", () => {
          state.formatId = select.value;
          state.formatHasAudio = Boolean(select.selectedOptions[0] && select.selectedOptions[0].dataset.audio);
        });
        rows.push(setting(t("more.exactFormat"), select, t("more.exactHint")));
      }
      if (single && languages.length > 1) {
        rows.push(
          setting(
            t("more.moreAudio"),
            chips(languages.map((l) => ({ value: String(l.code), label: languageName(String(l.code), l.name) })), state.extraAudio, () => {}),
            t("more.moreAudioHint"),
          ),
        );
      }

      section(t("more.audio"));
      rows.push(
        setting(
          t("more.bitrate"),
          segmented(`bitrate-${uid}`, t("more.bitrate"), [
            { value: "320", label: "320" },
            { value: "192", label: "192" },
            { value: "128", label: "128" },
          ], opts.audioBitrate, (v) => update("audioBitrate", v)),
          t("more.bitrateHint"),
        ),
        setting(t("more.loudness"), optionToggle(opts, update, "loudness", t("more.loudnessToggle")), t("more.loudnessHint")),
      );
    }

    if (single && subtitleTracks.length) {
      section(t("more.subtitles"));
      rows.push(
        setting(
          t("more.languages"),
          h(
            "div",
            { class: "stack" },
            chips(subtitleTracks.map((tr) => ({ value: tr.code, label: tr.name, tag: tr.auto ? t("more.auto") : "" })), state.subtitles, () => {
              const others = opts.subtitleLangs.filter((c) => !subtitleTracks.some((tr) => tr.code === c));
              update("subtitleLangs", [...others, ...state.subtitles]);
            }),
            ffmpeg
              ? segmented(`subs-${uid}`, t("more.subtitles"), [
                  { value: "embed", label: t("more.subsEmbed") },
                  { value: "file", label: t("more.subsFile") },
                  { value: "burn", label: t("more.subsBurn") },
                ], opts.subtitleMode, (v) => update("subtitleMode", v))
              : null,
          ),
          ffmpeg ? t("more.subsBurnHint") : t("more.subsNoFfmpeg"),
        ),
      );
    }

    if (ffmpeg && data.sponsorblock) {
      section("SponsorBlock");
      const categories = new Set(opts.sponsorCategories);
      rows.push(
        setting(
          t("more.segments"),
          h(
            "div",
            { class: "stack" },
            segmented(`sb-${uid}`, "SponsorBlock", [
              { value: "off", label: t("more.sbOff") },
              { value: "remove", label: t("more.sbRemove") },
              { value: "mark", label: t("more.sbMark") },
            ], opts.sponsorblock, (v) => update("sponsorblock", v)),
            chips(SPONSOR_CATEGORIES.map((value) => ({ value, label: t(`sponsor.${value}`) })), categories, () => update("sponsorCategories", [...categories])),
          ),
          t("more.sbHint"),
        ),
      );
    }

    if (ffmpeg) {
      section(t("more.fileSection"));
      const extras = [
        optionToggle(opts, update, "chapters", single && Number(data.chapters) > 0 ? t("more.chaptersCount", { count: Number(data.chapters) }) : t("more.chapters")),
        optionToggle(opts, update, "thumbnail", t("more.cover")),
        optionToggle(opts, update, "metadata", t("more.tags")),
      ];
      if (!single || Number(data.chapters) > 0) extras.push(optionToggle(opts, update, "splitChapters", t("more.splitChapters")));
      extras.push(optionToggle(opts, update, "archive", t("more.archive")));
      rows.push(setting(t("more.addKeep"), h("div", { class: "extras" }, extras)));
    }

    const summary = h("span", { class: "more-summary" });
    const paintSummary = () => {
      if (!ffmpeg) {
        summary.textContent = t("more.ffmpegMissingShort");
        return;
      }
      const bits = [opts.container.toUpperCase(), opts.codec === "best" || opts.hdr ? t("more.codecBest") : t("more.codecCompatible")];
      if (state.subtitles.size) bits.push(t("more.subsCount", { count: state.subtitles.size }));
      if (data.sponsorblock && opts.sponsorblock !== "off") bits.push(opts.sponsorblock === "remove" ? t("more.noSponsors") : t("more.sponsorsMarked"));
      if (opts.archive) bits.push(t("more.skipsRepeats"));
      summary.textContent = bits.join(" · ");
    };
    paintSummary();

    const el = h(
      "details",
      { class: "more" },
      h("summary", {}, h("span", { class: "more-title" }, t("more.title")), summary),
      h("div", { class: "settings" }, ffmpeg ? null : h("p", { class: "hint warn" }, t("more.ffmpegMissing")), rows),
    );
    el.addEventListener("toggle", () => {
      if (el.open) animate(el.querySelector(".settings"), { opacity: [0, 1], y: [-4, 0] }, spring);
    });
    el.addEventListener("change", paintSummary);
    return { el, state };
  }

  /** YouTube's bot check: offer this computer's browser sign-in, then read the link again. */
  function renderSignin(data) {
    const current = typeof data.cookies_browser === "string" ? data.cookies_browser : "";
    const pick = (browser) => {
      const opts = loadOptions();
      opts.cookiesBrowser = browser;
      saveOptions(opts);
      readLink();
    };
    els.sheet.replaceChildren(
      h(
        "div",
        { class: "sheet-body signin" },
        h(
          "div",
          { class: "signin-head" },
          h("span", { class: "signin-dot", "aria-hidden": "true" }),
          h(
            "div",
            {},
            h("h2", { class: "sheet-title" }, t("signin.title")),
            h("p", { class: "signin-text" }, current ? t("signin.failed", { browser: browserName(current) }) : t("signin.text")),
          ),
        ),
        h(
          "div",
          { class: "choices" },
          BROWSERS.map((b) =>
            h("button", { type: "button", class: b === current ? "choice picked" : "choice", "aria-pressed": String(b === current), onclick: () => pick(b) }, browserName(b)),
          ),
        ),
        h("p", { class: "hint" }, t("signin.hint")),
      ),
    );
  }

  function renderSheet(data, url) {
    if (data.playlist) {
      renderPlaylist(data, url);
      return;
    }
    const title = String(data.title || t("sheet.untitled"));
    const duration = Number(data.duration_seconds) || 0;
    const ffmpeg = data.ffmpeg !== false;
    const qualities = (Array.isArray(data.available_qualities) ? data.available_qualities : []).filter((q) =>
      QUALITIES.includes(q),
    );
    const languages = Array.isArray(data.available_audio_languages) ? data.available_audio_languages : [];
    const tracks = (list, auto) =>
      (Array.isArray(list) ? list : [])
        .filter((tr) => tr && typeof tr.code === "string")
        .map((tr) => ({ code: tr.code, name: languageName(tr.code, tr.name), auto }));
    const subtitleTracks = [...tracks(data.subtitles, false), ...tracks(data.auto_subtitles, true)];
    const facts = [
      data.is_live ? t("sheet.live") : "",
      data.uploader && data.uploader !== "Unknown" ? data.uploader : "",
      duration > 0 ? formatClock(duration) : "",
      formatViews(Number(data.view_count)),
    ].filter(Boolean);

    const video = {
      url,
      title,
      thumb: safeImageSrc(data.thumbnail),
      thumbSource: safeImageSrc(data.thumbnail_source),
    };
    const opts = loadOptions();
    const update = (key, value) => {
      opts[key] = value;
      saveOptions(opts);
    };

    // Audio track
    let languageSelect = null;
    if (languages.length > 1) {
      languageSelect = h(
        "select",
        { class: "select", "aria-label": t("sheet.audioTrack") },
        h("option", { value: "" }, t("sheet.originalAudio")),
        languages.map((l) => h("option", { value: String(l.code) }, `${languageName(String(l.code), l.name)} (${l.code})`)),
      );
    }

    // Trim (cutting needs FFmpeg); a live stream can be recorded from its start instead
    let trim = null;
    if (duration > 1 && ffmpeg && !data.is_live) trim = buildTrim(duration);
    let fromStart = null;
    if (data.is_live) {
      const input = h("input", { type: "checkbox", checked: true });
      fromStart = { input, el: h("label", { class: "toggle" }, input, t("sheet.fromStart")) };
    }

    const options = [];
    if (languageSelect) options.push(languageSelect);
    if (trim) options.push(trim.toggle, trim.panel);
    if (fromStart) options.push(fromStart.el);

    const more = buildMore(data, opts, update, { single: true, subtitleTracks, languages });
    const steps = buildSteps();

    const start = (quality, audioFormat) => {
      const tr = trim ? trim.value() : null;
      if (tr === false) {
        toast(t("toast.fixTrim"), "error");
        return;
      }
      const audioLanguage = languageSelect && languageSelect.value ? languageSelect.value : null;
      steps.set("save");
      startDownload({
        ...video,
        quality,
        audioOnly: Boolean(audioFormat),
        audioFormat: audioFormat || null,
        audioLanguage,
        extraAudio: audioFormat ? [] : [...more.state.extraAudio].filter((c) => c !== audioLanguage),
        formatId: audioFormat ? "" : more.state.formatId,
        formatHasAudio: more.state.formatHasAudio,
        trim: tr,
        liveFromStart: fromStart ? fromStart.input.checked : false,
        subtitles: audioFormat ? [] : subtitleTracks.filter((x) => more.state.subtitles.has(x.code)),
        options: { ...opts },
        ffmpeg,
        sponsorblock: Boolean(data.sponsorblock),
        chapters: Number(data.chapters) || 0,
      });
    };

    // Every quality is an equal choice: the accent belongs to the dock's Next button
    const videoButtons = qualities.map((q) => h("button", { type: "button", class: "choice", onclick: () => start(q, null) }, q));
    if (!videoButtons.length) {
      videoButtons.push(h("button", { type: "button", class: "choice", onclick: () => start("best", null) }, data.is_live ? t("sheet.record") : t("sheet.best")));
    }
    const audioButtons = ffmpeg
      ? AUDIO_FORMATS.map((f, i) =>
          h("button", { type: "button", class: "choice audio", onclick: () => start("best", f.value) }, i === 0 ? icon("music") : null, f.label),
        )
      : [h("button", { type: "button", class: "choice audio", onclick: () => start("best", "mp3") }, icon("music"), t("sheet.audio"))];

    els.sheet.replaceChildren(
      ...[buildGlow(video.thumb)].filter(Boolean),
      steps.el,
      h("div", { class: "sheet-thumb" }, image(video.thumb, "")),
      h(
        "div",
        { class: "sheet-body" },
        h("div", {}, h("h2", { class: "sheet-title" }, title), facts.length ? h("p", { class: "facts" }, facts.map((f) => h("span", {}, f))) : null),
        h("div", { class: "group" }, h("p", { class: "group-label" }, t("sheet.videoGroup")), h("div", { class: "choices" }, videoButtons)),
        h("div", { class: "group" }, h("p", { class: "group-label" }, t("sheet.audioGroup")), h("div", { class: "choices" }, audioButtons)),
        options.length ? h("div", { class: "options" }, options) : null,
      ),
      more.el,
    );
  }

  function renderPlaylist(data, url) {
    const entries = (Array.isArray(data.entries) ? data.entries : []).filter((e) => e && isValidUrl(e.url));
    const ffmpeg = data.ffmpeg !== false;
    const opts = loadOptions();
    const update = (key, value) => {
      opts[key] = value;
      saveOptions(opts);
    };
    const chosen = new Set(entries.map((_, i) => i));
    const count = h("span", { class: "pl-count" });
    const all = h("input", { type: "checkbox", checked: true, "aria-label": t("playlist.chooseAll") });

    const boxes = entries.map((entry, i) => {
      const box = h("input", {
        type: "checkbox",
        checked: true,
        onchange: (e) => {
          if (e.target.checked) chosen.add(i);
          else chosen.delete(i);
          paint();
        },
      });
      return { box, row: h("label", { class: "pl-item" }, box, h("span", { class: "pl-num" }, String(i + 1)), h("span", { class: "pl-title" }, String(entry.title)), h("span", { class: "pl-time" }, entry.duration_seconds ? formatClock(entry.duration_seconds) : "")) };
    });
    let buttons = [];
    const paint = () => {
      count.textContent = t("playlist.chosen", { n: chosen.size, total: entries.length, count: entries.length });
      all.checked = chosen.size === entries.length;
      all.indeterminate = chosen.size > 0 && chosen.size < entries.length;
      for (const b of buttons) b.disabled = chosen.size === 0;
    };
    all.addEventListener("change", () => {
      chosen.clear();
      boxes.forEach((b, i) => {
        b.box.checked = all.checked;
        if (all.checked) chosen.add(i);
      });
      paint();
    });

    const more = buildMore(data, opts, update, { single: false, subtitleTracks: [], languages: [] });
    const steps = buildSteps();

    const start = async (quality, audioFormat) => {
      const picked = entries.filter((_, i) => chosen.has(i));
      if (!picked.length) return;
      steps.set("save");
      const template = {
        quality,
        audioOnly: Boolean(audioFormat),
        audioFormat: audioFormat || null,
        options: { ...opts },
        ffmpeg,
        sponsorblock: Boolean(data.sponsorblock),
        chapters: 1,
        subtitles: [],
      };
      const jobs = picked.map((e) => ({ ...template, url: e.url, title: String(e.title), thumb: safeImageSrc(e.thumbnail), thumbSource: "" }));
      const rows = jobs.map((job) => createRow(job, "queued"));
      try {
        const body = { ...requestBody(template), items: picked.map((e) => ({ url: e.url, title: String(e.title) })) };
        delete body.url;
        delete body.output_name;
        const { ok, data: result } = await postJson("/api/download_batch", body);
        if (!ok || !Array.isArray(result.download_ids)) {
          rows.forEach((row) => updateRow(row, { status: "error", error: i18n.server(result.error) || t("toast.cantStartMany") }));
          return;
        }
        result.download_ids.forEach((id, i) => {
          rows[i].id = id;
          downloads.set(id, rows[i]);
          track(rows[i]);
        });
        toast(t("toast.queued", { count: picked.length }), "success");
      } catch {
        rows.forEach((row) => updateRow(row, { status: "error", error: t("toast.serverDown") }));
      }
    };

    buttons = [
      h("button", { type: "button", class: "choice", onclick: () => start("best", null) }, t("sheet.best")),
      ...(ffmpeg ? PLAYLIST_QUALITIES : []).map((q) => h("button", { type: "button", class: "choice", onclick: () => start(q, null) }, q)),
      ...(ffmpeg ? AUDIO_FORMATS : [{ value: "mp3", label: t("sheet.audio") }]).map((f, i) =>
        h("button", { type: "button", class: "choice audio", onclick: () => start("best", f.value) }, i === 0 ? icon("music") : null, f.label),
      ),
    ];

    els.sheet.replaceChildren(
      ...[buildGlow(data.thumbnail)].filter(Boolean),
      steps.el,
      h("div", { class: "sheet-thumb" }, image(safeImageSrc(data.thumbnail), "")),
      h(
        "div",
        { class: "sheet-body" },
        h(
          "div",
          {},
          h("h2", { class: "sheet-title" }, String(data.title || t("playlist.untitled"))),
          h("p", { class: "facts" }, [
            data.uploader ? h("span", {}, String(data.uploader)) : null,
            h("span", {}, t(data.truncated ? "playlist.videosMore" : "playlist.videos", { count: entries.length })),
          ]),
        ),
        h("div", { class: "group" }, h("p", { class: "group-label" }, t("playlist.downloadAs")), h("div", { class: "choices" }, buttons)),
      ),
      h(
        "div",
        { class: "pl" },
        h("div", { class: "pl-head" }, h("label", { class: "pl-all" }, all, t("playlist.all")), count),
        h("div", { class: "pl-list" }, boxes.map((b) => b.row)),
        data.truncated ? h("p", { class: "hint" }, t("playlist.truncated", { count: 500 })) : null,
      ),
      more.el,
    );
    paint();
  }

  function buildTrim(duration) {
    const id = `trim-${Date.now()}`;
    const check = h("input", { type: "checkbox", id, "aria-controls": `${id}-panel` });
    const toggle = h("label", { class: "toggle", for: id }, check, t("trim.toggle"));
    const span = h("div", { class: "span" });
    const startRange = h("input", { type: "range", min: 0, max: duration, step: 1, value: 0, "aria-label": t("trim.start") });
    const endRange = h("input", { type: "range", min: 0, max: duration, step: 1, value: duration, "aria-label": t("trim.end") });
    const startText = h("input", { class: "time", value: formatClock(0), "aria-label": t("trim.startTime"), inputmode: "numeric", dir: "ltr" });
    const endText = h("input", { class: "time", value: formatClock(duration), "aria-label": t("trim.endTime"), inputmode: "numeric", dir: "ltr" });
    const length = h("span", {});
    const panel = h(
      "div",
      { class: "trim", id: `${id}-panel`, hidden: true },
      h("div", { class: "trim-range", dir: "ltr" }, h("div", { class: "rail" }), span, startRange, endRange),
      h("div", { class: "trim-times" }, startText, t("trim.to"), endText, length),
    );

    let a = 0;
    let b = duration;
    const paint = () => {
      span.style.left = `${(a / duration) * 100}%`;
      span.style.right = `${100 - (b / duration) * 100}%`;
      length.textContent = b > a ? t("trim.length", { time: formatClock(b - a) }) : "";
    };
    const set = (na, nb, from) => {
      a = Math.min(Math.max(0, na), duration);
      b = Math.min(Math.max(0, nb), duration);
      if (from !== "range") {
        startRange.value = a;
        endRange.value = b;
      }
      if (from !== "text") {
        startText.value = formatClock(a);
        endText.value = formatClock(b);
      }
      const bad = a >= b;
      startText.setAttribute("aria-invalid", String(bad));
      endText.setAttribute("aria-invalid", String(bad));
      paint();
    };
    startRange.addEventListener("input", () => set(Math.min(+startRange.value, b - 1), b, "range"));
    endRange.addEventListener("input", () => set(a, Math.max(+endRange.value, a + 1), "range"));
    for (const [input, isStart] of [[startText, true], [endText, false]]) {
      input.addEventListener("change", () => {
        const v = parseClock(input.value);
        if (Number.isNaN(v)) {
          input.setAttribute("aria-invalid", "true");
          return;
        }
        set(isStart ? v : a, isStart ? b : v, "text");
        input.value = formatClock(isStart ? a : b);
      });
    }
    check.addEventListener("change", () => {
      panel.hidden = !check.checked;
      if (check.checked) animate(panel, { opacity: [0, 1], y: [-4, 0] }, spring);
    });
    paint();

    return {
      toggle,
      panel,
      /** null: whole video; false: invalid; otherwise {start, end}. */
      value() {
        if (!check.checked || (a <= 0 && b >= duration)) return null;
        return a < b ? { start: a, end: b } : false;
      },
    };
  }

  // ---------------------------------------------------------------- settings

  function renderSettings() {
    const opts = loadOptions();
    const update = (key, value) => {
      opts[key] = value;
      saveOptions(opts);
    };
    const system = i18n.LANGUAGES.find((l) => l.code === i18n.systemLanguage());
    const language = h(
      "select",
      { class: "select wide", id: "languageSelect", "aria-label": t("settings.language") },
      h("option", { value: i18n.SYSTEM, selected: i18n.setting === i18n.SYSTEM }, t("settings.system", { name: system ? system.name : "English" })),
      i18n.LANGUAGES.map((l) => h("option", { value: l.code, lang: l.code, selected: i18n.setting === l.code }, l.name)),
    );
    language.addEventListener("change", () => i18n.setLanguage(language.value));

    const rows = [h("p", { class: "settings-head" }, t("settings.interface")), setting(t("settings.language"), language)];

    if (host.local) {
      const browser = h(
        "select",
        { class: "select wide", id: "signinSelect", "aria-label": t("settings.signinWith"), onchange: (e) => update("cookiesBrowser", e.target.value) },
        h("option", { value: "" }, t("settings.signinNone")),
        BROWSERS.map((b) => h("option", { value: b, selected: opts.cookiesBrowser === b }, browserName(b))),
      );
      const proxy = h("input", {
        class: "text",
        value: opts.proxy || "",
        placeholder: "socks5://127.0.0.1:1080",
        "aria-label": t("settings.proxy"),
        spellcheck: "false",
        dir: "ltr",
        onchange: (e) => update("proxy", e.target.value.trim()),
      });
      const limit = h(
        "select",
        { class: "select", "aria-label": t("settings.speed"), onchange: (e) => update("rateLimit", e.target.value) },
        h("option", { value: "", selected: !opts.rateLimit }, t("settings.noLimit")),
        RATE_LIMITS.map(([value, label]) => h("option", { value, selected: opts.rateLimit === value }, label)),
      );
      rows.push(
        h("p", { class: "settings-head" }, t("settings.network")),
        setting(t("settings.signinWith"), browser, t("settings.signinHint")),
        setting(t("settings.proxy"), proxy),
        setting(t("settings.speed"), limit),
      );
      if (!host.impersonate) rows.push(h("p", { class: "hint" }, t("settings.impersonateMissing")));
    } else {
      rows.push(h("p", { class: "hint" }, t("settings.remote")));
    }
    els.settingsBody.replaceChildren(h("div", { class: "settings" }, rows));
  }

  function openSettings(focus) {
    renderSettings();
    if (!els.settings.open) {
      els.settings.showModal();
      const M = window.Motion;
      const items = els.settingsBody.querySelectorAll(".settings > *");
      if (M && items.length) animate(items, { opacity: [0, 1], x: [12, 0] }, { ...spring, delay: M.stagger(0.02, { startDelay: 0.08 }) });
    }
    const target = focus === "signin" ? $("signinSelect") : null;
    if (target) target.focus();
  }

  els.settingsBtn.addEventListener("click", () => openSettings());
  els.closeSettings.addEventListener("click", () => els.settings.close());
  els.settings.addEventListener("click", (e) => {
    if (e.target === els.settings) els.settings.close(); // backdrop
  });

  // ---------------------------------------------------------------- downloads

  const downloads = new Map();
  /** Every row on the page, with or without a server id (for redrawing in another language). */
  const allRows = new Set();

  function showQueue() {
    if (!els.queue.hidden) return;
    els.queue.hidden = false;
    document.body.classList.add("has-sheet");
  }

  /** The /api/download body for a job (also the shared part of a playlist batch). */
  function requestBody(job) {
    const o = { ...DEFAULT_OPTIONS, ...(job.options || {}) };
    const body = {
      url: job.url,
      quality: job.quality,
      audio_only: job.audioOnly,
      output_name: job.title || undefined,
      container: o.container,
      codec: o.codec,
      audio_format: job.audioFormat || "mp3",
      audio_bitrate: o.audioBitrate,
      chapters: o.chapters,
      thumbnail: o.thumbnail,
      metadata: o.metadata,
      max_fps: o.maxFps || 0,
      hdr: o.hdr,
      loudness: Boolean(job.audioOnly && o.loudness),
      split_chapters: Boolean(o.splitChapters && job.chapters && !job.trim),
      archive: o.archive,
      sponsorblock: job.sponsorblock && !job.trim ? o.sponsorblock : "off",
      sponsorblock_categories: o.sponsorCategories,
    };
    if (o.cookiesBrowser) body.cookies_browser = o.cookiesBrowser;
    if (o.proxy) body.proxy = o.proxy;
    if (o.rateLimit) body.rate_limit = o.rateLimit;
    if (job.subtitles && job.subtitles.length) {
      body.subtitles = job.subtitles.map((tr) => tr.code);
      body.auto_subtitles = job.subtitles.some((tr) => tr.auto);
      body.subtitle_mode = o.subtitleMode;
    }
    if (job.audioLanguage) body.audio_language = job.audioLanguage;
    if (job.extraAudio && job.extraAudio.length) body.extra_audio_languages = job.extraAudio;
    if (job.formatId) {
      body.format_id = job.formatId;
      body.format_has_audio = job.formatHasAudio;
    }
    if (job.liveFromStart) body.live_from_start = true;
    if (job.trim) {
      body.trim_start = job.trim.start;
      body.trim_end = job.trim.end;
    }
    return body;
  }

  async function startDownload(job) {
    const row = createRow(job);
    try {
      const { ok, data } = await postJson("/api/download", requestBody(job));
      if (!ok || !data.download_id) {
        updateRow(row, { status: "error", error: i18n.server(data.error) || t("toast.cantStart") });
        return;
      }
      row.id = data.download_id;
      downloads.set(row.id, row);
      track(row);
    } catch {
      updateRow(row, { status: "error", error: t("toast.serverDown") });
    }
  }

  function createRow(job, initial = "starting") {
    const el = els.rowTpl.content.firstElementChild.cloneNode(true);
    const row = {
      job,
      el,
      id: null,
      status: "starting",
      filename: "",
      source: null,
      poll: null,
      last: {},
      thumb: el.querySelector(".row-thumb"),
      title: el.querySelector(".row-title"),
      statusText: el.querySelector(".row-status"),
      numbers: el.querySelector(".row-numbers"),
      fill: el.querySelector(".track-fill"),
      actions: el.querySelector(".row-actions"),
    };
    const img = image(job.thumb, "");
    if (img) row.thumb.append(img);
    row.title.textContent = job.title;
    row.title.title = job.title;
    allRows.add(row);
    showQueue();
    els.rows.prepend(el);
    // Height is animated, then released: the row grows when its buttons change
    animate(el, { opacity: [0, 1], height: [0, el.offsetHeight], y: [-8, 0] }, spring).then(() => {
      el.style.height = "";
    });
    updateRow(row, { status: initial, progress: 0 });
    return row;
  }

  function qualityLabel(job) {
    if (job.audioOnly) return job.ffmpeg === false ? t("sheet.audio") : String(job.audioFormat || "mp3").toUpperCase();
    const quality = job.formatId ? t("row.format", { id: job.formatId }) : job.quality === "best" ? t("sheet.best") : job.quality;
    if (job.ffmpeg === false || !job.options) return quality;
    return `${quality} ${job.options.container.toUpperCase()}`;
  }

  function extrasLabel(job) {
    const bits = [];
    const o = job.options || {};
    if (job.trim) bits.push(t("row.clip"));
    if (job.subtitles && job.subtitles.length) bits.push(o.subtitleMode === "burn" ? t("row.burnedSubs") : t("row.subs"));
    if (job.extraAudio && job.extraAudio.length) bits.push(t("row.audioTracks", { count: job.extraAudio.length + 1 }));
    if (job.audioOnly && o.loudness) bits.push(t("row.loudness"));
    if (o.splitChapters && job.chapters && !job.trim) bits.push(t("row.chaptersZip"));
    if (job.sponsorblock && !job.trim && o.sponsorblock === "remove") bits.push(t("more.noSponsors"));
    return bits.map((b) => ` · ${b}`).join("");
  }

  function updateRow(row, p) {
    row.last = { ...row.last, ...p };
    const status = p.status || row.status;
    row.status = status;
    row.el.dataset.state = status;
    const percent = Math.max(0, Math.min(100, Number(p.progress) || 0));
    const label = qualityLabel(row.job) + extrasLabel(row.job);
    const stage = i18n.server(p.stage);

    let text = "";
    let numbers = "";
    switch (status) {
      case "queued":
        text = t("row.waiting");
        numbers = `${label} · ${t("row.waitingWhy")}`;
        break;
      case "starting":
        text = t("row.starting");
        numbers = label;
        break;
      case "skipped":
        text = t("row.skipped");
        numbers = t("row.skippedWhy");
        break;
      case "downloading": {
        text = new Intl.NumberFormat(i18n.code, { style: "percent" }).format(Math.round(percent) / 100);
        const bits = [stage || label];
        const size = formatBytes(Number(p.total_bytes));
        if (size) bits.push(size);
        const speed = formatBytes(Number(p.speed));
        if (speed) bits.push(t("row.speed", { speed }));
        if (Number(p.eta) > 0) bits.push(t("row.left", { time: formatClock(p.eta) }));
        numbers = bits.join(" · ");
        break;
      }
      case "processing":
        text = t("row.processing");
        numbers = stage || (row.job.audioOnly ? t("row.converting") : t("row.merging"));
        break;
      case "cancelling":
        text = t("row.cancelling");
        break;
      case "completed":
        text = t("row.done");
        numbers = [label, p.filename || row.filename].filter(Boolean).join(" · ");
        break;
      case "cancelled":
        text = t("row.cancelled");
        break;
      case "error":
        text = i18n.server(p.error) || t("toast.downloadFailed");
        break;
      default:
        text = status;
    }
    row.statusText.textContent = text;
    row.numbers.textContent = numbers;
    const scale = status === "completed" ? 1 : status === "downloading" ? percent / 100 : status === "processing" ? 1 : row.lastScale || 0;
    row.lastScale = scale;
    row.fill.style.transform = `scaleX(${scale})`;
    if (p.filename) row.filename = p.filename;
    renderRowActions(row);
  }

  function renderRowActions(row, force = false) {
    const key = row.status;
    if (!force && row.actions.dataset.for === key) return;
    row.actions.dataset.for = key;
    const buttons = [];
    if (!TERMINAL.has(key)) {
      if (row.id && key !== "cancelling") {
        buttons.push(h("button", { type: "button", class: "icon-btn", "aria-label": t("row.cancel"), title: t("row.cancel"), onclick: () => cancel(row) }, icon("x")));
      }
    } else {
      if (key === "completed") {
        buttons.push(h("a", { class: "text-btn go", href: fileUrl(row.id, row.filename), download: row.filename || "" }, t("row.save")));
      } else if (key !== "skipped") {
        buttons.push(h("button", { type: "button", class: "icon-btn", "aria-label": t("row.retry"), title: t("row.retry"), onclick: () => retry(row) }, icon("retry")));
      }
      buttons.push(h("button", { type: "button", class: "icon-btn", "aria-label": t("row.remove"), title: t("row.remove"), onclick: () => removeRow(row) }, icon("x")));
    }
    row.actions.replaceChildren(...buttons);
  }

  function fileUrl(id, filename) {
    if (id) return `/api/download/${encodeURIComponent(id)}/file`;
    return filename ? `/download_by_filename/${encodeURIComponent(filename)}` : "#";
  }

  function track(row) {
    const source = new EventSource(`/api/progress_sse/${encodeURIComponent(row.id)}`);
    row.source = source;
    source.onmessage = (event) => {
      let p;
      try {
        p = JSON.parse(event.data);
      } catch {
        return;
      }
      handleProgress(row, p);
    };
    source.addEventListener("error", () => {
      if (TERMINAL.has(row.status)) return;
      if (source.readyState === EventSource.CLOSED) pollProgress(row);
    });
  }

  /** Fallback when the event stream can't reconnect (proxies, sleeping laptops). */
  function pollProgress(row) {
    if (row.poll) return;
    row.poll = setInterval(async () => {
      try {
        const response = await fetch(`/api/progress/${encodeURIComponent(row.id)}`);
        if (response.status === 404) throw new Error("gone");
        handleProgress(row, await response.json());
      } catch {
        clearInterval(row.poll);
        row.poll = null;
        if (!TERMINAL.has(row.status)) updateRow(row, { status: "error", error: t("toast.lostContact") });
      }
    }, 1500);
  }

  function noticeText(p) {
    if (Array.isArray(p.download_notices) && p.download_notices.length) {
      return p.download_notices.map((n) => i18n.server(String(n))).join(" ");
    }
    return p.download_notice ? i18n.server(String(p.download_notice)) : "";
  }

  function handleProgress(row, p) {
    if (TERMINAL.has(row.status)) return;
    const notice = noticeText(p);
    if (notice && notice !== row.noticeShown) {
      row.noticeShown = notice;
      toast(notice, "warning", 7000);
    }
    updateRow(row, p);
    if (!TERMINAL.has(p.status)) return;
    stopTracking(row);
    if (p.status === "completed") finish(row, p);
    else if (p.status === "error") toast(i18n.server(p.error) || t("toast.downloadFailed"), "error", 6000);
  }

  function stopTracking(row) {
    if (row.source) row.source.close();
    row.source = null;
    if (row.poll) clearInterval(row.poll);
    row.poll = null;
  }

  function finish(row, p) {
    const filename = p.filename || row.filename;
    addToHistory({
      downloadId: row.id,
      filename,
      title: row.job.title || filename,
      thumbnail: row.job.thumbSource || "",
      downloadQuality: qualityLabel(row.job),
      audioOnly: row.job.audioOnly,
      downloadUrl: fileUrl(row.id, filename),
      originalUrl: row.job.url,
      timestamp: new Date().toISOString(),
    });
    toast(t("toast.saved", { title: row.job.title }), "success");
    // Hand the file to the browser too (useful when the page is opened from a phone)
    const link = h("a", { href: fileUrl(row.id, filename), download: filename || "" });
    document.body.append(link);
    link.click();
    link.remove();
  }

  async function cancel(row) {
    updateRow(row, { status: "cancelling" });
    try {
      const { ok } = await postJson("/api/cancel_download", { download_id: row.id });
      if (!ok) toast(t("toast.alreadyFinished"), "info");
    } catch {
      toast(t("toast.serverDown"), "error");
    }
  }

  function retry(row) {
    removeRow(row);
    startDownload(row.job);
  }

  async function removeRow(row) {
    stopTracking(row);
    if (row.id) downloads.delete(row.id);
    allRows.delete(row);
    await animate(row.el, { opacity: 0, height: 0, marginTop: 0, paddingTop: 0, paddingBottom: 0 }, { duration: 0.25 });
    row.el.remove();
    if (!els.rows.children.length) els.queue.hidden = true;
  }

  // ---------------------------------------------------------------- history

  function loadHistory() {
    try {
      const list = JSON.parse(localStorage.getItem(HISTORY_KEY) || "[]");
      return Array.isArray(list) ? list.filter((e) => e && typeof e === "object") : [];
    } catch {
      return [];
    }
  }

  function saveHistory(list) {
    try {
      localStorage.setItem(HISTORY_KEY, JSON.stringify(list.slice(0, 100)));
    } catch {
      /* storage full or blocked */
    }
    updateHistoryBadge();
  }

  function addToHistory(entry) {
    saveHistory([entry, ...loadHistory()]);
  }

  function updateHistoryBadge() {
    const n = loadHistory().length;
    els.historyCount.hidden = n === 0;
    els.historyCount.textContent = n > 99 ? "99+" : String(n);
  }

  function relativeDate(iso) {
    const time = Date.parse(iso);
    if (!Number.isFinite(time)) return "";
    const minutes = Math.round((Date.now() - time) / 60000);
    const rtf = new Intl.RelativeTimeFormat(i18n.code, { numeric: "auto" });
    if (minutes < 1) return rtf.format(0, "minute");
    if (minutes < 60) return rtf.format(-minutes, "minute");
    if (minutes < 1440) return rtf.format(-Math.round(minutes / 60), "hour");
    if (minutes < 10080) return rtf.format(-Math.round(minutes / 1440), "day");
    return new Date(time).toLocaleDateString(i18n.code);
  }

  function renderHistory() {
    const list = loadHistory();
    els.historyEmpty.hidden = list.length > 0;
    els.clearHistory.hidden = list.length === 0;
    els.historyList.replaceChildren(
      ...list.map((entry, index) => {
        const filename = String(entry.filename || "");
        const meta = [entry.downloadQuality, relativeDate(entry.timestamp)].filter(Boolean).map(String);
        const actions = [];
        if (filename) {
          actions.push(
            h("a", { class: "text-btn", href: fileUrl(null, filename), download: filename }, t("row.save")),
            h("button", { type: "button", class: "text-btn", onclick: () => openFile(entry) }, t("history.showFile")),
          );
        }
        if (entry.originalUrl && isValidUrl(entry.originalUrl)) {
          actions.push(h("button", { type: "button", class: "text-btn", onclick: () => again(entry) }, t("history.again")));
        }
        const remove = h(
          "button",
          { type: "button", class: "icon-btn h-remove", "aria-label": t("history.remove"), title: t("row.remove"), onclick: () => forget(index) },
          icon("x"),
        );
        return h(
          "li",
          { class: "h-item" },
          h("div", { class: "h-thumb" }, image(entry.thumbnail, "") || h("div", {})),
          h(
            "div",
            { class: "h-body" },
            h("p", { class: "h-title", title: String(entry.title || filename) }, String(entry.title || filename || t("sheet.untitled"))),
            h("p", { class: "h-meta" }, meta.join(" · ")),
            h("div", { class: "h-actions" }, actions),
          ),
          remove,
        );
      }),
    );
  }

  async function openFile(entry) {
    try {
      const { ok, data } = await postJson("/api/open_file", { download_id: entry.downloadId, filename: entry.filename });
      if (!ok) toast(i18n.server(data.error) || t("toast.fileGone"), "error");
    } catch {
      toast(t("toast.serverDown"), "error");
    }
  }

  function again(entry) {
    els.history.close();
    els.url.value = entry.originalUrl;
    readLink();
  }

  function forget(index) {
    const list = loadHistory();
    list.splice(index, 1);
    saveHistory(list);
    renderHistory();
  }

  let clearArmed = null;
  els.clearHistory.addEventListener("click", () => {
    if (!clearArmed) {
      els.clearHistory.textContent = t("history.clearConfirm");
      clearArmed = setTimeout(() => {
        els.clearHistory.textContent = t("history.clear");
        clearArmed = null;
      }, 3000);
      return;
    }
    clearTimeout(clearArmed);
    clearArmed = null;
    els.clearHistory.textContent = t("history.clear");
    saveHistory([]);
    renderHistory();
  });

  els.historyBtn.addEventListener("click", () => {
    renderHistory();
    els.history.showModal();
    const M = window.Motion;
    const items = els.historyList.children;
    if (M && items.length) animate(items, { opacity: [0, 1], x: [12, 0] }, { ...spring, delay: M.stagger(0.03, { startDelay: 0.1 }) });
  });
  els.closeHistory.addEventListener("click", () => els.history.close());
  els.history.addEventListener("click", (e) => {
    if (e.target === els.history) els.history.close(); // backdrop
  });

  // ---------------------------------------------------------------- language

  /** Redraws everything that was built in the old language. */
  function relabel() {
    applyTheme(document.documentElement.dataset.theme || "dark");
    setBusy(els.go.disabled);
    paintDock();
    if (shown && !els.sheet.hidden) {
      if (shown.kind === "signin") renderSignin(shown.data);
      else renderSheet(shown.data, shown.url);
    }
    for (const row of allRows) {
      updateRow(row, row.last);
      renderRowActions(row, true);
    }
    if (els.history.open) renderHistory();
    if (els.settings.open) renderSettings();
    if (!clearArmed) els.clearHistory.textContent = t("history.clear");
  }

  i18n.onChange(relabel);

  // ---------------------------------------------------------------- start

  i18n.ready.then(() => {
    applyTheme(document.documentElement.dataset.theme || "dark");
    setBusy(false);
    paintDock();
    updateHistoryBadge();
  });

  fetch("/api/health")
    .then((r) => r.json())
    .then((data) => {
      host.local = Boolean(data.local);
      host.impersonate = data.impersonate !== false;
      host.ffmpeg = data.ffmpeg !== false;
      i18n.ready.then(paintDock);
    })
    .catch(() => {
      /* the dock just shows no sign-in chip */
    });
})();
