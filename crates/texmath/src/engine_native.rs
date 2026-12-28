//! 네이티브 판의 엔진(Go 판 `temml.go`): 내장한 Temml 을 QuickJS(rquickjs)에서 돌린다.
//!
//! 실행기마다 전용 스레드를 둔다. QuickJS 는 만든 스레드에서만 쓸 수 있고, 네이티브 스택을 깊이만큼 쓴다 —
//! goja 는 스택 한도가 없어 `(` 4000개도 그리므로, 부르는 쪽의 스택 크기와 상관없이 큰 스택에서 돌려야 결과가 같다.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use rquickjs::function::Args;
use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Object, Persistent, Runtime, Value};

use crate::common::{classify_thrown, load_error, options_json};
use crate::{Code, Error};

/// 수식 하나의 시간 상한. QuickJS 가 되돌아 뛰거나 함수를 부르거나 정규식을 되짚을 때마다 가끔 시계를 본다.
const RENDER_TIMEOUT: Duration = Duration::from_secs(2);

/// JS 가 쓸 수 있는 스택. 상한 안의 가장 깊은 입력(`(` 4000개)이 최적화한 빌드에서 16MB 를 넘고 32MB 안이다.
/// 최적화하지 않은 빌드는 더 쓴다. 넘으면 죽지 않고 JS 의 RangeError(내부 오류)가 된다. 예약만 하고 쓴 만큼만 메모리를 차지한다.
const JS_STACK: usize = 128 << 20;
/// 스레드 스택에서 JS 스택 밖의 몫.
const STACK_MARGIN: usize = 4 << 20;

/// 쉬는 실행기를 이만큼까지 둔다. 넘으면 버린다.
const POOL_MAX: usize = 8;

const TEMML_SOURCE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../texmath/temml/temml.min.js"));

/// Go 판의 버그를 그대로 두는 자리: goja 에서는 Temml 의 토큰 정규식 가운데 서로게이트 짝을 받는 이 갈래가 맞지 않는다. 그래서
/// 수식에 😀·𝑥 같은 BMP 밖 글자를 쓰면 브라우저와 달리 문법 오류가 된다. QuickJS 는 규격대로 맞추므로 갈래를 빼고 올린다.
/// Go 판을 지운 뒤 빼지 않게 하면 고쳐진다.
const ASTRAL_BRANCH: &str = r"|[\ud800-\udbff][\udc00-\udfff]${Kr}*";

fn temml_source() -> String {
    debug_assert_eq!(TEMML_SOURCE.matches(ASTRAL_BRANCH).count(), 1, "Temml 이 바뀜");
    TEMML_SOURCE.replacen(ASTRAL_BRANCH, "", 1)
}

/// `renderToString` 을 부른다. 외톨이 서로게이트는 하나마다 U+FFFD 로 바꾼다(goja 의 글 꺼내기와 같다).
const RENDER_JS: &str = "((tex, opts) => String(temml.renderToString(tex, opts)).toWellFormed())";
/// 던진 값이 `ParseError` 면 그 message, 아니면 undefined.
const MESSAGE_JS: &str = "(e => e !== null && typeof e === 'object' && e.name === 'ParseError' \
     && typeof e.message === 'string' ? e.message.toWellFormed() : undefined)";

struct Job {
    tex: String,
    display: bool,
    timeout: Duration,
}

/// Temml 을 올린 JS 실행기 하나. 한 번에 한 수식만 돌린다. 버리면 스레드도 끝난다.
struct Engine {
    jobs: SyncSender<Job>,
    results: Receiver<Result<String, Error>>,
}

/// 쉬는 실행기. 처음 쓸 때 만든다 — 수식이 없는 문서는 값을 치르지 않는다.
static POOL: Mutex<Vec<Engine>> = Mutex::new(Vec::new());

/// TeX 를 Temml 로 MathML 문자열로 바꾼다. 한 수식이 `RENDER_TIMEOUT` 을 넘으면 멈춘다.
pub(crate) fn temml(tex: &str, display: bool) -> Result<String, Error> {
    let pooled = POOL.lock().unwrap_or_else(PoisonError::into_inner).pop();
    let engine = match pooled {
        Some(e) => e,
        None => Engine::new(temml_source())?,
    };
    // 예외를 내거나 멈춘 실행기는 다시 쓰지 않는다 — 상태가 온전한지 알 수 없다
    let out = engine.run(tex, display, RENDER_TIMEOUT)?;
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    if pool.len() < POOL_MAX {
        pool.push(engine);
    }
    Ok(out)
}

