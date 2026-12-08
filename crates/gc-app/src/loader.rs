//! Loads a file (or re-reads edited text) on a background thread so the
//! window stays responsive: parse, find the sections, build the GPU
//! instances and the first set of colours.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use gc_edit::{Insertion, Sections};
use gc_gcode::{Kind, ParseError, Print, Progress};
use gc_view::{ColorMode, Instance, Legend};

#[derive(Clone)]
pub enum Source {
    File(PathBuf),
    /// Text already in memory (the result of an edit).
    Memory(Arc<Vec<u8>>),
}

pub struct Loaded {
    pub text: Arc<Vec<u8>>,
    /// Byte offset of every line start (see `gc_edit::line_starts`).
    pub starts: Vec<usize>,
    pub print: Arc<Print>,
    pub sections: Sections,
    pub insertions: Vec<Insertion>,
    pub instances: Vec<Instance>,
    pub colors: Vec<[u8; 4]>,
    pub legend: Option<Legend>,
    pub color_mode: ColorMode,
    pub visible: [bool; Kind::COUNT],
    /// Move index of every seam, and the marker drawn for it.
    pub seams: Vec<u32>,
    pub seam_instances: Vec<Instance>,
    pub seconds: f32,
}

pub struct Loading {
    pub progress: Arc<Progress>,
    result: Receiver<Result<Loaded, String>>,
}

pub enum Poll {
    Pending,
    Done(Box<Loaded>),
    Failed(String),
    Cancelled,
}

impl Loading {
    /// `wake` is called from the loading thread when the result is ready.
    pub fn start(
        source: Source,
        color_mode: ColorMode,
        visible: [bool; Kind::COUNT],
        wake: impl FnOnce() + Send + 'static,
    ) -> Loading {
        let progress = Arc::new(Progress::default());
        let (tx, rx) = channel();
        let thread_progress = progress.clone();
        std::thread::Builder::new()
            .name("gcode-load".into())
            .spawn(move || {
                let _ = tx.send(load(&source, &thread_progress, color_mode, visible));
                wake();
            })
            .expect("could not start the loading thread");
        Loading {
            progress,
            result: rx,
        }
    }

    pub fn cancel(&self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }

    pub fn poll(&self) -> Poll {
        match self.result.try_recv() {
            Ok(Ok(loaded)) => Poll::Done(Box::new(loaded)),
            Ok(Err(e)) if e.is_empty() => Poll::Cancelled,
            Ok(Err(e)) => Poll::Failed(e),
            Err(TryRecvError::Empty) => Poll::Pending,
            Err(TryRecvError::Disconnected) => {
                Poll::Failed("the loading thread stopped unexpectedly".into())
            }
        }
    }
}

/// An empty error string means the user cancelled.
pub fn load(
    source: &Source,
    progress: &Progress,
    color_mode: ColorMode,
    visible: [bool; Kind::COUNT],
) -> Result<Loaded, String> {
    let started = Instant::now();
    let text = match source {
        Source::File(path) => {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("{}: could not read the file: {e}", path.display()))?;
            Arc::new(bytes)
        }
        Source::Memory(text) => text.clone(),
    };
    progress
        .bytes_total
        .store(text.len() as u64, Ordering::Relaxed);
    progress.bytes_done.store(0, Ordering::Relaxed);
    let print = match gc_gcode::parse_reader(&text[..], progress) {
        Ok(p) => p,
        Err(ParseError::Cancelled) => return Err(String::new()),
        Err(e) => return Err(e.to_string()),
    };
    // A file with nothing to print is a mistake, unless it holds a design
    // that was saved before slicing.
    let holds_design = print.moves.is_empty()
        && (gc_model::extract(&text).is_some() || gc_blueprint::extract(&text).is_some());
    if let (Source::File(path), true, false) = (source, print.moves.is_empty(), holds_design) {
        return Err(format!(
            "{}: no moves found - is this a G-code file?",
            path.display()
        ));
    }
    let starts = gc_edit::line_starts(&text);
    let sections = gc_edit::sections(&text, &starts, &print);
    let insertions = gc_edit::list_insertions(&text, &starts);
    let instances = gc_view::build_instances(&print);
    let (colors, legend) = gc_view::compute_colors(&print, color_mode, &visible);
    let seams = gc_view::seams(&print);
    let seam_instances = gc_view::seam_instances(&print, &seams);
    Ok(Loaded {
        text,
        starts,
        print: Arc::new(print),
        sections,
        insertions,
        instances,
        colors,
        legend,
        color_mode,
        visible,
        seams,
        seam_instances,
        seconds: started.elapsed().as_secs_f32(),
    })
}
