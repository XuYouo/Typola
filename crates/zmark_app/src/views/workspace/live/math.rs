//! Offline TeX layout. Only visible equations go to the worker. Geometry and
//! original Markdown stay on the UI thread while a formula is being typeset.
use flate2::read::GzDecoder;
use futures::channel::oneshot;
use gpui::SharedString;
use rquickjs::{Array, Context, Function, Runtime};
use std::{
    collections::VecDeque,
    hash::{Hash, Hasher},
    io::Read,
    sync::{mpsc, Arc, OnceLock},
    time::{Duration, Instant},
};
use zmark_core::live::MathSpan;

pub(super) struct Formula {
    pub svg: String,
    pub key: SharedString,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl Formula {
    fn new(svg: String, width: f32, ascent: f32, descent: f32) -> Option<Self> {
        if svg.len() > 512 * 1024
            || ![width, ascent, descent].iter().all(|x| x.is_finite())
            || width <= 0.
            || ascent + descent <= 0.
        {
            return None;
        }
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        svg.hash(&mut hash);
        Some(Self {
            key: format!("zmark-math-{:x}", hash.finish()).into(),
            svg,
            width,
            ascent,
            descent,
        })
    }
}

pub(super) struct Request {
    tex: Arc<str>,
    display: bool,
    pub result: OnceLock<Option<Arc<Formula>>>,
}

#[derive(Clone, Default)]
pub(super) struct FormulaUses {
    pub pending: Vec<Arc<Request>>,
    // Keep ready siblings in the lookup cache while a long source row still
    // has outstanding work. Once complete, the shaped row owns the SVGs.
    ready: Vec<Arc<Request>>,
}

impl FormulaUses {
    pub fn finish(&mut self) {
        if self.pending.is_empty() {
            self.ready.clear();
        }
    }
}

type Job = (Vec<Arc<Request>>, oneshot::Sender<()>);

#[derive(Default)]
pub(super) struct FormulaCache {
    entries: VecDeque<Arc<Request>>,
    worker: Option<mpsc::Sender<Job>>,
}

impl FormulaCache {
    pub fn lookup(&mut self, span: &MathSpan, uses: &mut FormulaUses) -> Option<Arc<Formula>> {
        if span.tex.is_empty() || span.tex.len() > 10 * 1024 {
            return None;
        }
        let entry = self
            .entries
            .iter()
            .position(|e| e.display == span.display && e.tex == span.tex)
            .and_then(|i| self.entries.remove(i))
            .unwrap_or_else(|| {
                Arc::new(Request {
                    tex: span.tex.clone(),
                    display: span.display,
                    result: OnceLock::new(),
                })
            });
        self.entries.push_front(entry.clone());
        if self.entries.len() > 128 {
            // An unfinished visible layout owns its request until it can consume
            // the result. Evict other entries first, including cached failures.
            if let Some(i) = self.entries.iter().rposition(|r| Arc::strong_count(r) == 1) {
                self.entries.remove(i);
            }
        }
        if let Some(result) = entry.result.get() {
            uses.ready.push(entry.clone());
            return result.clone();
        }
        if !uses.pending.iter().any(|r| Arc::ptr_eq(r, &entry)) {
            uses.pending.push(entry);
        }
        None
    }

    pub fn submit(&mut self, requests: Vec<Arc<Request>>) -> oneshot::Receiver<()> {
        let (done, wait) = oneshot::channel();
        if self.worker.is_none() {
            let (send, receive) = mpsc::channel::<Job>();
            if std::thread::Builder::new()
                .name("zmark-math".into())
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    let engine = MathJax::new();
                    for (requests, done) in receive {
                        for request in requests {
                            request.result.get_or_init(|| {
                                engine
                                    .as_ref()
                                    .and_then(|js| js.typeset(&request))
                                    .or_else(|| native_formula(&request))
                                    .map(Arc::new)
                            });
                        }
                        let _ = done.send(());
                    }
                })
                .is_ok()
            {
                self.worker = Some(send);
            }
        }
        if let Some(sender) = &self.worker {
            if let Err(err) = sender.send((requests, done)) {
                self.worker = None;
                let (requests, _) = err.0;
                for request in requests {
                    let _ = request.result.set(None);
                }
            }
        } else {
            for request in requests {
                let _ = request.result.set(None);
            }
            drop(done);
        }
        wait
    }
}

struct MathJax {
    context: Context,
    runtime: Runtime,
}

impl MathJax {
    fn new() -> Option<Self> {
        let runtime = Runtime::new().ok()?;
        runtime.set_memory_limit(96 * 1024 * 1024);
        runtime.set_max_stack_size(2 * 1024 * 1024);
        let context = Context::full(&runtime).ok()?;
        let mut source = Vec::new();
        GzDecoder::new(&include_bytes!("../../../../resources/mathjax/renderer.js.gz")[..])
            .read_to_end(&mut source)
            .ok()?;
        context
            .with(|ctx| {
                ctx.eval::<(), _>("globalThis.console = {log(){},warn(){},error(){}};")?;
                ctx.eval::<(), _>(source)
            })
            .ok()?;
        Some(Self { context, runtime })
    }

    fn typeset(&self, request: &Request) -> Option<Formula> {
        let deadline = Instant::now() + Duration::from_millis(750);
        self.runtime
            .set_interrupt_handler(Some(Box::new(move || Instant::now() > deadline)));
        let result = self
            .context
            .with(|ctx| -> rquickjs::Result<Option<Formula>> {
                let render: Function = ctx.globals().get("typesetFormula")?;
                let values: Array = render.call((request.tex.as_ref(), request.display))?;
                Ok(Formula::new(
                    values.get(0)?,
                    values.get(1)?,
                    values.get(2)?,
                    values.get(3)?,
                ))
            });
        self.runtime.set_interrupt_handler(None);
        result.ok().flatten()
    }
}

fn native_formula(request: &Request) -> Option<Formula> {
    if request.tex.len() > 4096 {
        return None;
    }
    let p = leaf_math::typeset(&request.tex, request.display, 16., [0, 0, 0, 255]).ok()?;
    Formula::new(p.svg, p.width as f32, p.height as f32, p.depth as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_mathjax_typesets_offline_with_independent_macro_scopes() {
        let js = MathJax::new().expect("embedded MathJax");
        let render = |tex: &str, display| {
            js.typeset(&Request {
                tex: tex.into(),
                display,
                result: OnceLock::new(),
            })
        };
        let inline = render(r"\sum_{i=1}^n", false).unwrap();
        let display = render(r"\sum_{i=1}^n", true).unwrap();
        assert!(display.ascent + display.descent > inline.ascent + inline.descent);
        for tex in [
            r"\begin{aligned}x&=1\\y&=2\end{aligned}",
            r"\ce{2H2 + O2 -> 2H2O}",
            r"\text{速度}=\frac{距离}{时间}",
        ] {
            assert!(render(tex, true).unwrap().svg.contains("data-mml-node"));
        }
        assert!(render(r"\newcommand{\zmarktest}{x}\zmarktest", false).is_some());
        assert!(render(r"\zmarktest", false).is_none());
    }
}
