// 연결 복구: 끊길 때마다 지금 문서의 view 와 폴더면 목록을 다시 받고, 문서 없음과 공유 끝을 가른다. web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const eq = (name, got, want) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) bad.push(name + ": " + a + " ≠ " + b); };
  const settle = async () => { for (let i = 0; i < 8; i++) await new Promise(r => setImmediate(r)); };
  // page 는 가짜 서버(srv)에 이어진 한 화면이다. srv.mode: ok·missing·gone(표시 없는 404)·kicked(403)·down(망 실패)
  const page = async (srv) => {
    const p = { reqs: [], streams: [], timers: [], ended: [], fails: 0, cur: null, shows: 0, files: null, nav: null, assigned: [] };
    const reply = (status, head, body) => ({ ok: status === 200, status, headers: { get: n => n === "X-Share-Doc" ? head : null }, json: async () => body });
    const w = { sessionStorage: {}, addEventListener() {}, document: { addEventListener() {} },
      location: { pathname: "/b", hash: "", assign: u => p.assigned.push(u) },
      setTimeout: f => { p.timers.push({ f, off: false }); return p.timers.length; },
      clearTimeout: id => { if (id && p.timers[id - 1]) p.timers[id - 1].off = true; },
      fetch: async (u, o) => {
        p.reqs.push(((o && o.method) || "GET") + " " + u);
        if (srv.mode === "down") throw new Error("망");
        if (srv.mode === "gone") return reply(404, null, null);
        if (srv.mode === "kicked") return reply(403, null, null);
        if (u.endsWith("files.json")) return reply(200, null, { docs: srv.docs, rev: srv.rev });
        if (srv.mode === "missing") return reply(404, "missing", { version: ++srv.stamp, theme: "", error: "문서를 읽지 못했습니다", doc: srv.doc });
        return reply(200, null, { version: srv.version, theme: "t", html: srv.html, doc: srv.doc });
      },
      EventSource: class { constructor(u) { this.u = u; this.on = {}; p.streams.push(this); } addEventListener(n, f) { this.on[n] = f; } close() { this.closed = true; } } };
    const link = { addEventListener() {}, setAttribute() {} };
    const api = { $: () => link, ended: () => p.ended.length > 0, current: () => p.cur, show: async v => { p.cur = v; p.shows++; }, failed() { p.fails++; }, themeFailed() {},
      end(r) { p.ended.push(r); }, hello() {}, slide() {}, pos() {}, redraw() {}, files: d => { p.files = d.docs; }, nav: n => { p.nav = n; } };
    S.hostSource("/b", w).attach(api).start();
    await settle();
    p.drop = async () => { p.reqs.length = 0; p.streams[p.streams.length - 1].onerror(); await settle(); };
    p.retry = async () => { const t = p.timers.filter(x => !x.off).pop(); t.off = true; p.reqs.length = 0; t.f(); await settle(); };
    p.hello = async d => { p.streams[p.streams.length - 1].on.hello({ data: JSON.stringify(d) }); await settle(); };
    return p;
  };
  const folder = () => ({ mode: "ok", version: 1, stamp: 100, html: "OLD CONTENT", doc: "a.md", docs: ["a.md", "b.md"], rev: 1 });
  const VIEW = "GET /b/view.json", FILES = "GET /b/files.json";
  (async () => {
    eq("상태: 표시", S.viewState({ status: 404, missing: true }), "missing");
    eq("상태: 표시 없는 404", S.viewState({ status: 404, missing: false }), "ended");
    eq("상태: 403", S.viewState({ status: 403 }), "kicked");
    eq("상태: 429 는 끝이 아니다", S.viewState({ status: 429 }), "alive");

    // 정상 → 끊김 → 문서 없음 복구
    let srv = folder(), p = await page(srv);
    eq("정상: 본문", p.cur.html, "OLD CONTENT");
    srv.mode = "missing"; srv.docs = ["b.md"]; srv.rev = 2;
    await p.drop();
    eq("복구: 요청", p.reqs, [VIEW, FILES]);
    eq("복구: 옛 본문이 남지 않음", [p.cur.error, p.cur.html], ["문서를 읽지 못했습니다", undefined]);
    eq("복구: 최신 목록", p.files, ["b.md"]);
    eq("복구: 끝나지 않고 다시 붙기를 기다림", [p.ended, p.timers.filter(x => !x.off).length, p.fails], [[], 1, 0]);

    // 문서 없음 → 목록 변경 반영(스트림은 404 — 재시도가 잇는다)
    srv.docs = ["b.md", "c.md"]; srv.rev = 3;
    await p.retry();
    eq("문서 없음: 스트림을 다시 엶", p.streams[p.streams.length - 1].u, "/b/events");
    await p.drop();
    eq("문서 없음: 재시도의 요청", p.reqs, [VIEW, FILES]);
    eq("문서 없음: 목록 따라옴", p.files, ["b.md", "c.md"]);

    // 문서 없음 → 문서 복귀
    srv.mode = "ok"; srv.version = 5; srv.html = "NEW CONTENT"; srv.docs = ["a.md", "b.md", "c.md"]; srv.rev = 4;
    await p.retry();
    await p.drop();
    eq("복귀: 본문", [p.cur.error, p.cur.html], [undefined, "NEW CONTENT"]);
    eq("복귀: 목록", p.files, ["a.md", "b.md", "c.md"]);
    await p.retry();
    await p.hello({ version: 5, theme: "t", files_rev: 4 });
    eq("복귀: 스트림이 붙은 뒤 더 묻지 않음", [p.reqs, p.ended], [[], []]);

    // 판이 같은 복구는 다시 그리지 않는다
    const shows = p.shows;
    await p.drop();
    eq("같은 판: 그리지 않음", p.shows, shows);
    eq("같은 판: 동기화는 함", p.reqs, [VIEW, FILES]);

    // 문서 없음 → 다른 문서 선택: 화면을 새로 불러 정상 스트림으로 돌아간다
    srv = folder(); p = await page(srv);
    srv.mode = "missing"; await p.drop();
    p.nav.open("b.md", "");
    eq("다른 문서: 주소", p.assigned, ["?doc=b.md"]);
    srv = folder(); srv.doc = "b.md"; p = await page(srv);
    await p.hello({ version: 1, theme: "t", files_rev: 1 });
    eq("다른 문서: 정상 스트림", [p.cur.doc, p.cur.error, p.reqs, p.timers.length], ["b.md", undefined, [VIEW, FILES], 0]);

    // 끊김 뒤 표시 없는 404·403 은 끝남 — 그 뒤 목록 요청도, 다시 붙기도 없다
    srv = folder(); p = await page(srv);
    srv.mode = "gone"; await p.drop();
    eq("표시 없는 404: 끝남", [p.ended, p.reqs, p.timers.length], [[""], [VIEW], 0]);
    srv = folder(); p = await page(srv);
    srv.mode = "kicked"; await p.drop();
    eq("403: 끊김", [p.ended, p.reqs, p.timers.length], [["kicked"], [VIEW], 0]);

    // 망 실패는 끝이 아니다 — 안내 없이 다시 붙는다(본문을 지우지 않는다)
    srv = folder(); p = await page(srv);
    srv.mode = "down"; await p.drop();
    eq("망 실패", [p.ended, p.fails, p.timers.filter(x => !x.off).length, p.cur.html], [[], 0, 1, "OLD CONTENT"]);

    // 단일 파일: 같은 절차, 목록 요청 없음. 끝남도 그대로
    srv = folder(); srv.doc = undefined; p = await page(srv);
    eq("단일: 처음", p.reqs, [VIEW]);
    srv.version = 2; srv.html = "SAVED";
    await p.drop();
    eq("단일: 복구 요청", p.reqs, [VIEW]);
    eq("단일: 본문·목록", [p.cur.html, p.files, p.nav], ["SAVED", null, null]);
    srv.mode = "gone"; await p.retry(); await p.drop();
    eq("단일: 표시 없는 404 는 끝남", [p.ended, p.reqs], [[""], [VIEW]]);

    process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "RECOVERY OK");
  })().catch(e => process.stdout.write("FAIL " + e.stack));
