use std::cell::RefCell;

use rstest::rstest;

use crate::runtime::{Clock, HttpQueue, run_to_completion};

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
fn test_future_without_requests_finishes_without_network_calls() {
    let http = HttpQueue::default();

    let output = run_to_completion(&http, async { 7 }, |_| {
        panic!("no network request expected")
    });

    assert_eq!(output, 7);
}

#[test]
fn test_sequential_rounds_flush_each_batch_in_order() {
    let http = HttpQueue::default();
    let batches = RefCell::new(Vec::new());

    let output = run_to_completion(&http, fetch_times(http.clone(), "round", 3), |urls| {
        batches.borrow_mut().push(urls.to_vec());
        echo(urls)
    });

    assert_eq!(output, vec!["round0", "round1", "round2"]);
    assert_eq!(
        *batches.borrow(),
        vec![vec!["round0"], vec!["round1"], vec!["round2"]]
    );
}

#[test]
fn test_missing_responses_count_as_failed_requests() {
    let http = HttpQueue::default();

    let output = run_to_completion(
        &http,
        async { futures::join!(http.get("a".into()), http.get("b".into())) },
        |_| vec![Some(vec![1])],
    );

    assert_eq!(output, (Some(vec![1]), None));
}

#[test]
fn test_large_joins_batch_into_one_round() {
    let http = HttpQueue::default();
    let rounds = RefCell::new(0usize);

    let count = run_to_completion(
        &http,
        async {
            let requests = (0..100).map(|index| http.get(index.to_string()));
            futures::future::join_all(requests).await.len()
        },
        |urls| {
            *rounds.borrow_mut() += 1;
            echo(urls)
        },
    );

    assert_eq!(count, 100);
    assert_eq!(*rounds.borrow(), 1);
}
