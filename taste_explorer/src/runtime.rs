//! Runs several generations at once inside one single-threaded extension.
//!
//! The host runs one call into an extension at a time. If a whole generation
//! ran in one call, autoplay would have to wait for every network request of an
//! Explore refresh. Instead each call advances all generations by one round of
//! network requests and returns, and the host keeps calling until its own
//! generation is finished.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
};

/// Generations the host stopped asking about are dropped after this long.
const ABANDONED_TASK_SECS: i64 = 120;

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

/// Collects the requests of all running generations into one parallel batch.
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

enum TaskState<T> {
    Running(Pin<Box<dyn Future<Output = T>>>),
    Finished(T),
}

struct Task<T> {
    state: TaskState<T>,
    last_seen: i64,
}

impl<T> Task<T> {
    fn advance(&mut self) {
        let TaskState::Running(future) = &mut self.state else {
            return;
        };
        let mut context = Context::from_waker(Waker::noop());
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            self.state = TaskState::Finished(output);
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Step<T> {
    Done(T),
    /// More network rounds are needed; call `step` again with this id.
    Pending(u64),
    /// The task does not exist, for example after the extension restarted.
    Unknown,
}

pub struct TaskRunner<T> {
    http: HttpQueue,
    clock: Clock,
    next_id: u64,
    tasks: BTreeMap<u64, Task<T>>,
}

impl<T> TaskRunner<T> {
    /// `first_id` keeps ids from an earlier run of the extension from matching
    /// tasks of this one.
    pub fn new(http: HttpQueue, clock: Clock, first_id: u64) -> Self {
        Self {
            http,
            clock,
            next_id: first_id,
            tasks: BTreeMap::new(),
        }
    }

    pub fn spawn(&mut self, future: impl Future<Output = T> + 'static) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.tasks.insert(
            id,
            Task {
                state: TaskState::Running(Box::pin(future)),
                last_seen: self.clock.now(),
            },
        );
        id
    }

    /// Advances every task by at most one round of requests. `send` receives
    /// the URLs and must return one entry per URL, in the same order.
    pub fn step(
        &mut self,
        id: u64,
        send: impl FnOnce(&[String]) -> Vec<Option<Vec<u8>>>,
    ) -> Step<T> {
        let now = self.clock.now();
        let Some(task) = self.tasks.get_mut(&id) else {
            return Step::Unknown;
        };
        task.last_seen = now;
        self.tasks
            .retain(|_, task| now.saturating_sub(task.last_seen) < ABANDONED_TASK_SECS);

        self.advance_all();
        if let Some(output) = self.take_finished(id) {
            return Step::Done(output);
        }

        let (ids, urls): (Vec<u64>, Vec<String>) = self.http.take_queued().into_iter().unzip();
        let mut bodies = send(&urls).into_iter();
        for request_id in ids {
            self.http.finish(request_id, bodies.next().flatten());
        }

        self.advance_all();
        match self.take_finished(id) {
            Some(output) => Step::Done(output),
            None => Step::Pending(id),
        }
    }

    fn advance_all(&mut self) {
        for task in self.tasks.values_mut() {
            task.advance();
        }
    }

    fn take_finished(&mut self, id: u64) -> Option<T> {
        if !matches!(self.tasks.get(&id)?.state, TaskState::Finished(_)) {
            return None;
        }
        match self.tasks.remove(&id)?.state {
            TaskState::Finished(output) => Some(output),
            TaskState::Running(_) => None,
        }
    }
}
