//! Synchronous batch HTTP executor for single-threaded WASM execution.
//!
//! Discovery code is written as plain `async` functions that queue parallel
//! HTTP GETs on [`HttpQueue`]. Each extension handler calls
//! [`run_to_completion`] to poll the future and flush each round of queued
//! requests through the host's `batch_http_request` until the future resolves.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::Future,
    pin::{Pin, pin},
    rc::Rc,
    task::{Context, Poll, Waker},
};

/// Current time as last reported by the host.
#[derive(Clone, Default)]
pub struct Clock(Rc<Cell<i64>>);

impl Clock {
    pub fn now(&self) -> i64 {
        self.0.get()
    }

    pub fn set(&self, now_secs: i64) {
        self.0.set(now_secs);
    }

    /// Whether something stored at `stored_at` is younger than `ttl_secs`.
    /// Timestamps from the future (the system clock was set back) are stale.
    pub fn is_fresh(&self, stored_at: i64, ttl_secs: i64) -> bool {
        (0..ttl_secs).contains(&self.now().saturating_sub(stored_at))
    }
}

#[derive(Default)]
struct HttpState {
    next_id: u64,
    queued: Vec<(u64, String)>,
    finished: HashMap<u64, Option<Vec<u8>>>,
    wakers: HashMap<u64, Waker>,
}

/// Collects concurrent HTTP requests from a future into one parallel batch.
#[derive(Clone, Default)]
pub struct HttpQueue(Rc<RefCell<HttpState>>);

impl HttpQueue {
    /// Resolves to the body of a successful response, or `None` on failure.
    pub fn get(&self, url: String) -> HttpGet {
        let mut state = self.0.borrow_mut();
        let id = state.next_id;
        state.next_id += 1;
        state.queued.push((id, url));
        HttpGet {
            id,
            queue: self.clone(),
        }
    }

    fn take_queued(&self) -> Vec<(u64, String)> {
        std::mem::take(&mut self.0.borrow_mut().queued)
    }

    fn finish(&self, id: u64, body: Option<Vec<u8>>) {
        let waker = {
            let mut state = self.0.borrow_mut();
            let Some(waker) = state.wakers.remove(&id) else {
                return;
            };
            state.finished.insert(id, body);
            waker
        };
        waker.wake();
    }
}

pub struct HttpGet {
    id: u64,
    queue: HttpQueue,
}

impl Future for HttpGet {
    type Output = Option<Vec<u8>>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.queue.0.borrow_mut();
        if let Some(body) = state.finished.remove(&self.id) {
            return Poll::Ready(body);
        }
        state.wakers.insert(self.id, context.waker().clone());
        Poll::Pending
    }
}

impl Drop for HttpGet {
    fn drop(&mut self) {
        let mut state = self.queue.0.borrow_mut();
        state.queued.retain(|(id, _)| *id != self.id);
        state.finished.remove(&self.id);
        state.wakers.remove(&self.id);
    }
}

/// Polls `future` to completion, flushing each batch of queued HTTP requests
/// through `send` in parallel until the future resolves.
pub fn run_to_completion<T>(
    http: &HttpQueue,
    future: impl Future<Output = T>,
    mut send: impl FnMut(&[String]) -> Vec<Option<Vec<u8>>>,
) -> T {
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        let (ids, urls): (Vec<u64>, Vec<String>) = http.take_queued().into_iter().unzip();
        assert!(
            !ids.is_empty(),
            "future returned Pending with no queued HTTP requests"
        );
        let mut bodies = send(&urls).into_iter();
        for request_id in ids {
            http.finish(request_id, bodies.next().flatten());
        }
    }
}
