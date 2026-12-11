//! Background copy / move: hand batches to a worker thread, report them in the status bar.

use crate::prelude::*;
use crate::*;

/// Monotonic ids match results to still-pending jobs when several batches are queued.
static TRANSFER_SEQ: AtomicUsize = AtomicUsize::new(1);

/// How long the finished summary stays in the status bar before it reverts to warnings only.
const SUMMARY_VISIBLE: Duration = Duration::from_secs(6);

impl FileExplorerApp {
    /// Queue a batch without touching the UI thread's file I/O. The worker is single-threaded,
    /// so batches are serialized and two drops cannot race into the same destination.
    pub(crate) fn submit_transfer(&mut self, ctx: &egui::Context, mut job: TransferJob) {
        job.id = TRANSFER_SEQ.fetch_add(1, Ordering::Relaxed);
        crate::debug_log!(
            "transfer queued: {} source(s) -> {} (move={} overwrite={})",
            job.sources.len(),
            job.dest_dir.display(),
            job.is_move,
            job.overwrite
        );
        self.active_transfers.push(job.clone());
        self.show_running_transfer();
        if self.transfer_req_tx.send(job).is_err() {
            // Worker is gone (application shutting down), so no result will ever arrive.
            self.active_transfers.clear();
            self.set_alert(crate::tr("Copy failed: background worker stopped").to_string());
        }
        ctx.request_repaint();
    }

    fn show_running_transfer(&mut self) {
        if let Some(job) = self.active_transfers.first() {
            self.transfer_status = Some(TransferStatus {
                message: transfer_progress(job),
                visible_until: None,
            });
        }
    }

    /// Pick up finished batches on the UI thread. Clipboard cleanup, pane refresh and the
    /// final status message all run here, where it is safe to touch app state.
    pub(crate) fn poll_transfers(&mut self, ctx: &egui::Context) {
        // The worker has no window context to wake egui, so keep polling while jobs are in
        // flight; otherwise the result would not be shown until the next user input.
        if !self.active_transfers.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let mut changed = false;
        while let Ok(outcome) = self.transfer_result_rx.try_recv() {
            changed = true;
            if let Some(index) = self
                .active_transfers
                .iter()
                .position(|job| job.id == outcome.job.id)
            {
                self.active_transfers.remove(index);
            }
            let (message, alert) =
                transfer_result_message(&outcome.job, outcome.done, &outcome.failures);
            if alert {
                self.set_alert(message.clone());
            } else {
                self.set_info(message.clone());
            }

            if outcome.job.is_paste && outcome.job.is_move && outcome.failures.is_empty() {
                // A cut mark is cleared when the paste is submitted; the system clipboard is
                // released only after a move succeeded, as in the synchronous path.
                windows_fileops::clear_clipboard();
            }

            let mut affected = vec![outcome.job.dest_dir.clone()];
            if outcome.job.is_move {
                affected.extend(
                    outcome
                        .job
                        .sources
                        .iter()
                        .filter_map(|path| path.parent().map(Path::to_path_buf)),
                );
            }
            for pane in &mut self.panes {
                let path = pane.active_tab().path.clone();
                if affected.contains(&path) {
                    let _ = pane.active_mut().reload();
                }
            }

            if self.active_transfers.is_empty() {
                self.transfer_status = Some(TransferStatus {
                    message,
                    visible_until: Some(Instant::now() + SUMMARY_VISIBLE),
                });
                // egui otherwise repaints only on input, and the summary would never expire.
                ctx.request_repaint_after(SUMMARY_VISIBLE);
            } else {
                self.show_running_transfer();
            }
        }
        if changed {
            ctx.request_repaint();
        }
        let expired = self
            .transfer_status
            .as_ref()
            .and_then(|status| status.visible_until)
            .map_or(false, |until| Instant::now() >= until);
        if expired {
            self.transfer_status = None;
            ctx.request_repaint();
        }
    }
}
