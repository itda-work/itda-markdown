// 슬라이드 이동 굴림(slideGlider): 다른 슬라이드로 옮길 때만 smooth 로 굴리고 그 밖은 바로 둔다. web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const eq = (name, got, want) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) bad.push(name + ": " + a + " ≠ " + b); };
  const v = { scrollTop: 100, calls: [], scrollTo(o) { this.calls.push(o); } };
  let reduced = false;
  const g = S.slideGlider(() => reduced), a = {}, b = {}, c = {};
  g.to(v, a, 50, true);
  eq("첫 맞추기: 바로", [v.calls, v.scrollTop], [[], 150]);
  g.to(v, a, 10, true);
  eq("같은 슬라이드: 바로", [v.calls, v.scrollTop], [[], 160]);
  g.to(v, b, 200, true);
  eq("다른 슬라이드: smooth", [v.calls, v.scrollTop], [[{ top: 360, behavior: "smooth" }], 160]);
  v.scrollTop = 250; // 굴리는 도중 — delta 는 지금 자리에서 잰 요소의 자리
  g.to(v, c, 300, true);
  eq("굴리는 도중 다음 슬라이드: 새 목표", v.calls[1], { top: 550, behavior: "smooth" });
  v.scrollTop = 400;
  g.to(v, c, 150, false);
  eq("재정렬: 바로 덮음", [v.calls.length, v.scrollTop], [2, 550]);
  g.to(v, a, -100, false);
  eq("재정렬(다른 요소): 바로", [v.calls.length, v.scrollTop], [2, 450]);
  reduced = true;
  g.to(v, b, 40, true);
  eq("줄인 움직임: 바로", [v.calls.length, v.scrollTop], [2, 490]);
  process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "GLIDE OK");
