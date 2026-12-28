// 재시도 경합: 늦은 probe A 도중 다시 붙기 → 새 스트림도 실패해 probe B → A·B 가 차례로 돌아와도 타이머는 하나, 스트림은 늘 하나다.
// web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const eq = (name, got, want) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) bad.push(name + ": " + a + " ≠ " + b); };
  const settle = async () => { for (let i = 0; i < 8; i++) await new Promise(r => setImmediate(r)); };
  // run 은 probe 의 답을 손으로 푸는 connect 다 — probes 는 미완료 probe 의 resolve, timers 는 clearTimeout 이 지우는 Map, streams 는 연 스트림
  const run = () => {
    const r = { streams: [], probes: [], timers: new Map(), id: 0, ended: [] };
    r.c = S.connect("/b", { EventSource: class { constructor() { r.streams.push(this); this.on = {}; } addEventListener(n, f) { this.on[n] = f; } close() { this.closed = true; } },
      probe: () => new Promise(res => r.probes.push(res)),
      setTimeout: (f, d) => { r.timers.set(++r.id, { f, d }); return r.id; }, clearTimeout: id => { r.timers.delete(id); },
      onHello() {}, onEnded: x => r.ended.push(x), onPaused() {} });
    r.last = () => r.streams[r.streams.length - 1];
    r.open = () => r.streams.filter(s => !s.closed).length;
    r.fire = async () => { const all = [...r.timers]; r.timers.clear(); for (const [, t] of all) t.f(); await settle(); };
    return r;
  };
  const race = async (name, first) => {
    const r = run();
    r.last().on.hello({ data: JSON.stringify({ keep: true }) });
    r.last().on.stop({ data: JSON.stringify({ reason: "paused" }) }); await settle(); // 1. probe A 미완료
    const A = r.probes.shift();
    let done = "pending";
    const p1 = first(r.c); if (p1) p1.then(v => { done = v; });          // 2. 새 스트림을 엶 — A 는 아직
    await settle();
    eq(name + ": 첫 시도 뒤 열린 스트림", [r.open(), r.streams.length], [1, 2]);
    r.last().onerror(); await settle();                                    // 3. probe B
    const B = r.probes.shift();
    A("ended"); await settle();                                            // 4. A 가 늦게 돌아옴 — 버린다
    eq(name + ": 지난 probe 는 타이머를 걸지 않고 Promise 를 풀지 않음", [r.timers.size, done], [0, "pending"]);
    B("ended"); await settle();
    eq(name + ": 타이머 하나·Promise false", [[...r.timers.values()].map(t => t.d), p1 ? done : false], [[1000], false]);
    const p2 = r.c.retryNow(); await settle();                             // 5. 다시 단추
    eq(name + ": 두 번째 단추 뒤 열린 스트림·남은 타이머", [r.open(), r.timers.size], [1, 0]);
    await r.fire();                                                        // 6. 남은 타이머(없어야 한다)
    eq(name + ": 남은 타이머 실행 뒤 열린 스트림", r.open(), 1);
    r.c.end();                                                             // 7.
    eq(name + ": end 뒤 열린 스트림·Promise", [r.open(), await p2, r.ended], [0, false, [""]]);
  };
  (async () => {
    await race("단추", c => c.retryNow());
    await race("online", c => { if (c.paused) c.wake(); return null; });

    // open 은 남은 스트림이 있으면 닫고 연다 — 붙는 중의 wake·단추는 새로 열지 않고, 지난 스트림의 이벤트는 버린다
    const r = run();
    r.last().on.hello({ data: JSON.stringify({ keep: true }) });
    r.last().on.stop({ data: JSON.stringify({ reason: "paused" }) }); await settle();
    r.probes.shift()("ended"); await settle();
    const old = r.c.retryNow(); r.c.wake(); await settle();
    eq("붙는 중: 스트림 하나", [r.open(), r.streams.length], [1, 2]);
    r.streams[0].onerror(); await settle();
    eq("닫힌 스트림의 오류는 버림", [r.probes.length, r.open()], [0, 1]);
    r.last().on.hello({ data: JSON.stringify({ keep: true }) }); await settle();
    eq("붙으면 true", [await old, r.c.state], [true, "open"]);

    process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "RACE OK");
  })().catch(e => process.stdout.write("FAIL " + e.stack));
