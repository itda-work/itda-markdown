// 원천 고르기(pickSource)와 공유 화면의 원천(hostSource)을 가짜 window 로 돌린다. web/ 에서 돌린다(crates/web/tests/viewer.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console, setTimeout, clearTimeout, Promise }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const ok = (name, c) => { if (!c) bad.push(name); };
  const mine = { attach() { return {}; } };
  const h = S.pickSource({ ItdaViewSource: mine }, { dataset: { base: "/s/tok" } });
  ok("data-base 면 hostSource", h && h !== mine && h.base === "/s/tok" && typeof h.attach === "function");
  ok("data-base 없으면 ItdaViewSource", S.pickSource({ ItdaViewSource: mine }, { dataset: {} }) === mine);
  ok("둘 다 없으면 null", S.pickSource({}, { dataset: {} }) === null);
  ok("attach 없는 원천은 null", S.pickSource({ ItdaViewSource: {} }, { dataset: {} }) === null);
  ok("hostSource 는 탭 제목을 고정하지 않음", h.tabTitle === undefined);

  const log = [];
  class ES {
    constructor(url) { this.url = url; this.on = {}; ES.last = this; log.push("es " + url); }
    addEventListener(n, f) { this.on[n] = f; }
    close() { log.push("close"); }
  }
  const view = { version: 1, theme: "classic", theme_rev: 0, html: "<p>x</p>" };
  let status = 200, tid = 0;
  const timers = new Map(); // 원천의 타이머는 손으로 돌린다(flush)
  const flush = () => { for (const [id, f] of [...timers]) { timers.delete(id); f(); } };
  const w = {
    EventSource: ES,
    fetch: (url, o) => { log.push("fetch " + url + " " + ((o && o.method) || "GET")); return Promise.resolve({ status, ok: status === 200, json: () => Promise.resolve(view) }); },
    sessionStorage: { getItem: () => null, setItem() {} },
    location: { reload: () => log.push("reload") },
    setTimeout: f => { timers.set(++tid, f); return tid; }, clearTimeout: id => timers.delete(id),
    addEventListener: n => log.push("w.on " + n),
    document: { addEventListener: n => log.push("doc.on " + n), visibilityState: "visible" },
  };
  const link = { href: "", addEventListener(n, f) { if (n === "load") this.load = f; }, setAttribute(k, v) { this.href = v; if (this.load) setTimeout(this.load, 0); } };
  const shown = [], ended = [], fol = [];
  let cur = null;
  const api = { $: id => id === "theme-css" ? link : null, ended: () => ended.length > 0, current: () => cur,
    show: v => { cur = v; shown.push(v); return Promise.resolve(); }, redraw() {}, failed: m => log.push("failed " + m), themeFailed() {},
    end: r => ended.push(r), hello: d => fol.push("hello"), slide: d => fol.push("slide"), pos: d => fol.push("pos"), toast() {} };
  const linked = S.hostSource("/s/tok", w).attach(api);
  ok("attach 는 아무것도 요청하지 않음", log.length === 0);
  linked.start();
  (async () => {
    for (let i = 0; i < 50 && !shown.length; i++) await new Promise(r => setTimeout(r, 2));
    ok("events 를 연다", log.includes("es /s/tok/events"));
    ok("view.json 을 받는다", log.includes("fetch /s/tok/view.json GET"));
    ok("받은 view 를 show", shown[0] === view);
    ok("pageshow·visibilitychange", log.includes("w.on pageshow") && log.includes("doc.on visibilitychange"));
    const th = await linked.applyTheme(view);
    ok("테마 link", th === true && link.href === "/s/tok/_/_theme/classic/theme.css?v=0");
    ES.last.on.hello({ data: JSON.stringify({ version: 1, theme: "classic", theme_rev: 0, slide: -1 }) });
    ES.last.on.slide({ data: JSON.stringify({ index: 0, total: 1, follow: true }) });
    ES.last.on.pos({ data: JSON.stringify({ block: 1, frac: 0, total: 2, follow: true }) });
    ok("hello·slide·pos 는 api 로", fol.join(",") === "hello,slide,pos");
    // stop() 은 걸어 둔 다시 불러오기(reloadGate — 2초 안 두 번째 reload)와 view.json 다시 받기(syncer — 429 뒤 backoff)를 거둔다
    ES.last.on.reload({});
    ES.last.on.reload({});
    status = 429;
    ES.last.on.version({ data: JSON.stringify({ version: 2, theme: "classic", theme_rev: 0 }) });
    for (let i = 0; i < 10; i++) await new Promise(r => setTimeout(r, 1));
    const reloads = () => log.filter(x => x === "reload").length, fetches = () => log.filter(x => x.startsWith("fetch ")).length;
    const r0 = reloads(), f0 = fetches();
    ok("stop 전: reload 1 번·지연 reload 와 429 다시 받기가 걸림", r0 === 1 && timers.size >= 2);
    linked.stop();
    flush();
    for (let i = 0; i < 10; i++) await new Promise(r => setTimeout(r, 1));
    ok("stop 뒤: 지연 reload·다시 받기 없음", reloads() === r0 && fetches() === f0);
    ES.last.on.stop({ data: "{}" });
    ok("stop 이면 end('')", ended.length === 1 && ended[0] === "" && log.includes("close"));
    process.stdout.write(bad.length ? "FAIL " + bad.join("; ") + " " + JSON.stringify(log) : "SOURCE OK");
  })();
