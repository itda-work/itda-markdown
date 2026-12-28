// 폴더 공유의 부품: 처음 보기 꼴, 상대 링크 풀기(docLink), 목록 그리기(fileTreeHTML), 목록 요청, 문서 부재. web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const eq = (name, got, want) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) bad.push(name + ": " + a + " ≠ " + b); };
  eq("필드 없음", S.initialLook("", "", undefined), "");
  eq("서버 값", S.initialLook("", "", "flow"), "flow");
  eq("사람이 고른 꼴", S.initialLook("", "doc", "flow"), "doc");
  eq("이미 정해짐", S.initialLook("slides", "doc", "flow"), "slides");
  eq("모르는 값", S.initialLook("", "x", "y"), "");
  eq("폭으로 고름은 그대로", S.lookFor({}, 500, S.initialLook("", "", undefined)), "flow");
  eq("look 이 폭을 이김", S.lookFor({}, 500, S.initialLook("", "", "doc")), "doc");
  const docs = ["README.md", "a/b.md", "a/다른 문서.md", "c.md", "\u1112\u1161\u11ab.md"];
  eq("같은 폴더", S.docLink("b.md", "a/x.md", docs), { doc: "a/b.md", hash: "" });
  eq("위 폴더", S.docLink("../c.md#머리", "a/x.md", docs), { doc: "c.md", hash: "#머리" });
  eq("퍼센트 꼴", S.docLink("%EB%8B%A4%EB%A5%B8%20%EB%AC%B8%EC%84%9C.md", "a/x.md", docs), { doc: "a/다른 문서.md", hash: "" });
  eq("NFC 링크 → NFD 파일", S.docLink("한.md", "README.md", docs), { doc: "\u1112\u1161\u11ab.md", hash: "" });
  eq("폴더 밖", S.docLink("../../c.md", "a/x.md", docs), null);
  eq("뿌리에서 위로", S.docLink("../c.md", "README.md", docs), null);
  eq("절대", S.docLink("/c.md", "a/x.md", docs), null);
  eq("스킴", S.docLink("file:///c.md", "a/x.md", docs), null);
  eq("목록에 없음", S.docLink("없음.md", "a/x.md", docs), null);
  eq("md 가 아닌 파일", S.docLink("c.pdf", "README.md", docs), null);
  eq("풀 수 없는 꼴", S.docLink("%E0%A4%A.md", "README.md", docs), null);
  eq("숨김 경로는 목록에 없다", S.docLink(".git/x.md", "README.md", docs), null);
  const html = S.fileTreeHTML(["z.md", "d/<b>.md"], "d/<b>.md");
  eq("이스케이프·현재 문서", html, '<ul><li><a href="?doc=z.md">z.md</a></li><li><span class="dir">d</span><ul><li><a href="?doc=d%2F%3Cb%3E.md" class="on" aria-current="page">&lt;b&gt;.md</a></li></ul></li></ul>');
  // 목록이 없으면 요소를 만들지도 넣지도 않는다
  let made = 0, put = 0, gone = 0;
  const doc = { createElement() { made++; return { setAttribute() {} }; } };
  const side = { firstChild: null, insertBefore() { put++; }, querySelector() { return null; } };
  eq("없음", S.mountFiles(doc, side, null), null);
  eq("빈 응답", S.mountFiles(doc, side, {}), null);
  eq("DOM 그대로", [made, put], [0, 0]);
  S.mountFiles(doc, { firstChild: null, insertBefore() { put++; }, querySelector() { return { remove() { gone++; } }; } }, null);
  eq("끝나면 뗀다", gone, 1);
  eq("있으면 넣는다", S.mountFiles(doc, side, { docs: ["a.md"] }, "a.md").id, "side-files");
  eq("하나", [made, put], [1, 1]);
  // 목록 요청은 view 에 doc 이 있을 때만 — 단일 파일·문서 창은 files.json 을 부르지 않는다
  const run = async (view) => {
    const urls = []; let files = null, shown = 0, handlers = {}, nav = 0;
    const w = { sessionStorage: {}, location: {}, setTimeout: () => 0, clearTimeout() {}, addEventListener() {}, document: { addEventListener() {} },
      fetch: async (u) => { urls.push(u); return { ok: true, status: 200, json: async () => u.endsWith("files.json") ? { docs: ["a.md"], rev: 1 } : view }; },
      EventSource: class { constructor() {} addEventListener(n, f) { handlers[n] = f; } close() {} } };
    const link = { addEventListener() {}, setAttribute() {} };
    const api = { $: () => link, ended: () => false, current: () => null, show: async () => { shown++; }, failed() {}, themeFailed() {}, end() {}, hello() {}, slide() {}, pos() {}, redraw() {}, files: d => { files = d; }, nav: () => { nav++; } };
    S.hostSource("/b", w).attach(api).start();
    await new Promise(r => setImmediate(r));
    await new Promise(r => setImmediate(r));
    return { urls, files, shown, handlers, nav };
  };
  (async () => {
    const one = await run({ version: 1, theme: "t", html: "" });
    eq("단일: 요청", one.urls, ["/b/view.json"]);
    eq("단일: 목록 없음", [one.files, one.nav], [null, 0]);
    const many = await run({ version: 1, theme: "t", html: "", doc: "a.md" });
    eq("폴더: 요청", many.urls, ["/b/view.json", "/b/files.json"]);
    eq("폴더: 목록", [many.files && many.files.docs, many.nav], [["a.md"], 1]);
    many.handlers.files({});
    await new Promise(r => setImmediate(r));
    await new Promise(r => setImmediate(r));
    eq("files 알림이면 다시 받음", many.urls.length, 3);
    // 문서 부재(표시 머리가 든 404)는 공유 끝이 아니다 — 오류 view 를 그리고 목록을 받는다. 표시가 없는 404 는 지금처럼 공유 끝
    const gone = async (head) => {
      const urls = []; let ended = 0, shown = null, files = null, timers = 0, es = null;
      const reply = { ok: false, status: 404, headers: { get: n => n === "X-Share-Doc" ? head : null }, json: async () => ({ version: 2, theme: "", error: "문서를 읽지 못했습니다", doc: "a.md" }) };
      const w = { sessionStorage: {}, location: {}, setTimeout: () => { timers++; return 1; }, clearTimeout() {}, addEventListener() {}, document: { addEventListener() {} },
        fetch: async (u) => { urls.push(u); return u.endsWith("files.json") ? { ok: true, status: 200, json: async () => ({ docs: ["b.md"], rev: 1 }) } : reply; },
        EventSource: class { constructor() { es = this; } addEventListener() {} close() {} } };
      const link = { addEventListener() {}, setAttribute() {} };
      const api = { $: () => link, ended: () => ended > 0, current: () => null, show: async v => { shown = v; }, failed() {}, themeFailed() {}, end() { ended++; }, hello() {}, slide() {}, pos() {}, redraw() {}, files: d => { files = d; }, nav() {} };
      S.hostSource("/b", w).attach(api).start();
      for (let i = 0; i < 6; i++) await new Promise(r => setImmediate(r));
      const first = ended;
      if (es && es.onerror) es.onerror(); // 스트림이 끊겨 살아 있나 묻는다
      for (let i = 0; i < 6; i++) await new Promise(r => setImmediate(r));
      return { first, ended, shown, files, timers };
    };
    const miss = await gone("missing");
    eq("부재: 끝나지 않음", [miss.first, miss.ended], [0, 0]);
    eq("부재: 오류 view", miss.shown && miss.shown.error, "문서를 읽지 못했습니다");
    eq("부재: 목록 남음", miss.files && miss.files.docs, ["b.md"]);
    eq("부재: 다시 붙기", miss.timers, 1);
    const over = await gone(null);
    eq("표시 없는 404 는 공유 끝", [over.first > 0, over.shown, over.files], [true, null, null]);
    eq("머리 없는 응답", S.docMissing({ status: 404 }), false);
    eq("200 은 부재가 아님", S.docMissing({ status: 200, headers: { get: () => "missing" } }), false);
    process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "FOLDER OK");
  })();
