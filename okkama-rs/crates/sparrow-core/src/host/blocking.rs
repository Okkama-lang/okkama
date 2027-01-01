//! Work that holds a thread, on Tokio's blocking pool and under shared admission. Work that has begun cannot be
//! aborted: its permit stays with the closure until it ends. No VM data crosses the pool boundary.
use std::sync::Arc;
use tokio::sync::Semaphore;

struct AbortQueued(tokio::task::AbortHandle);
impl Drop for AbortQueued {
    fn drop(&mut self) {
        // Tokio can cancel queued blocking jobs, but not ones already running.
        self.0.abort();
    }
}

/// The result of `work`, or `None` when the slots are closed or its thread failed.
pub(crate) async fn run<F, T>(slots: Arc<Semaphore>, work: F) -> Option<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let permit = slots.acquire_owned().await.ok()?;
    let task = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    });
    let _abort = AbortQueued(task.abort_handle());
    task.await.ok()
}
