    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver};

    pub(crate) const DROPEFFECT_NONE: u32 = 0;
    pub(crate) const DROPEFFECT_MOVE: u32 = 2;

    pub(crate) struct NativeDragOutcome {
        pub(crate) paths: Vec<PathBuf>,
        pub(crate) effect: u32,
        pub(crate) error: Option<String>,
    }

    pub(crate) fn start_native_drag(paths: Vec<PathBuf>) -> Receiver<NativeDragOutcome> {
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(NativeDragOutcome {
            paths,
            effect: 0,
            error: Some("Native drag-and-drop is Windows only".to_string()),
        });
        rx
    }
