// 정식 이름(Itda*)과 옛 이름(Hyve*)이 같은 객체인지, 탭 제목. web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const w = ctx.window, bad = [];
  for (const n of ["Pager", "Slides", "Share"]) {
    if (!w["Itda" + n] || typeof w["Itda" + n] !== "object") bad.push("Itda" + n + " 없음");
    if (w["Hyve" + n] !== w["Itda" + n]) bad.push("Hyve" + n + " 가 Itda" + n + " 와 다른 객체");
  }
  const S = w.ItdaShare;
  const eq = (name, got, want) => { if (got !== want) bad.push(name + ": " + JSON.stringify(got) + " ≠ " + JSON.stringify(want)); };
  eq("앱 이름", S.appName("Itda Hyve Docs"), "Itda Hyve Docs");
  eq("앞뒤 빈칸", S.appName("  앱  "), "앱");
  eq("채우지 않은 자리", S.appName("{{APP_NAME}}"), "");
  eq("빈 값", S.appName(""), "");
  eq("없음", S.appName(null), "");
  eq("제목 + 앱", S.docTitle("보고서", "Itda Hyve Docs"), "보고서 — Itda Hyve Docs");
  eq("제목만", S.docTitle("보고서", ""), "보고서");
  eq("고정 제목(뷰어)", S.docTitle("보고서", "앱", "itda-markdown 뷰어"), "itda-markdown 뷰어");
  eq("고정 제목 없음", S.docTitle("보고서", "앱", undefined), "보고서 — 앱");
  // 호스트 전역 물러서기(pick — hostPart·extInit 가 쓴다): 정식 이름 Itda* 먼저, 없으면 옛 이름 Hyve*
  const a = {}, b = {};
  eq("둘 다 → Itda", S.pick({ ItdaCodeCopy: a, HyveCodeCopy: b }, "CodeCopy"), a);
  eq("Hyve 만 → Hyve", S.pick({ HyveCodeCopy: b }, "CodeCopy"), b);
  eq("없음 → undefined", S.pick({}, "CodeCopy"), undefined);
  process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "NAMES OK");
