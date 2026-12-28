// Rust 판 wasm 을 node 에서 돌린다(node.rs, porting/wasmcmp). 브라우저처럼 이음매 → temml.min.js → 로더를 전역 스크립트로 올리고, 사례마다
// 전역 itdaMarkdown 을 불러 결과를 적는다.
//   node run.cjs <itda-markdown.wasm 등이 든 폴더> <cases.jsonl> <out.jsonl>
//
// 사례 한 줄: {fn: "render"|"themes"|"themeCSS"|"version", args: […], temml?: 그 부름 동안의 globalThis.temml, fail?: 일부러 죽는 꼴,
//   opts?: args 뒤에 붙일 JSON 으로 적을 수 없는 옵션, now?: 그 부름 동안의 Date.now(), srcdoc?: 주소가 about:srcdoc 인 문서의 스크립트 안인 척}
// 결과 한 줄: {out: 돌려준 값, ms: 걸린 시간, thrown?: 던진 것}
"use strict";
const fs = require("fs");
const path = require("path");
const vm = require("vm");

// temml 의 꼴. var 로 만든 전역은 delete 되지 않아 값을 바꾼다
const temmlModes = {
  none: () => undefined,
  notFunc: () => ({ renderToString: 1 }),
  nonString: () => ({ renderToString: () => 42 }),
  throwString: () => ({ renderToString: () => { throw "Undefined control sequence: \\zzthrown"; } }),
  throwNumber: () => ({ renderToString: () => { throw 42; } }),
  throwBare: () => ({ renderToString: () => { throw Object.create(null); } }),
  throwError: () => ({ renderToString: () => { throw new Error("Temml loading"); } }),
  throwParse: () => ({ renderToString: () => { const e = new Error("ParseError: Undefined control sequence: \\zzparse"); e.name = "ParseError"; throw e; } }),
  throwGetter: () => ({ get renderToString() { throw new Error("읽지 못함"); } }),
};

// 글로 바꾸다 던지는 옵션
const optsModes = {
  throwBare: () => ({ toJSON() { throw Object.create(null); } }),
  throwMessage: () => ({ toJSON() { throw { get message() { throw Object.create(null); } }; } }),
  throwText: () => ({ toJSON() { throw "글"; } }),
};

// 이음매·Temml·로더를 올리고 itdaMarkdown 을 돌려준다.
async function loadRust(dir) {
  const script = name => vm.runInThisContext(fs.readFileSync(path.join(dir, name), "utf8"), { filename: name });
  ["itda-markdown-bindgen.js", "temml.min.js", "itda-markdown-rs.js"].forEach(script);
  const body = fs.readFileSync(path.join(dir, "itda-markdown.wasm"));
  const fetch = () => Promise.resolve(new Response(body, { headers: { "content-type": "application/wasm" } }));
  await globalThis.ItdaMarkdownLoader.load({ fetch });
  return globalThis.itdaMarkdown;
}

function call(api, c) {
  const { temml } = globalThis;
  if (c.temml) globalThis.temml = temmlModes[c.temml]();
  if (c.fail) globalThis.itdaMarkdownFail = c.fail;
  const { now } = Date;
  if (c.now) Date.now = () => c.now;
  if (c.srcdoc) Object.assign(globalThis, { document: { currentScript: { src: "" } }, location: { href: "about:srcdoc" } });
  const args = c.opts ? [...c.args, optsModes[c.opts]()] : c.args;
  const t0 = performance.now();
  const r = {};
  try {
    r.out = c.fn === "version" ? api.version : api[c.fn](...args);
  } catch (e) {
    r.thrown = String(e);
  }
  r.ms = performance.now() - t0;
  globalThis.temml = temml;
  delete globalThis.itdaMarkdownFail;
  Date.now = now;
  if (c.srcdoc) { delete globalThis.document; delete globalThis.location; }
  return r;
}

module.exports = { loadRust, call };

if (require.main === module) {
  const [dir, casesPath, outPath] = process.argv.slice(2);
  loadRust(dir).then(api => {
    const cases = fs.readFileSync(casesPath, "utf8").trim().split("\n");
    const out = fs.openSync(outPath, "w");
    for (const c of cases) fs.writeSync(out, JSON.stringify(call(api, JSON.parse(c))) + "\n");
  }).catch(e => { console.error(e); process.exit(1); });
}
