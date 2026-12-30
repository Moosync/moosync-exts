use std::{cell::RefCell, rc::Rc};

use rstest::rstest;

use crate::runtime::{Clock, HttpQueue, Step, TaskRunner};

fn echo(urls: &[String]) -> Vec<Option<Vec<u8>>> {
    urls.iter()
        .map(|url| Some(url.as_bytes().to_vec()))
        .collect()
}

async fn fetch_times(http: HttpQueue, name: &'static str, rounds: usize) -> Vec<String> {
    let mut bodies = Vec::new();
    for round in 0..rounds {
        let body = http.get(format!("{name}{round}")).await.unwrap_or_default();
        bodies.push(String::from_utf8(body).unwrap());
    }
    bodies
}

#[rstest]
#[case(99, false)]
#[case(100, true)]
#[case(109, true)]
#[case(110, false)]
fn test_clock_freshness(#[case] now: i64, #[case] expected: bool) {
    let clock = Clock::default();
    clock.set(now);

    let fresh = clock.is_fresh(100, 10);

    assert_eq!(fresh, expected);
}

#[test]
fn test_task_without_requests_finishes_in_first_step() {
    let mut runner = TaskRunner::new(HttpQueue::default(), Clock::default(), 0);
    let id = runner.spawn(async { 7 });

    let step = runner.step(id, echo);

    assert_eq!(step, Step::Done(7));
}

#[test]
fn test_other_tasks_advance_while_one_is_stepped() {
    let http = HttpQueue::default();
    let mut runner = TaskRunner::new(http.clone(), Clock::default(), 0);
    let slow = runner.spawn(fetch_times(http.clone(), "slow", 3));
    let quick = runner.spawn(fetch_times(http, "quick", 1));
    let batches = Rc::new(RefCell::new(Vec::new()));
    let record = |urls: &[String]| {
        batches.borrow_mut().push(urls.to_vec());
        echo(urls)
    };

    let first = runner.step(slow, record);
    let second = runner.step(quick, record);
    let third = runner.step(slow, record);
    let fourth = runner.step(slow, record);

    assert_eq!(first, Step::Pending(slow));
    assert_eq!(second, Step::Done(vec!["quick0".to_string()]));
    assert_eq!(third, Step::Pending(slow));
    assert_eq!(
        fourth,
        Step::Done(vec!["slow0".into(), "slow1".into(), "slow2".into()])
    );
    assert_eq!(
        *batches.borrow(),
        vec![vec!["slow0", "quick0"], vec!["slow1"], vec!["slow2"]]
    );
}

#[test]
fn test_missing_responses_count_as_failed_requests() {
    let http = HttpQueue::default();
    let mut runner = TaskRunner::new(http.clone(), Clock::default(), 0);
    let id = runner.spawn(async move { futures::join!(http.get("a".into()), http.get("b".into())) });

    let step = runner.step(id, |_| vec![Some(vec![1])]);

    assert_eq!(step, Step::Done((Some(vec![1]), None)));
}

#[test]
fn test_large_joins_wake_every_request() {
    let http = HttpQueue::default();
    let mut runner = TaskRunner::new(http.clone(), Clock::default(), 0);
    let id = runner.spawn(async move {
        let requests = (0..100).map(|index| http.get(index.to_string()));
        futures::future::join_all(requests).await.len()
    });

    let step = runner.step(id, echo);

    assert_eq!(step, Step::Done(100));
}

#[test]
fn test_unknown_task_is_reported_without_sending_requests() {
    let http = HttpQueue::default();
    let mut runner = TaskRunner::new(http.clone(), Clock::default(), 5);
    runner.spawn(fetch_times(http, "other", 1));

    let step = runner.step(4, |_| panic!("no request expected"));

    assert_eq!(step, Step::Unknown);
}

#[test]
fn test_abandoned_tasks_are_dropped_with_their_requests() {
    let http = HttpQueue::default();
    let clock = Clock::default();
    let mut runner = TaskRunner::new(http.clone(), clock.clone(), 0);
    let abandoned = runner.spawn(fetch_times(http.clone(), "abandoned", 5));
    runner.step(abandoned, echo);
    clock.set(500);
    let current = runner.spawn(fetch_times(http, "current", 1));
    let sent = RefCell::new(Vec::new());

    let step = runner.step(current, |urls| {
        sent.borrow_mut().extend(urls.to_vec());
        echo(urls)
    });

    assert_eq!(step, Step::Done(vec!["current0".to_string()]));
    assert_eq!(*sent.borrow(), vec!["current0"]);
    assert_eq!(runner.step(abandoned, echo), Step::Unknown);
}

#[test]
fn test_task_ids_wrap_around() {
    let mut runner = TaskRunner::new(HttpQueue::default(), Clock::default(), u64::MAX);
    let first = runner.spawn(async { 1 });
    let second = runner.spawn(async { 2 });

    let results = (runner.step(first, echo), runner.step(second, echo));

    assert_eq!(results, (Step::Done(1), Step::Done(2)));
}
