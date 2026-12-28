// 따라가기 중 YouTube 정지 문지기(ytFollowGate): 발표 슬라이드의 번호가 직전에 따라간 번호와 다를 때만 참이다. web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const g = ctx.window.ItdaShare.ytFollowGate();
  const got = [g(3, "slide"), g(3, "slide"), g(7, "pos"), g(3, "slide"), g(4, "slide"), g(3, "slide"), g(3, "pos"), g(3, "slide")];
  const want = [true, false, false, false, true, true, false, false];
  process.stdout.write(JSON.stringify(got) === JSON.stringify(want) ? "GATE OK" : "GATE FAIL " + JSON.stringify(got));
