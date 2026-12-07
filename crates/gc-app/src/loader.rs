//! Loads a file on a background thread so the window stays responsive:
//! parse, build the GPU instances and the first set of colours.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

use gc_gcode::{Kind, ParseError, Print, Progress};
use gc_view::{ColorMode, Instance, Legend};

pub struct Loaded {
    pub path: PathBuf,
    pub print: Arc<Print>,
    pub instances: Vec<Instance>,
    pub colors: Vec<[u8; 4]>,
    pub legend: Option<Legend>,
    pub color_mode: ColorMode,
    pub visible: [bool; Kind::COUNT],
    pub seconds: f32,
}

pub struct Loading {
    pub path: PathBuf,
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
        path: &Path,
        color_mode: ColorMode,
        visible: [bool; Kind::COUNT],
        wake: impl FnOnce() + Send + 'static,
    ) -> Loading {
        let progress = Arc::new(Progress::default());
        let (tx, rx) = channel();
        let thread_progress = progress.clone();
        let thread_path = path.to_path_buf();
        std::thread::Builder::new()
            .name("gcode-load".into())
            .spawn(move || {
                let _ = tx.send(load(&thread_path, &thread_progress, color_mode, visible));
                wake();
            })
            .expect("could not start the loading thread");
        Loading {
            path: path.to_path_buf(),
            progress,
            result: rx,
        }
    }

    pub fn cancel(&self) {
        self.progress
            .cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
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
    path: &Path,
    progress: &Progress,
    color_mode: ColorMode,
    visible: [bool; Kind::COUNT],
) -> Result<Loaded, String> {
    let started = Instant::now();
    let print = match gc_gcode::parse_file(path, progress) {
        Ok(p) => p,
        Err(ParseError::Cancelled) => return Err(String::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    if print.moves.is_empty() {
        return Err(format!(
            "{}: no moves found - is this a G-code file?",
            path.display()
        ));
    }
    let instances = gc_view::build_instances(&print);
    let (colors, legend) = gc_view::compute_colors(&print, color_mode, &visible);
    Ok(Loaded {
        path: path.to_path_buf(),
        print: Arc::new(print),
        instances,
        colors,
        legend,
        color_mode,
        visible,
        seconds: started.elapsed().as_secs_f32(),
    })
}
