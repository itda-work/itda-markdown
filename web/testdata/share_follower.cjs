// 발표 꼴 따라가기의 화면 연결: share.js 의 fol 선언(DECL)을 소스 그대로 돌린다. follower 는 받은 선택을 돌려주는 가짜이고 followAction 은 진짜다.
// 환경 변수: SRC_FILE(share.js)·DECL. crates/web/tests/share.rs 가 돌린다.
  const vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  vm.runInContext(require("fs").readFileSync(process.env.SRC_FILE, "utf8"), ctx);
  const S = ctx.window.ItdaShare;
  const make = new Function("follower", "followAction", "state", "$", "window", "draw", "scrollToFollow", "paintLookSwitch",
    `${process.env.DECL}; return fol;`);
  function rig(view, look, chosen) {
    const r = { draws: 0, scrolls: 0 };
    r.state = { ended: false, look, view, chosen };
    const el = { hidden: true, textContent: "", classList: { remove() {} }, querySelectorAll: () => [] };
    r.fol = make(o => o, S.followAction, r.state, () => el, { innerWidth: 1200 },
      () => { r.draws++; }, () => { r.scrolls++; }, () => {});
    return r;
  }
  const bad = [];
  const doc = {}, slide = { slides: { present: true } };
  // 쪽 문서를 슬라이드 발표로 따라가면 슬라이드로 다시 그린다
  let r = rig(doc, "doc", "");
  r.fol.align(0, "slide", 0, "slides");
  if (r.state.chosen !== "slides" || r.draws !== 1) bad.push("슬라이드 발표 → chosen " + r.state.chosen + " · 그리기 " + r.draws);
  // 이미 슬라이드로 보고 있으면 다시 그리지 않고 번호로 맞춘다
  r = rig(doc, "slides", "slides");
  r.fol.align(0, "slide", 0, "slides");
  if (r.draws !== 0 || r.scrolls !== 1) bad.push("슬라이드 위 슬라이드 발표 → 그리기 " + r.draws + " · 맞춤 " + r.scrolls);
  // 슬라이드 문서를 슬라이드로 보던 중 풀리면 제 꼴 그대로라 다시 그리지 않는다
  r = rig(slide, "slides", "slides");
  r.fol.release();
  if (r.state.chosen !== "slides" || r.draws !== 0) bad.push("풀림 → chosen " + JSON.stringify(r.state.chosen) + " · 그리기 " + r.draws);
  process.stdout.write(bad.length ? "FOL FAIL " + bad.join(" / ") : "FOL OK");
