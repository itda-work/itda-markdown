// itda-markdown-rs.js — 브라우저용 렌더 입구의 Rust 판(crates/wasm)을 올리는 받침이자 로더. Go 판의 로더(itda-markdown.js)와 겉모습이
// 같다: ItdaMarkdownLoader.load·wrap·checkOpts 와 전역 itdaMarkdown. 아직 뷰어는 Go 판을 쓴다 — 바꿔 끼울 때 그 파일을 이것으로 바꾼다.
// 페이지는 itda-markdown-bindgen.js(scripts/build-wasm-rs.sh 가 만든 이음매) → temml.min.js → 이 파일 순으로 올린 뒤
// ItdaMarkdownLoader.load({ wasm: "itda-markdown.wasm" }) 를 부른다.
//
//   ItdaMarkdownLoader.load(opts) → Promise<doc>   opts: { wasm(주소 — 기본 "itda-markdown.wasm"), fetch(기본 globalThis.fetch),
//                                              timeoutMs(Go 판과 맞추려고 받는다. 여기는 기다릴 것이 없어 쓰지 않는다) }
//   ItdaMarkdownLoader.wrap(itdaMarkdown) → doc         이미 올린 itdaMarkdown 을 감싼다
//   doc.render(src, opts) → View 객체          opts: { theme(글자), allowRemoteImages(참거짓), dropNotes(참거짓),
//                                              folderMeta([{rel(글자), yaml(글자), err(글자)}] — 폴더 _metadata.yml, 먼 폴더 →
//                                              가까운 폴더 순. 항목의 키도 이 셋뿐이고 rel 은 빠질 수 없다) } — 생략 가능
//   doc.themes() → [ThemeInfo]
//   doc.themeCSS(name, opts) → 글자 | null      opts: { unscoped(참거짓) }. 없는 테마 이름이면 null
//   doc.version → {commit, go}                 go 는 wasm 을 만든 컴파일러의 판이다(이름은 Go 판에서 왔다)
//
// 옵션 오류는 throw 한다(TypeError): 객체가 아닌 옵션, 모르는 키, 꼴이 틀린 값, 글자가 아닌 원문·테마 이름. 전역 itdaMarkdown 자신은
// 던지지 않는다 — render 는 View 의 error 칸, themes 는 "[]", themeCSS 는 null 이고, 옵션으로 JSON 글도 받는다.
//
// 렌더하다 wasm 이 죽으면(panic·스택 넘침) 그 부름만 위의 꼴로 실패한다. 죽은 인스턴스는 버리고 다음 부름에 새로 만든다.
//
// 이 파일은 네트워크로 문서를 보내지 않는다. 쓰는 요청은 wasm 받기(GET) 하나다.
(function (g) {
  "use strict";

  const RENDER_KEYS = { theme: "string", allowRemoteImages: "boolean", dropNotes: "boolean", folderMeta: "folderMeta" };
  const FOLDER_META_KEYS = { rel: "string", yaml: "string", err: "string" };
  const CSS_KEYS = { unscoped: "boolean" };
  const LOAD_KEYS = { wasm: "string", fetch: "function", timeoutMs: "number" };

  // checkOpts 는 옵션 객체를 본다 — 없으면(undefined·null) 빈 객체, 틀리면 TypeError.
  function checkOpts(where, opts, keys) {
    if (opts === undefined || opts === null) return {};
    if (typeof opts !== "object" || Array.isArray(opts)) throw new TypeError(where + ": 옵션은 객체다(받은 것: " + (Array.isArray(opts) ? "array" : typeof opts) + ")");
    const out = {};
    for (const k of Object.keys(opts)) {
      if (!Object.prototype.hasOwnProperty.call(keys, k)) throw new TypeError(where + ": 모르는 옵션 " + JSON.stringify(k));
      const v = opts[k];
      if (v === undefined) continue;
      if (keys[k] === "folderMeta") { out[k] = checkFolderMeta(where, v); continue; }
      if (typeof v !== keys[k]) throw new TypeError(where + ": 옵션 " + k + " 은 " + keys[k] + " 이다(받은 것: " + typeof v + ")");
      out[k] = v;
    }
    return out;
  }

  // checkFolderMeta 는 render 의 folderMeta 를 본다 — 배열이고, 항목은 rel(글자, 꼭)·yaml·err(글자)만 가진 객체다. 받은 순서 그대로 넘긴다.
  function checkFolderMeta(where, v) {
    if (!Array.isArray(v)) throw new TypeError(where + ": 옵션 folderMeta 는 배열이다(받은 것: " + typeof v + ")");
    return v.map((f, i) => {
      const at = where + ": folderMeta[" + i + "]";
      const o = checkOpts(at, f, FOLDER_META_KEYS);
      if (f === null || f === undefined || typeof o.rel !== "string") throw new TypeError(at + ": rel 이 없다");
      return o;
    });
  }

  function wrap(raw) {
    if (!raw || typeof raw.render !== "function" || typeof raw.themes !== "function" || typeof raw.themeCSS !== "function") {
      throw new TypeError("itdaMarkdown 이 아님(render·themes·themeCSS 가 없음)");
    }
    return {
      render(src, opts) {
        if (typeof src !== "string") throw new TypeError("render: 원문은 문자열이다(받은 것: " + typeof src + ")");
        const o = checkOpts("render", opts, RENDER_KEYS);
        return JSON.parse(raw.render(src, JSON.stringify(o)));
      },
      themes() { return JSON.parse(raw.themes()); },
      themeCSS(name, opts) {
        if (typeof name !== "string") throw new TypeError("themeCSS: 테마 이름은 문자열이다(받은 것: " + typeof name + ")");
        const o = checkOpts("themeCSS", opts, CSS_KEYS);
        const css = raw.themeCSS(name, JSON.stringify(o));
        return typeof css === "string" ? css : null;
      },
      version: raw.version,
    };
  }

  // message 는 던져진 것의 글이다. 글로 바꾸는 것마저 던지는 값이면 Go 판처럼 "<undefined>" 다
  function message(e) {
    try {
      const m = e && e.message;
      return typeof m === "string" ? m : String(e);
    } catch (_) { return "<undefined>"; }
  }

  // optsText 는 전역 itdaMarkdown 이 받은 옵션을 JSON 글로 바꾼다. 없음·undefined·null 이면 undefined 다.
  function optsText(opts) {
    if (opts === undefined || opts === null) return undefined;
    if (typeof opts === "string") return opts;
    if (typeof opts !== "object") throw new Error("옵션은 객체나 JSON 문자열이다(받은 것: " + typeof opts + ")");
    let s;
    // toJSON·순환 참조가 던진 것. Go 판의 문구다
    try { s = JSON.stringify(opts); } catch (e) { throw new Error("렌더하지 못함: JavaScript error: " + message(e)); }
    return s === undefined ? "<undefined>" : s; // toJSON 이 아무것도 내지 않은 객체 — JSON 이 아니라 읽기에서 거부된다
  }

  // api 는 전역 itdaMarkdown 이 될 것이다. bindgen 은 module 로 만든 살아 있는 인스턴스다.
  function api(bindgen, module) {
    let live = bindgen;
    // use 는 f 를 살아 있는 인스턴스로 부른다. 죽으면 그 인스턴스를 버리고 던진다.
    const use = f => {
      if (!live) {
        const fresh = g.ItdaMarkdownBindgen();
        fresh.initSync({ module });
        live = fresh;
      }
      try { return f(live); } catch (e) { live = null; throw e; }
    };
    // rising 은 View 의 렌더 시각(version)이 앞에 낸 것보다 크게 한다. 인스턴스 안에서는 wasm 이 그렇게 하지만, 새로 만들면 그 기억이
    // 사라져 시계가 굵은 브라우저에서 되돌아갈 수 있다. 1000 은 wasm 과 같은 걸음이다(crates/page/src/render.rs). 오류 View 의 0 은 둔다.
    // View JSON 을 풀지 않고 theme_rev 바로 앞의 수만 본다
    let last = 0;
    const rising = view => {
      const end = view.lastIndexOf(',"theme_rev":'), at = view.lastIndexOf(":", end) + 1;
      const v = Number(view.slice(at, end));
      if (v === 0) return view;
      if (v > last) { last = v; return view; }
      last += 1000;
      return view.slice(0, at) + last + view.slice(end);
    };
    // 까닭을 담은 View. 새 인스턴스도 만들지 못하면 화면이 읽는 칸만 채운다
    const failed = why => {
      try { return use(w => w.error_view(why)); } catch (e) {
        return JSON.stringify({ html: "", themes: null, toc: null, warnings: [], version: 0, error: why });
      }
    };
    return {
      render(src, opts) {
        if (typeof src !== "string") return failed("첫 인자는 원문 문자열이다");
        let o;
        try { o = optsText(opts); } catch (e) { return failed(message(e)); }
        try { return rising(use(w => w.render(src, o))); } catch (e) { return failed("렌더하지 못함: " + message(e)); }
      },
      themes() {
        try { return use(w => w.themes()); } catch (e) { return "[]"; }
      },
      themeCSS(name, opts) {
        if (typeof name !== "string") return null;
        try {
          const o = optsText(opts), css = use(w => w.theme_css(name, o));
          return css === undefined ? null : css;
        } catch (e) { return null; }
      },
      version: { commit: live.commit(), go: live.toolchain() },
    };
  }

  // load 는 wasm 을 받아 올리고 전역 itdaMarkdown 을 둔 뒤 감싸 돌려준다. 이음매(전역 ItdaMarkdownBindgen)가 먼저 올라 있어야 한다.
  // 서버가 application/wasm 으로 내면 compileStreaming, 아니면 바이트를 다 받아 compile 한다. 컴파일한 모듈은 쥐고 있다가 다시 만들 때 쓴다.
  async function load(opts) {
    const o = checkOpts("load", opts, LOAD_KEYS);
    const url = o.wasm || "itda-markdown.wasm";
    const fetchFn = o.fetch || g.fetch;
    if (typeof g.ItdaMarkdownBindgen !== "function") throw new Error("itda-markdown-bindgen.js 를 먼저 올려야 한다(전역 ItdaMarkdownBindgen 이 없음)");
    if (typeof fetchFn !== "function") throw new Error("fetch 가 없음");
    const r = await fetchFn(url);
    if (!r || !r.ok) throw new Error("wasm 을 받지 못함: " + url + " (" + (r ? r.status : "응답 없음") + ")");
    const type = r.headers && typeof r.headers.get === "function" ? String(r.headers.get("content-type") || "") : "";
    const streaming = typeof WebAssembly.compileStreaming === "function" && /^application\/wasm\b/i.test(type);
    const module = streaming ? await WebAssembly.compileStreaming(r) : await WebAssembly.compile(await r.arrayBuffer());
    const bindgen = g.ItdaMarkdownBindgen();
    await bindgen({ module_or_path: module });
    g.itdaMarkdown = api(bindgen, module);
    return wrap(g.itdaMarkdown);
  }

  g.ItdaMarkdownLoader = { load, wrap, checkOpts };
})(globalThis);
