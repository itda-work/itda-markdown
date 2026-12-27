// 쪽 나눔을 쪼개 하기(paginateSliced)와 여러 쪽에 걸친 목록의 어림(fit 의 over)을 실제 pager.js 로 돌린다(pager_test.go). 인자: pager.js 경로.
// 레이아웃 대역은 pager_leadin.cjs 와 같다: 높이는 data-h(이어진 조각 안이면 data-h-cont), 없으면 자식 높이의 합. 실제 배치에서 같은지는 호스트 앱이 본다.
"use strict";
const fs = require("fs");
const vm = require("vm");

let H = 100, clock = 0, laid = 0, scrolled = 0; // clock 은 부를 때마다 3ms 씩 간다, laid 는 재면서 배치한 블록 수다
const countOf = el => 1 + el.children.reduce((a, c) => a + countOf(c), 0);
class Text {
  constructor(t) { this.nodeType = 3; this.data = t; this.parentNode = null; }
  get textContent() { return this.data; }
  cloneNode() { return new Text(this.data); }
}
class Elem {
  constructor(tag) { this.nodeType = 1; this.tagName = tag.toUpperCase(); this.attrs = {}; this.childNodes = []; this.classes = new Set(); this.parentNode = null;
    const st = {}; st.setProperty = (k, v) => { st[k] = v; }; this.style = st; this.dataset = {}; }
  get localName() { return this.tagName.toLowerCase(); }
  get className() { return [...this.classes].join(" "); }
  set className(v) { this.classes = new Set(String(v).split(" ").filter(Boolean)); }
  get classList() { const s = this.classes; return { contains: c => s.has(c), add: c => s.add(c), remove: c => s.delete(c) }; }
  get children() { return this.childNodes.filter(c => c.nodeType === 1); }
  get firstChild() { return this.childNodes[0] || null; }
  get lastChild() { return this.childNodes[this.childNodes.length - 1] || null; }
  get lastElementChild() { const c = this.children; return c[c.length - 1] || null; }
  sib(d) { if (!this.parentNode) return null; const s = this.parentNode.children; return s[s.indexOf(this) + d] || null; }
  get previousElementSibling() { return this.sib(-1); }
  get nextElementSibling() { return this.sib(1); }
  get textContent() { return this.childNodes.map(c => c.textContent).join(""); }
  set textContent(t) { this.childNodes.forEach(c => { c.parentNode = null; }); this.childNodes = []; if (t) this.appendChild(new Text(t)); }
  getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  hasAttribute(k) { return k in this.attrs; }
  appendChild(c) { if (c.parentNode) c.parentNode.removeChild(c); this.childNodes.push(c); c.parentNode = this; return c; }
  append(...xs) { for (const x of xs) this.appendChild(typeof x === "string" ? new Text(x) : x); }
  removeChild(c) { const i = this.childNodes.indexOf(c); if (i < 0) throw new Error("removeChild: 자식 아님"); this.childNodes.splice(i, 1); c.parentNode = null; return c; }
  insertBefore(n, ref) { if (n.parentNode) n.parentNode.removeChild(n); const i = ref ? this.childNodes.indexOf(ref) : -1; this.childNodes.splice(i < 0 ? this.childNodes.length : i, 0, n); n.parentNode = this; return n; }
  remove() { if (this.parentNode) this.parentNode.removeChild(this); }
  cloneNode(deep) {
    const c = new Elem(this.tagName); c.attrs = { ...this.attrs }; c.classes = new Set(this.classes);
    if (deep) for (const x of this.childNodes) c.appendChild(x.cloneNode(true));
    return c;
  }
  // 선택자: 「.이름」「태그」「[속성]」 하나만 안다. 그 밖(공백·:scope·[a^=…])은 빈 목록 — 이 시험의 흐름에는 해당 요소가 없다.
  querySelectorAll(sel) {
    let m;
    const test = (m = /^\.([\w-]+)$/.exec(sel)) ? c => c.classes.has(m[1]) : (m = /^\[([\w-]+)\]$/.exec(sel)) ? c => c.hasAttribute(m[1]) :
      /^[a-z]+$/.test(sel) ? c => c.localName === sel : null;
    const out = [];
    if (!test) return out;
    const walk = n => { for (const c of n.children) { if (test(c)) out.push(c); walk(c); } };
    walk(this);
    return out;
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
  get clientHeight() { return this.classes.has("page-body") ? H : heightOf(this); }
  get firstElementChild() { return this.children[0] || null; }
  getBoundingClientRect() { if (this.parentNode && this.parentNode.classes.has("page-body")) laid += countOf(this); const top = topOf(this) + scrolled, h = heightOf(this); return { top, bottom: top + h, height: h, width: 100 }; }
}
function heightOf(el) {
  if (el.classes.has("page-body")) return H;
  if (el.hasAttribute("data-h-cont") && el.parentNode && el.parentNode.classes.has("cont")) return Number(el.getAttribute("data-h-cont"));
  if (el.hasAttribute("data-h")) return Number(el.getAttribute("data-h"));
  return el.children.reduce((a, c) => a + heightOf(c), 0);
}
function topOf(el) {
  const p = el.parentNode;
  if (!p || el.classes.has("page-body")) return 0;
  let t = p.classes.has("page-body") ? 0 : topOf(p);
  for (const s of p.children) { if (s === el) break; t += heightOf(s); }
  return t;
}

const ctx = { console, MessageChannel, performance: { now: () => clock += 3 }, document: { createElement: t => new Elem(t), createTextNode: t => new Text(t) },
  getComputedStyle: () => ({ lineHeight: "10", fontSize: "8", paddingTop: "0", paddingBottom: "0", borderTopWidth: "0", borderBottomWidth: "0" }) };
ctx.window = ctx;
vm.createContext(ctx);
vm.runInContext(fs.readFileSync(process.argv[2], "utf8"), ctx);
const P = ctx.window.ItdaPager;

let cases = 0, failed = 0;
function ok(name, cond, detail) { cases++; if (!cond) { failed++; console.log("실패 " + name + " — " + JSON.stringify(detail)); } }

const LI = (h, id, hc) => { const e = new Elem("li"); e.setAttribute("data-h", h); e.setAttribute("data-id", id); if (hc) e.setAttribute("data-h-cont", hc); e.appendChild(new Elem("div")); return e; };
const list = (n, h, hc) => { const ol = new Elem("ol"); for (let i = 0; i < n; i++) ol.appendChild(LI(h, "i" + i, hc)); return ol; };
const nest = (n, h) => { const s = new Elem("section"), v = s.appendChild(new Elem("nav")); v.appendChild(list(n, h)); return s; };
const flowOf = blocks => { const f = new Elem("div"); for (const b of blocks) f.appendChild(b); return f; };
const doc = k => { const out = []; for (let i = 0; i < 12; i++) { const p = new Elem("div"); p.setAttribute("data-h", 17 + (i * k) % 40); p.setAttribute("data-id", "p" + k + "-" + i); out.push(p); } out.push(list(30 + k, 7)); return flowOf(out); };
const dump = root => root.children.map(pg => { const out = []; const walk = n => { for (const c of n.children) { if (c.hasAttribute("data-id")) out.push(c.getAttribute("data-id")); walk(c); } }; walk(pg); return out.join(" ") + "|" + pg.children[1].children.map(c => c.tagName + "." + c.className + (c.getAttribute("start") || "")).join(" "); });
const whole = f => { const root = new Elem("div"), r = P.paginate(f, root, {}); return { pages: dump(root), r }; };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

(async () => {
  // 1. 쪼개 나눠도 쪽이 같고, 쉬는 사이 다른 나눔(쪼갠 것 하나·한 번에 하는 것 하나)이 끼어도 섞이지 않는다
  const want = [whole(doc(3)), whole(doc(7)), whole(doc(5))];
  const ra = new Elem("div"), rb = new Elem("div");
  let mid = null;
  const a = P.paginateSliced(doc(3), ra, {}, { budget: 8, stop: () => { if (!mid) mid = whole(doc(5)); return false; } });
  const b = P.paginateSliced(doc(7), rb, {}, { budget: () => 20 });
  const [x, y] = await Promise.all([a, b]);
  ok("1 쪼갠 쪽 = 한 번에 나눈 쪽", same(dump(ra), want[0].pages) && same(dump(rb), want[1].pages), { got: dump(ra), want: want[0].pages });
  ok("1 사이에 낀 한 번에 나누기도 같다", mid && same(mid.pages, want[2].pages), mid);
  ok("1 정말 여러 번 쉬었다", x.slices > 5 && y.slices > 3 && x.slices > y.slices, [x.slices, y.slices]);
  ok("1 돌려주는 값", x.pages === want[0].r.pages && x.contentPages === want[0].r.contentPages && x.overflow === 0 && x.longest > 0, x);
  // 쉬는 사이 창이 굴러 화면 좌표가 옮겨 가도 쪽이 같다
  let turn = 0;
  const rs = new Elem("div");
  await P.paginateSliced(doc(3), rs, {}, { budget: 8, stop: () => { scrolled = ++turn % 3 * -30; return false; } });
  scrolled = 0;
  ok("1 쉬는 사이 창이 굴러도 같다", turn > 5 && same(dump(rs), want[0].pages), { got: dump(rs), want: want[0].pages });
  // 2. 그만두기
  let n = 0;
  const r = await P.paginateSliced(doc(3), new Elem("div"), {}, { stop: () => ++n > 2 });
  ok("2 stop 이 참이면 null", r === null && n === 3, [r, n]);
  // 3. 여러 쪽에 걸친 목록(겹 셋 — 목차와 같은 꼴): 항목이 빠짐없이 차례대로 있고, 배치하는 양이 쪽 수의 제곱으로 늘지 않는다
  const cost = k => { laid = 0; const w = whole(flowOf([nest(k, 10)])); return { laid, w }; };
  const c1 = cost(60), c2 = cost(120);
  const ids = w => w.pages.map(p => p.split("|")[0]).join(" ").split(" ").filter((v, i, all) => v !== all[i - 1]);
  ok("3 항목 유실·중복 없음", same(ids(c2.w), Array.from({ length: 120 }, (_, i) => "i" + i)), ids(c2.w).length);
  ok("3 쪽마다 가득", c2.w.pages.length === 12, c2.w.pages.length);
  ok("3 항목이 두 배면 배치도 두 배쯤", c2.laid / c1.laid < 2.6, [c1.laid, c2.laid]);
  // 4. 어림이 크게 틀려(이어진 조각에서 항목이 낮아진다) 남은 것이 다 들어가면 통째로 넣는다 — 마지막 항목이 따로 밀리거나 잘린 표시가 붙지 않는다
  const w = whole(flowOf([list(60, 10, 1)]));
  ok("4 남은 전부가 둘째 쪽에", w.pages.length === 2 && w.pages[1].endsWith("|OL.cont11") && w.pages[1].includes("i59") && w.r.overflow === 0, w);
  console.log(`PAGERSLICED DONE cases=${cases} failed=${failed}`);
  process.exit(0); // 쉬는 데 쓰는 MessageChannel 이 열려 있어 node 가 스스로 끝나지 않는다
})();