impl Engine {
    /// `source` 는 전역 `temml` 을 두는 스크립트다.
    fn new(source: impl Into<String>) -> Result<Self, Error> {
        let source = source.into();
        let (jobs, job_rx) = sync_channel(1);
        let (result_tx, results) = sync_channel(1);
        std::thread::Builder::new()
            .name("texmath".to_owned())
            .stack_size(JS_STACK + STACK_MARGIN)
            .spawn(move || work(&source, &job_rx, &result_tx))
            .map_err(load_error)?;
        let engine = Engine { jobs, results };
        engine.result()?; // 올리기가 끝났다는 빈 글
        Ok(engine)
    }

    fn run(&self, tex: &str, display: bool, timeout: Duration) -> Result<String, Error> {
        let job = Job { tex: tex.to_owned(), display, timeout };
        self.jobs.send(job).map_err(|_| load_error("실행기가 멈춤"))?;
        self.result()
    }

    fn result(&self) -> Result<String, Error> {
        self.results.recv().unwrap_or_else(|_| Err(load_error("실행기가 멈춤")))
    }
}

fn work(source: &str, jobs: &Receiver<Job>, results: &SyncSender<Result<String, Error>>) {
    let machine = match Machine::new(source) {
        Ok(m) => m,
        Err(e) => {
            let _ = results.send(Err(load_error(e)));
            return;
        }
    };
    let mut next = Ok(String::new());
    // 부르는 쪽이 실행기를 버리면 보내기나 받기가 실패해 끝난다
    while results.send(next).is_ok() {
        let Ok(job) = jobs.recv() else { return };
        next = machine.render(&job);
    }
}

/// 멈출 때와 멈췄는지.
#[derive(Default)]
struct Clock {
    deadline: Cell<Option<Instant>>,
    fired: Cell<bool>,
}

struct Machine {
    // 칸은 적은 차례로 버린다: 런타임이 살아 있을 때 값을 먼저 놓는다
    render: Persistent<Function<'static>>,
    message: Persistent<Function<'static>>,
    opts: [Persistent<Object<'static>>; 2], // [글 안, 블록]
    context: Context,
    clock: Rc<Clock>,
    _runtime: Runtime,
}

impl Machine {
    fn new(source: &str) -> Result<Self, String> {
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        let clock = Rc::new(Clock::default());
        let c = Rc::clone(&clock);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let over = c.deadline.get().is_some_and(|d| Instant::now() >= d);
            if over {
                c.fired.set(true);
            }
            over
        })));
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;
        let (render, message, opts) = context.with(|ctx| {
            limit_stack(&ctx);
            let load = || -> rquickjs::Result<_> {
                ctx.eval::<(), _>(source)?;
                let opts = |display| -> rquickjs::Result<_> {
                    let o: Object = ctx.eval(format!("({})", options_json(display)))?;
                    Ok(Persistent::save(&ctx, o))
                };
                Ok((
                    Persistent::save(&ctx, ctx.eval::<Function, _>(RENDER_JS)?),
                    Persistent::save(&ctx, ctx.eval::<Function, _>(MESSAGE_JS)?),
                    [opts(false)?, opts(true)?],
                ))
            };
            load().catch(&ctx).map_err(|e| e.to_string())
        })?;
        Ok(Machine { render, message, opts, context, clock, _runtime: runtime })
    }

    fn render(&self, job: &Job) -> Result<String, Error> {
        self.clock.fired.set(false);
        self.clock.deadline.set(Some(Instant::now() + job.timeout));
        let out = self.context.with(|ctx| self.call(&ctx, job));
        self.clock.deadline.set(None);
        if self.clock.fired.get() {
            return Err(Error::new(Code::Limit, "수식이 너무 오래 걸려 멈춤"));
        }
        out
    }

    fn call(&self, ctx: &Ctx<'_>, job: &Job) -> Result<String, Error> {
        let run = || -> rquickjs::Result<String> {
            let opts = self.opts[usize::from(job.display)].clone().restore(ctx)?;
            let mut args = Args::new(ctx.clone(), 2);
            args.push_arg(job.tex.as_str())?;
            args.push_arg(opts)?;
            self.render.clone().restore(ctx)?.call_arg(args)
        };
        run().catch(ctx).map_err(|e| {
            let thrown: Value = match e {
                CaughtError::Exception(e) => e.into_value(),
                CaughtError::Value(v) => v,
                CaughtError::Error(_) => return classify_thrown(None),
            };
            let message = || self.message.clone().restore(ctx)?.call::<_, Option<String>>((thrown,));
            classify_thrown(message().ok().flatten().as_deref())
        })
    }
}

