// 낮은 보기 영역(폰 가로)의 슬라이드 맞춤(slideFit). 환경 변수: SRC_FILE(share.js). crates/web/tests/share.rs 가 돌린다.
  const vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  vm.runInContext(require("fs").readFileSync(process.env.SRC_FILE, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const near = (a, b) => Math.abs(a - b) < 1e-9;
  // 폰 가로: 보기 844×345 — 너비를 여백 없이(844/960)
  let f = S.slideFit(844, 345, 960, 540, 56);
  if (!near(f.z, 844 / 960) || f.gutter !== 0) bad.push("폰 가로 " + JSON.stringify(f));
  // 문턱 바로 위는 둘 다 맞춤(⑥) — 높이가 묶는다
  const h = S.SHORT_VIEW_H;
  f = S.slideFit(1400, h, 960, 540, 56);
  if (!near(f.z, S.slideZoom(1400, h, 960, 540, 56)) || f.gutter !== 56) bad.push("문턱 " + JSON.stringify(f));
  // 상한 1.6·하한 0.2 는 낮은 영역에서도 지킨다
  f = S.slideFit(4000, 300, 960, 540, 56);
  if (f.z !== 1.6) bad.push("상한 " + f.z);
  f = S.slideFit(100, 300, 960, 540, 16);
  if (f.z !== 0.2) bad.push("하한 " + f.z);
  process.stdout.write(bad.length ? "FIT FAIL " + bad.join(" / ") : "FIT OK");
