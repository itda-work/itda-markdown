// 슬라이드 노트 판의 여닫기(share.js notesPop)를 가짜 DOM 으로 돌린다: 단추 토글, 바깥 누름·Esc·초점 이탈. web/ 에서 돌린다(crates/web/tests/share.rs).
  const fs = require("fs"), vm = require("vm");
  const ctx = { console }; ctx.window = ctx; vm.createContext(ctx);
  for (const f of ["pager.js", "slides.js", "share.js"]) vm.runInContext(fs.readFileSync(f, "utf8"), ctx);
  const S = ctx.window.ItdaShare, bad = [];
  const eq = (name, got, want) => { const a = JSON.stringify(got), b = JSON.stringify(want); if (a !== b) bad.push(name + ": " + a + " ≠ " + b); };
  // 가짜 요소: 부모 사슬로 contains, 사건 목록, 속성, class
  const el = (name, parent) => { const ls = {}, attrs = {}, cls = new Set();
    const e = { name, parent, hidden: false, ls, focused: 0,
      contains: t => { for (let x = t; x; x = x.parent) if (x === e) return true; return false; },
      addEventListener: (k, f) => { (ls[k] = ls[k] || []).push(f); },
      setAttribute: (k, v) => { attrs[k] = String(v); }, getAttribute: k => k in attrs ? attrs[k] : null,
      classList: { toggle: (c, on) => { if (on) cls.add(c); else cls.delete(c); }, has: c => cls.has(c) },
      focus: () => { e.focused++; } };
    return e; };
  const doc = { cap: {}, addEventListener: (k, f, c) => { if (c === true) (doc.cap[k] = doc.cap[k] || []).push(f); else bad.push("문서 사건 " + k + " 을 캡처가 아니게 담") } };
  const bar = el("bar"), sw = el("switch", bar), btn = el("btn", sw), icon = el("icon", btn), pop = el("pop", sw), right = el("right", pop), aplus = el("aplus", pop), other = el("other", bar);
  const ev = (target, extra) => Object.assign({ target, stopped: 0, prevented: 0, stopPropagation() { this.stopped++; }, preventDefault() { this.prevented++; } }, extra || {});
  // 누름: 문서 캡처 pointerdown → 단추면 click(target 이 단추 안)
  const press = t => { const p = ev(t); for (const f of doc.cap.pointerdown || []) f(p); if (btn.contains(t)) for (const f of btn.ls.click || []) f(ev(t)); return p; };
  const key = (k, extra) => { const e = ev(other, Object.assign({ key: k }, extra)); for (const f of doc.cap.keydown || []) f(e); return e; };
  // focusout 은 올라간다(bubbles) — 떠나는 요소에서 조상 사슬로
  const blur = (from, to) => { const e = ev(from, { relatedTarget: to }); for (let x = from; x; x = x.parent) for (const f of x.ls.focusout || []) f(e); };
  const st = () => ({ open: p.isOpen(), hidden: pop.hidden, exp: btn.getAttribute("aria-expanded") });
  const OPEN = { open: true, hidden: false, exp: "true" }, SHUT = { open: false, hidden: true, exp: "false" };
  const p = S.notesPop({ doc, btn, pop });
  eq("처음은 닫힘", st(), SHUT);
  press(btn); eq("단추 누름 → 열림", st(), OPEN);
  press(icon); eq("단추 안 아이콘 누름 → 닫힘(토글)", st(), SHUT);
  press(btn);
  press(right); press(aplus); press(right); eq("판 안 위치·글자 단추를 여러 번 눌러도 열린 채", st(), OPEN);
  const out = press(other); eq("바깥 누름 → 닫힘", st(), SHUT);
  eq("바깥 누름 사건을 막지 않음(다른 메뉴도 같은 사건으로 닫힌다)", [out.stopped, out.prevented], [0, 0]);
  const shutEsc = key("Escape"); eq("닫혔을 때 Esc 는 흘려보냄", [shutEsc.stopped, shutEsc.prevented, st()], [0, 0, SHUT]);
  press(btn); const f0 = btn.focused;
  const comp = key("Escape", { isComposing: true }); eq("조합 중 Esc 는 그대로", [comp.stopped, st()], [0, OPEN]);
  const other1 = key("ArrowDown"); eq("다른 키는 흘려보냄", [other1.stopped, st()], [0, OPEN]);
  const esc = key("Escape"); eq("열렸을 때 Esc → 닫고 막고 단추로 초점", [st(), esc.stopped, esc.prevented, btn.focused - f0], [SHUT, 1, 1, 1]);
  for (const [name, k, mods] of [["F5", "F5", {}], ["⌘+Shift+Enter", "Enter", { shiftKey: true, metaKey: true }], ["Ctrl+Shift+Enter", "Enter", { shiftKey: true, ctrlKey: true }]]) {
    press(btn); const f1 = btn.focused;
    const k1 = key(k, mods); eq("발표로 들어가는 키 " + name + " → 닫고 흘려보냄(초점 그대로)", [st(), k1.stopped, k1.prevented, btn.focused - f1], [SHUT, 0, 0, 0]);
  }
  press(btn); const se = key("Enter", { shiftKey: true }); eq("Shift+Enter 만은 그대로", [se.stopped, st()], [0, OPEN]); press(btn);
  press(btn);
  blur(btn, right); eq("초점이 단추 → 판 안: 열린 채", st(), OPEN);
  blur(right, aplus); eq("초점이 판 안에서 옮김: 열린 채", st(), OPEN);
  blur(aplus, null); eq("초점 상대가 없음(창 밖 등): 열린 채 — 바깥 누름이 닫는다", st(), OPEN);
  blur(aplus, other); eq("초점이 판 밖으로 → 닫힘", st(), SHUT);
  press(btn); blur(btn, other); eq("초점이 단추에서 밖으로 → 닫힘", st(), SHUT);
  press(btn); p.set(false); eq("set(false) — 막대를 숨길 때 닫힘(초점은 그대로)", [st(), btn.focused - f0], [SHUT, 1]);
  eq("여닫기는 단추의 .on 을 건드리지 않음", btn.classList.has("on"), false);
  btn.classList.toggle("on", true); press(btn); press(btn); eq("켜진 표시는 여닫아도 남음", btn.classList.has("on"), true);
  process.stdout.write(bad.length ? "FAIL " + bad.join("; ") : "NOTESPOP OK");
