// Go 판과 Rust 판의 wasm 을 한 node 안에 올려 같은 입력의 결과를 바이트까지 견준다(just rs-wasm-go). 렌더 시각(version)만 뺀다.
//   node compare.cjs <씨> <수> <wasm_exec.js> <Go 판 폴더> <Rust 판 폴더> <표본.jsonl…>
// 입력: 표본의 원문 모두, 지어낸 옵션 <수> 개(칸 이름·형·거듭된 칸·깨진 JSON), 글자가 아닌 인자들.
"use strict";
const fs = require("fs");
const path = require("path");
const { loadRust } = require("../../crates/wasm/tests/run.cjs");
const [seed, count, wasmExec, goDir, rustDir, ...samples] = process.argv.slice(2);

async function loadGo(dir) {
  require(path.resolve(wasmExec));
  const go = new globalThis.Go();
  const { instance } = await WebAssembly.instantiate(fs.readFileSync(path.join(dir, "itda-markdown.wasm")), go.importObject);
  go.run(instance); // main 은 끝나지 않는다
  while (!globalThis.itdaMarkdown) await new Promise(r => setTimeout(r, 5));
  return globalThis.itdaMarkdown;
}

// 씨가 같으면 같은 차례를 내는 수(mulberry32)
let state = Number(seed);
function random(n) {
  state = (state + 0x6d2b79f5) | 0;
  let t = Math.imul(state ^ (state >>> 15), 1 | state);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) % n;
}
const pick = list => list[random(list.length)];

const scalars = ['"mono"', '"없음"', '""', "true", "false", "null", "0", "-1.5e3", "[]", "{}", '"\\ud800"', '"\\u003c"', '"theme: spine"', '"theme: ["', "[1]", '{"rel":"a"}'];
const keys = ["theme", "allowRemoteImages", "dropNotes", "folderMeta", "unscoped", "THEME", "FolderMeta", "dropnoteſ", "thme", "", "a.b", "1", "folderMeta"];
const metaKeys = ["rel", "yaml", "err", "REL", "yml", "2", "a/b~c"];
const object = (names, value) => "{" + Array.from({ length: random(4) }, () => JSON.stringify(pick(names)) + pick([":", ": "]) + value()).join(pick([",", " ,\n"])) + "}";
const meta = () => (random(5) ? object(metaKeys, () => pick(scalars)) : pick(scalars));
const value = () => (random(3) ? pick(scalars) : "[" + Array.from({ length: random(4) }, meta).join(",") + "]");
function options() {
  let s = object(keys, value);
  if (!random(6)) s = pick([" ", "\n\t", "\ufeff", ""]) + s + pick([" ", "x", "{}", "\u00a0", "\n"]);
  if (!random(8)) { const at = random(s.length + 1); s = s.slice(0, at) + pick(["", "}", ",", '"', "\u0001", "é", "tru"]) + s.slice(at + random(3)); }
  return s;
}

// 글자·객체가 아닌 인자. 함수로 두어 부를 때마다 새로 만든다. bigint 는 Go 판이 「bad type flag」 로 죽는 자리라 뺀다
const odd = [
  () => [], () => [undefined], () => [null], () => [1, {}], () => [{}], () => ["본문", undefined], () => ["본문", null], () => ["본문", 5], () => ["본문", NaN],
  () => ["본문", true], () => ["본문", Symbol("x")], () => ["본문", () => 1], () => ["본문", []], () => ["본문", [1]], () => ["본문", new Map()],
  () => ["본문", new String('{"theme":"mono"}')], () => ["본문", { toJSON: () => undefined }], () => ["본문", { toJSON: () => 5 }],
  () => ["본문", { toJSON() { throw new Error("못 바꿈"); } }], () => ["본문", { toJSON() { throw Object.create(null); } }], () => { const o = {}; o.theme = o; return ["본문", o]; },
  () => ["짝 없는 \ud800 글자 \udfff\ud800", { theme: "mono\ud800" }], () => ["NUL \0 과 \ufeff", {}], () => ["\ufeff# 제목", {}], () => ["", {}], () => ["mono", { unscoped: true }],
];

const plain = s => (typeof s === "string" ? s.replace(/"version":\d+/, '"version":0') : s);

(async () => {
  const go = await loadGo(goDir);
  const rust = await loadRust(rustDir);
  if (go === rust) throw new Error("두 판이 같은 것이다");
  const counts = {}, bad = [];
  const compare = (kind, fn, args) => {
    counts[kind] = (counts[kind] || 0) + 1;
    const [a, b] = [go, rust].map(api => { try { return plain(api[fn](...args())); } catch (e) { return "던짐: " + e; } });
    if (a === b) return;
    const at = [...String(a)].findIndex((c, i) => c !== [...String(b).slice(0, String(a).length)][i]);
    const near = s => JSON.stringify([...String(s)].slice(Math.max(at - 60, 0), at + 160).join(""));
    bad.push(`${kind} ${fn}(${args().map(x => { try { return JSON.stringify(x); } catch { return String(x); } }).join(", ").slice(0, 300)})\n  Go   ${near(a)}\n  Rust ${near(b)}`);
  };
  const srcs = new Set();
  for (const f of samples) for (const l of fs.readFileSync(f, "utf8").trim().split("\n")) { const s = JSON.parse(l).args[0]; if (typeof s === "string") srcs.add(s); }
  const themes = JSON.parse(go.themes()).map(t => t.name);
  let i = 0;
  for (const s of srcs) {
    const o = { theme: i % 2 ? themes[(i >> 1) % themes.length] : "", dropNotes: i % 7 === 0, allowRemoteImages: i % 5 === 0 };
    compare("표본 원문", "render", () => [s, o]);
    i++;
  }
  for (let n = 0; n < Number(count); n++) {
    const o = options();
    compare("지어낸 옵션", "render", () => ["# 제목\n\n![](https://a.b/c.png)\n\n:::notes\n노트\n:::\n", o]);
    compare("지어낸 옵션", "themeCSS", () => [pick(["classic"]), o]);
  }
  for (const args of odd) { compare("이상한 인자", "render", args); compare("이상한 인자", "themeCSS", args); }
  compare("테마", "themes", () => []);
  for (const t of themes) for (const unscoped of [false, true]) compare("테마", "themeCSS", () => [t, { unscoped }]);
  console.log("견준 수:", JSON.stringify(counts), "다름:", bad.length);
  if (bad.length) { console.log(bad.slice(0, 15).join("\n")); process.exit(1); }
  process.exit(0);
})().catch(e => { console.error(e); process.exit(1); });
