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
  // 너비 맞춤: 문턱 위에서 높이를 보지 않는다. 문턱 아래는 한 장 맞춤과 같다. 상한·하한도 지킨다
  f = S.slideFit(1180, 494, 1280, 720, 56, "width");
  if (!near(f.z, (1180 - 56) / 1280) || f.gutter !== 56) bad.push("너비 " + JSON.stringify(f));
  if (!(S.slideFit(1180, 494, 1280, 720, 56, "page").z < f.z)) bad.push("한 장이 너비보다 크다");
  if (S.slideFit(844, 345, 960, 540, 56, "width").z !== S.slideFit(844, 345, 960, 540, 56).z) bad.push("낮은 영역의 너비 맞춤");
  if (S.slideFit(4000, 900, 960, 540, 56, "width").z !== 1.6 || S.slideFit(100, 900, 960, 540, 16, "width").z !== 0.2) bad.push("너비의 상한·하한");
  // 기억: 없음·모르는 값은 한 장, 고르면 남고, 저장소가 던져도 메모리로 돈다
  const box = v => { const m = { v }; return { m, get: () => ({ getItem: () => m.v, setItem: (k, x) => { m.v = k + "=" + x; } }) }; };
  if (S.fitPrefs(box(null).get).mode !== "page" || S.fitPrefs(box("x").get).mode !== "page" || S.fitPrefs(box("width").get).mode !== "width") bad.push("기억 읽기");
  const kept = box(null), kp = S.fitPrefs(kept.get); kp.setMode("width");
  if (kp.mode !== "width" || kept.m.v !== "hs-slide-fit=width") bad.push("기억 쓰기 " + kept.m.v);
  const tp = S.fitPrefs(() => { throw new Error("막힘"); }); tp.setMode("width");
  if (tp.mode !== "width") bad.push("막힌 저장소");
  process.stdout.write(bad.length ? "FIT FAIL " + bad.join(" / ") : "FIT OK");
