// 다시 붙기 간격: 잠시 닫힘 동안은 1·2·4·5·5초, 그 밖의 끊김은 1·2·4·8·16·30·30초다. retryNow 는 잠시 닫힘이 아니면 아무것도 하지 않는다.
// web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const eq = (name, got, want) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) bad.push(name + ": " + a + " ≠ " + b); };
  const settle = async () => { for (let i = 0; i < 8; i++) await new Promise(r => setImmediate(r)); };
  // run 은 가짜 스트림에 이은 connect 다 — ms 는 setTimeout 에 건 대기, opens 는 연 스트림 수
  const run = probe => {
    const r = { ms: [], fns: [], opens: 0, ended: [], seen: [] };
    r.c = S.connect("/b", { EventSource: class { constructor() { r.es = this; r.opens++; this.on = {}; } addEventListener(n, f) { this.on[n] = f; } close() {} },
      probe: async () => probe, setTimeout: (f, d) => { r.fns.push(f); r.ms.push(d); return r.fns.length; }, clearTimeout() {},
      onHello() {}, onEnded: x => r.ended.push(x), onPaused: s => r.seen.push(s) });
    r.next = async () => { r.fns[r.fns.length - 1](); r.es.onerror(); await settle(); };
    return r;
  };
  (async () => {
    eq("pauseBackoff", [0, 1, 2, 3, 4, 9].map(S.pauseBackoff), [1000, 2000, 4000, 5000, 5000, 5000]);
    eq("backoff 그대로", [0, 1, 2, 3, 4, 5, 6].map(S.backoff), [1000, 2000, 4000, 8000, 16000, 30000, 30000]);

    let r = run("ended");
    r.es.on.hello({ data: JSON.stringify({ keep: true }) });
    r.es.on.stop({ data: JSON.stringify({ reason: "paused" }) }); await settle();
    for (let k = 0; k < 4; k++) await r.next();
    eq("잠시 닫힘 간격", [r.ms, r.seen, r.ended], [[1000, 2000, 4000, 5000, 5000], ["closed"], []]);

    r = run("alive");
    r.es.on.hello({ data: JSON.stringify({}) });
    r.es.onerror(); await settle();
    for (let k = 0; k < 6; k++) await r.next();
    eq("잠시 닫힘 아님: 30초 상한", [r.ms, r.seen], [[1000, 2000, 4000, 8000, 16000, 30000, 30000], []]);
    const opens = r.opens;
    eq("잠시 닫힘 아님: retryNow 는 아무것도 안 함", [await r.c.retryNow(), r.opens], [false, opens]);

    r = run("ended");
    r.es.on.hello({ data: JSON.stringify({ keep: true }) });
    eq("붙어 있음: retryNow 는 아무것도 안 함", [await r.c.retryNow(), r.opens], [false, 1]);
    r.es.on.kick({}); await settle();
    eq("끝남: retryNow 는 아무것도 안 함", [await r.c.retryNow(), r.opens, r.ended], [false, 1, ["kicked"]]);

    // 붙는 중에 끝나면(kick) 기다리던 단추도 false 로 풀린다
    r = run("ended");
    r.es.on.hello({ data: JSON.stringify({ keep: true }) });
    r.es.on.stop({ data: JSON.stringify({ reason: "paused" }) }); await settle();
    const p = r.c.retryNow();
    r.es.on.kick({}); await settle();
    eq("붙는 중 끝남", [await p, r.ended, r.opens], [false, ["kicked"], 2]);

    process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "DELAY OK");
  })().catch(e => process.stdout.write("FAIL " + e.stack));