/// JS 의 스택 한도를 `JS_STACK` 으로 둔다.
///
/// rquickjs 의 `set_max_stack_size` 는 16MiB 를 넘는 값을 「한도 없음」 으로 바꾼다(0.15 `runtime/raw.rs`). 그러면 끝없이 부르는
/// 스크립트가 스레드 스택을 넘쳐 프로세스가 죽으므로 QuickJS 의 함수를 바로 부른다.
#[allow(unsafe_code)]
fn limit_stack(ctx: &Ctx<'_>) {
    use rquickjs::qjs;
    // SAFETY: 살아 있는 컨텍스트의 런타임이고, 그 런타임을 가진 이 스레드에서 잠근 채(`Context::with`) 부른다.
    // 스레드 스택은 JS_STACK + STACK_MARGIN 이라 한도가 스택 안에 있다.
    unsafe { qjs::JS_SetMaxStackSize(qjs::JS_GetRuntime(ctx.as_raw().as_ptr()), JS_STACK as _) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(100);

    /// 끝나지 않는 스크립트를 끊고, 끊긴 까닭을 알린다. 상한보다 많이 늦지 않는다.
    #[test]
    fn timeout_interrupts() {
        for (what, src) in [
            ("빈 되풀이", "globalThis.temml = {renderToString() { for (;;); }}"),
            ("예외를 잡는 되풀이", "globalThis.temml = {renderToString() { for (;;) { try { for (;;); } catch {} } }}"),
            ("되짚는 정규식", "globalThis.temml = {renderToString() { return String(/^(a+)+$/.test('a'.repeat(40) + 'b')) }}"),
            (
                "서로 부르기",
                "globalThis.temml = {renderToString() { const f = n => n < 2 ? n : f(n - 1) + f(n - 2); return String(f(60)) }}",
            ),
        ] {
            let e = Engine::new(src).unwrap();
            let t = Instant::now();
            let err = e.run("x", false, SHORT).unwrap_err();
            assert_eq!((err.code, err.msg.as_str()), (Code::Limit, "수식이 너무 오래 걸려 멈춤"), "{what}");
            assert!(t.elapsed() >= SHORT && t.elapsed() < Duration::from_secs(5), "{what}: {:?}", t.elapsed());
        }
    }

    /// 제품의 상한(2초)과 Temml 로도 끊긴다. 상한이 지난 뒤의 다음 수식은 그려진다.
    #[test]
    fn timeout_in_temml() {
        let e = Engine::new(temml_source()).unwrap();
        let err = e.run(&"\\frac12".repeat(500), false, Duration::ZERO).unwrap_err();
        assert_eq!(err.code, Code::Limit);
        assert_eq!(RENDER_TIMEOUT, Duration::from_secs(2));
        assert!(temml("x", false).is_ok());
    }

    /// 끝없이 부르는 스크립트는 프로세스를 죽이지 않고 내부 오류가 된다.
    #[test]
    fn stack_overflow_is_error() {
        let e = Engine::new("globalThis.temml = {renderToString() { const f = () => f() + 1; return f() }}").unwrap();
        let err = e.run("x", false, Duration::from_secs(60)).unwrap_err();
        assert_eq!(err.code, Code::Engine);
    }

    /// 올리지 못하는 스크립트와 `ParseError` 아닌 예외.
    #[test]
    fn load_and_throw() {
        let err = Engine::new("throw new Error('x')").err().unwrap();
        assert!(err.code == Code::Engine && err.msg.starts_with("수식 엔진을 올리지 못함: "), "{err:?}");
        for body in ["throw 1", "throw null", "throw {name: 'ParseError', message: 1}", "throw new TypeError('t')", "null.x"] {
            let src = format!("globalThis.temml = {{renderToString() {{ {body} }}}}");
            let err = Engine::new(src).unwrap().run("x", false, RENDER_TIMEOUT).unwrap_err();
            assert_eq!((err.code, err.msg.as_str()), (Code::Engine, crate::common::INTERNAL_MSG), "{body}");
        }
    }
}
