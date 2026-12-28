// 같은 주소 공유의 잠시 닫힘: stop 의 까닭 paused·hello 의 keep 뒤 끊김은 끝이 아니다. 다시 붙으면 새로 고침 없이 바뀐 문서를 받고, 24시간 뒤 멈춘다.
// web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const eq = (name, got, want) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) bad.push(name + ": " + a + " ≠ " + b); };
  const settle = async () => { for (let i = 0; i < 8; i++) await new Promise(r => setImmediate(r)); };
  const DAY = 24 * 3600 * 1000;
  // page 는 가짜 서버(srv)에 이어진 한 화면이다. srv.mode: ok·gone(404)·kicked(403)·down(망 실패)·stranger(쿠키를 모름 — view.json 404, 지금 주소 200)·page403(지금 주소만 403)
  // themed 면 show 가 진짜 themeApplier 를 지나 이 페이지의 테마 키를 잡는다(hold 는 함수로 줘도 된다 — 시험 중간에 바뀐다)
  const page = async (srv, hold, themed) => {
    const p = { streams: [], timers: [], ended: [], fails: 0, cur: null, shows: 0, bands: [], reloads: 0, wakes: [], views: 0, pages: [], base: "/b", hrefs: [], link: {} };
    const reply = (status, body) => ({ ok: status === 200, status, headers: { get: () => null }, json: async () => body });
    const on = (o, n, f) => { if (n === "pageshow" || n === "visibilitychange") p.wakes.push(f); if (n === "online") p.online = f; };
    const kept = {};
    const w = { sessionStorage: { getItem: k => kept[k] || null, setItem: (k, v) => { kept[k] = v; } }, addEventListener(n, f) { on(w, n, f); }, document: { addEventListener(n, f) { on(w, n, f); }, visibilityState: "visible" },
      location: { pathname: "/b", hash: "", href: "http://h/b?doc=a.md", reload: () => { p.reloads++; } },
      setTimeout: f => { p.timers.push({ f, off: false }); return p.timers.length; },
      clearTimeout: id => { if (id && p.timers[id - 1]) p.timers[id - 1].off = true; },
      fetch: async (u, o) => {
        if (srv.mode === "down") throw new Error("망");
        if (!u.endsWith("view.json")) {
          p.pages.push(((o && o.method) || "GET") + " " + u);
          return reply(srv.mode === "stranger" ? 200 : srv.mode === "page403" ? 403 : 404, null);
        }
        p.views++;
        if (srv.mode === "gone" || srv.mode === "stranger" || srv.mode === "page403") return reply(404, null);
        if (srv.mode === "kicked") return reply(403, null);
        return reply(200, { version: srv.version, theme: "t", theme_rev: srv.rev, theme_hash: srv.hash, html: srv.html });
      },
      EventSource: class { constructor(u) { this.u = u; this.on = {}; p.streams.push(this); } addEventListener(n, f) { this.on[n] = f; } close() { this.closed = true; } } };
    const link = { addEventListener(n, f) { p.link[n] = f; }, setAttribute(k, v) { p.hrefs.push(v); } };
    let src;
    const api = { $: () => link, ended: () => p.ended.length > 0, current: () => p.cur, show: async v => { if (themed) src.applyTheme(v); p.cur = v; p.shows++; }, failed() { p.fails++; }, themeFailed() {},
      end(r) { p.ended.push(r); }, hello() {}, slide() {}, pos() {}, redraw() {}, files() {}, nav() {}, paused: (st, r) => { p.bands.push(st); p.retryFn = r; }, holdReload: () => !!(typeof hold === "function" ? hold() : hold) };
    src = S.hostSource("/b", w).attach(api);
    src.start();
    await settle();
    p.timers.forEach(t => { t.off = true; }); // 테마 CSS 를 기다리는 시계 — 이 시험의 재시도가 아니다
    p.last = () => p.streams[p.streams.length - 1];
    p.hello = async d => { p.last().on.hello({ data: JSON.stringify(d) }); await settle(); };
    p.drop = async () => { p.last().onerror(); await settle(); };
    p.stop = async reason => { p.last().on.stop({ data: JSON.stringify({ reason }) }); await settle(); };
    p.retry = async () => { const t = p.timers.filter(x => !x.off).pop(); t.off = true; t.f(); await settle(); };
    p.live = () => p.timers.filter(x => !x.off).length;
    return p;
  };
  const server = () => ({ mode: "ok", version: 1, html: "읽던 문서" });
  const hello = { version: 1, theme: "t", keep: true };
  (async () => {
    // paused 로 닫힘 → 404 동안 재시도 → 다시 떠서 바뀐 문서를 받고 띠가 사라짐, 새로 고침 없음
    let srv = server(), p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone";
    await p.stop("paused");
    eq("paused: 띠·끝나지 않음·문서 남음", [p.bands, p.ended, p.cur.html, p.live()], [["closed"], [], "읽던 문서", 1]);
    const streams = p.streams.length;
    await p.retry();
    eq("재시도: 스트림을 다시 엶", p.streams.length, streams + 1);
    await p.drop();
    eq("404 는 끝이 아니다", [p.ended, p.bands, p.live()], [[], ["closed"], 1]);
    srv.mode = "down";
    await p.retry(); await p.drop();
    eq("망 실패도 재시도, 안내 없음", [p.ended, p.fails, p.live()], [[], 0, 1]);
    srv.mode = "ok"; srv.version = 2; srv.html = "고친 문서";
    await p.retry();
    await p.hello({ version: 2, theme: "t", keep: true });
    eq("복귀: 바뀐 문서·띠 지움·새로 고침 없음", [p.cur.html, p.bands, p.reloads, p.ended], ["고친 문서", ["closed", ""], 0, []]);
    await p.stop("paused");
    eq("다시 닫혀도 같다", [p.bands.slice(2), p.ended], [["closed"], []]);

    // 쿠키를 잃음: 재시도가 지금 주소를 살펴 200 이면 새로 고친다. 공유가 없으면(404) 새로 고치지 않는다 — 꺼진 서버로 새로 고치면 브라우저 오류 화면이다
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone"; await p.stop("paused");
    eq("쿠키: 공유가 없으면 재시도", [p.pages, p.reloads, p.ended, p.live()], [["GET http://h/b?doc=a.md"], 0, [], 1]);
    srv.mode = "stranger";
    await p.retry(); await p.drop();
    eq("쿠키: 200 이면 새로 고침", [p.reloads, p.ended, p.pages.length], [1, [], 2]);
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone"; await p.stop("paused");
    srv.mode = "page403"; await p.retry(); await p.drop();
    eq("쿠키: 지금 주소 403 은 끝", [p.ended, p.reloads, p.live()], [["kicked"], 0, 0]);
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "down"; await p.drop();
    eq("쿠키: 망 실패는 살피지 않음", [p.pages, p.reloads], [[], 0]);
    srv = server(); p = await page(srv);
    await p.hello(hello);
    await p.drop();
    srv.mode = "ok"; await p.retry();
    eq("쿠키: view.json 이 되면 살피지 않음", [p.pages, p.reloads], [[], 0]);

    // 새로 고침이 메모를 지울 때는 띠로 안내한다
    srv = server(); p = await page(srv, true);
    await p.hello(hello);
    srv.mode = "stranger"; await p.stop("paused");
    eq("메모가 화면에만: 새로 고치지 않고 안내", [p.reloads, p.bands, p.ended, p.live()], [0, ["closed", "held"], [], 1]);

    // 테마는 내용 지문으로 견준다: 서버를 다시 띄워 판 번호가 달라져도 지문이 같으면 새로 고치지 않고 문서만 바꾼다
    const themeHello = (hash, rev) => ({ version: 2, theme: "t", keep: true, theme_hash: hash, theme_rev: rev });
    const themedPage = async (hold, hash) => {
      const s = server(); s.hash = hash || "aaa"; s.rev = 5;
      const q = await page(s, hold, true);
      await q.hello({ version: 1, theme: "t", keep: true, theme_hash: s.hash, theme_rev: 5 });
      s.mode = "gone"; await q.stop("paused");
      return [s, q];
    };
    [srv, p] = await themedPage();
    eq("CSS 주소는 지문", p.hrefs, ["/b/_/_theme/t/theme.css?v=aaa"]);
    srv.mode = "ok"; srv.rev = 1; srv.version = 2; srv.html = "고친 문서";
    await p.retry(); await p.hello(themeHello("aaa", 1));
    eq("같은 지문·다른 판: 새로 고침 없음", [p.reloads, p.cur.html, p.hrefs.length, p.bands], [0, "고친 문서", 1, ["closed", ""]]);

    // 지문이 다르면 판 번호가 같아도(재시작한 프로세스의 같은 번호) 새로 고친다
    [srv, p] = await themedPage();
    srv.mode = "ok"; srv.hash = "bbb";
    await p.retry(); await p.hello(themeHello("bbb", 5));
    eq("다른 지문·같은 판: 새로 고침", [p.reloads, p.cur.html], [1, "읽던 문서"]);

    // 쿠키 정상 + 저장 불가 메모 + 닫힌 사이 테마 변경: 새로 고치지 않고 문서를 두고 안내한다
    [srv, p] = await themedPage(true);
    srv.mode = "ok"; srv.hash = "bbb"; srv.version = 2;
    await p.retry(); await p.hello(themeHello("bbb", 5));
    eq("메모 보호: hello", [p.reloads, p.bands, p.cur.html, p.ended], [0, ["closed", "", "held"], "읽던 문서", []]);
    p.last().on.version({ data: JSON.stringify({ version: 3, theme: "t", theme_hash: "ccc" }) }); await settle();
    p.last().on.reload({}); await settle();
    eq("메모 보호: version·reload", [p.reloads, p.cur.html], [0, "읽던 문서"]);
    p.link.error(); await settle();
    eq("메모 보호: CSS 실패", p.reloads, 0);
    [srv, p] = await themedPage(true);
    srv.mode = "ok"; srv.hash = "bbb";
    await p.retry(); await p.drop(); // hello 전에 다시 끊겨 복구의 view 가 먼저 온다
    eq("메모 보호: 복구의 view", [p.reloads, p.bands], [0, ["closed", "held"]]);

    // 2초 보호로 미룬 새로 고침도 그때 다시 묻는다
    let held = false;
    [srv, p] = await themedPage(() => held);
    srv.mode = "ok"; srv.hash = "bbb";
    await p.retry(); await p.hello(themeHello("bbb", 5));
    eq("첫 새로 고침", p.reloads, 1);
    p.last().on.reload({}); await settle();
    held = true;
    p.timers.filter(t => !t.off).pop().f(); await settle();
    eq("미룬 새로 고침도 막힘", [p.reloads, p.bands.includes("held")], [1, true]);

    // 같은 주소가 아닌 공유는 holdReload 를 묻지 않는다 — 지금처럼 새로 고친다
    srv = server(); srv.hash = "aaa"; p = await page(srv, true, true);
    await p.hello({ version: 1, theme: "t", theme_hash: "aaa" });
    p.last().on.reload({}); await settle();
    eq("keep 아님: 관문 없음", [p.reloads, p.bands], [1, []]);

    // 강제 종료: stop 없이 끊겨도 keep 공유면 띠
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "down";
    await p.drop();
    eq("강제 종료: 띠", [p.bands, p.ended, p.fails, p.live()], [["closed"], [], 0, 1]);

    // 403 은 끝낸다
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone"; await p.stop("paused");
    srv.mode = "kicked"; await p.retry(); await p.drop();
    eq("403: 끝남", [p.ended, p.live()], [["kicked"], 0]);

    // 끝남 stop·kick 은 keep 공유에서도 끝이다(주소 버리기)
    srv = server(); p = await page(srv);
    await p.hello(hello);
    await p.stop("address_dropped");
    eq("주소 버리기: 끝남", [p.ended, p.bands], [["address_dropped"], []]);
    srv = server(); p = await page(srv);
    await p.hello(hello);
    p.last().on.kick({}); await settle();
    eq("kick: 끝남", [p.ended, p.bands], [["kicked"], []]);

    // 붙어 있는 동안 version 의 view.json 이 404 면 끝이 아니라 잠시 닫힘이다
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone";
    p.last().on.version({ data: JSON.stringify({ version: 9, theme: "t" }) }); await settle();
    eq("연결 중 404: 잠시 닫힘", [p.ended, p.bands, p.last().closed, p.live()], [[], ["closed"], true, 1]);

    // 붙어 있는 동안의 403 은 끝이다
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "kicked";
    p.last().on.version({ data: JSON.stringify({ version: 9, theme: "t" }) }); await settle();
    eq("연결 중 403: 끝남", [p.ended, p.bands], [["kicked"], []]);

    // 화면이 다시 보이면 바로 붙는다
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone"; await p.stop("paused");
    const n = p.streams.length;
    p.wakes[0](); await settle();
    eq("wake: 바로 붙음", p.streams.length, n + 1);

    // 띠의 「지금 다시 잇기」(itda-hyve#728 후속): 기다리던 타이머를 지우고 바로 붙는다. 붙는 중에 또 눌러도 스트림 하나, 이번 시도가 끝나면 풀린다
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone"; await p.stop("paused");
    let m = p.streams.length;
    eq("단추: closed 띠에 다시 잇기 함수", [typeof p.retryFn, p.live()], ["function", 1]);
    let first = p.retryFn(), again = p.retryFn();
    eq("단추: 타이머를 지우고 바로 붙음·두 번 눌러도 스트림 하나", [p.streams.length, p.live()], [m + 1, 0]);
    await p.drop();
    eq("단추: 실패하면 false 로 풀리고 다음 시도", [await first, await again, p.live(), p.ended], [false, false, 1, []]);
    // online·visible 도 잠시 닫힘이면 기다리지 않고 한 번 붙어 본다
    m = p.streams.length;
    p.online(); await settle();
    eq("online: 타이머를 지우고 바로 붙음", [p.streams.length, p.live()], [m + 1, 0]);
    await p.drop();
    m = p.streams.length;
    p.wakes[1](); await settle();
    eq("visible: 타이머를 지우고 바로 붙음", [p.streams.length, p.live()], [m + 1, 0]);
    await p.drop();
    srv.mode = "ok";
    first = p.retryFn();
    await p.hello(hello);
    eq("단추: 붙으면 true·띠 지움", [await first, p.bands[p.bands.length - 1], p.retryFn], [true, "", undefined]);
    // 잠시 닫힘이 아닌 끊김: online 은 backoff 를 앞당기지 않는다
    srv = server(); p = await page(srv);
    await p.hello({ version: 1, theme: "t" });
    srv.mode = "down"; await p.drop();
    m = p.streams.length;
    p.online(); await settle();
    eq("keep 아님: online 은 그대로", [p.streams.length, p.live()], [m, 1]);
    // 끝난 뒤에는 아무것도 하지 않는다
    srv = server(); p = await page(srv);
    await p.hello(hello);
    srv.mode = "gone"; await p.stop("paused");
    const retry = p.retryFn;
    srv.mode = "kicked"; await p.retry(); await p.drop();
    m = p.streams.length;
    const late403 = retry(); p.online(); p.wakes[1](); await settle();
    eq("끝난 뒤: 붙지 않음", [await late403, p.streams.length, p.ended], [false, m, ["kicked"]]);

    // 24시간: 재시도를 멈추고 안내로 바꾼다
    let shift = 0, c0 = null;
    const t0 = 1000, late = [], ended = [], seen = [];
    const c = S.connect("/b", { EventSource: class { constructor() { c0 = this; this.on = {}; } addEventListener(n, f) { this.on[n] = f; } close() {} },
      probe: async () => "ended", setTimeout: f => { late.push(f); return late.length; }, clearTimeout() {}, now: () => t0 + shift,
      onHello() {}, onEnded: r => ended.push(r), onPaused: s => seen.push(s) });
    await settle();
    c0.on.hello({ data: JSON.stringify({ keep: true }) });
    c0.on.stop({ data: JSON.stringify({ reason: "paused" }) }); await settle();
    eq("24시간 전: 재시도", [seen, late.length], [["closed"], 1]);
    shift = DAY - 1; late.shift()(); c0.onerror(); await settle();
    eq("24시간 직전: 재시도", [seen, late.length], [["closed"], 1]);
    shift = DAY; late.shift()(); c0.onerror(); await settle();
    eq("24시간: 멈추고 안내", [seen, late.length, ended], [["closed", "stale"], 0, []]);
    const before = c.state;
    c.wake(); await settle();
    eq("멈춘 뒤 wake 는 붙지 않음", [before, c.state], ["idle", "idle"]);
    // 멈춘 뒤의 단추: 지금부터 다시 PAUSE_MAX 동안 시도한다
    const restart = c.retryNow(); await settle();
    eq("stale 에서 다시 시작", [seen, c.state, c.paused], [["closed", "stale", "closed"], "connecting", t0 + DAY]);
    shift = 2 * DAY - 1; c0.onerror(); await settle();
    eq("다시 시작한 뒤 재시도", [await restart, late.length, seen.length], [false, 1, 3]);

    // keep 이 아닌 공유는 그대로다: 끊김 뒤 404 는 끝, 띠 없음, stop 은 끝
    srv = server(); p = await page(srv);
    await p.hello({ version: 1, theme: "t" });
    srv.mode = "gone"; await p.drop();
    eq("keep 아님: 끊김 뒤 404 는 끝", [p.ended, p.bands, p.live(), p.pages], [[""], [], 0, []]);
    srv = server(); p = await page(srv);
    await p.hello({ version: 1, theme: "t" });
    await p.stop("user");
    eq("keep 아님: stop 은 끝", [p.ended, p.bands], [["user"], []]);
    srv = server(); p = await page(srv);
    await p.hello({ version: 1, theme: "t" });
    srv.mode = "down"; await p.drop();
    eq("keep 아님: 망 실패는 띠 없이 다시 붙기", [p.ended, p.bands, p.live()], [[], [], 1]);

    process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "PAUSED OK");
  })().catch(e => process.stdout.write("FAIL " + e.stack));
