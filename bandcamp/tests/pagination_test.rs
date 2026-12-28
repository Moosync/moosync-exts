use pagination_lib::paginate_slice;

#[test]
fn test_paginate_slice_pages_and_exhaustion() {
    let items: Vec<u32> = (0..5).collect();

    let (first, next1) = paginate_slice(items.clone(), None, 2);
    let (second, next2) = paginate_slice(items.clone(), next1.as_deref(), 2);
    let (third, next3) = paginate_slice(items.clone(), next2.as_deref(), 2);
    let (empty, next4) = paginate_slice(items, Some("10"), 2);

    assert_eq!(first, vec![0, 1]);
    assert_eq!(next1.as_deref(), Some("2"));
    assert_eq!(second, vec![2, 3]);
    assert_eq!(next2.as_deref(), Some("4"));
    assert_eq!(third, vec![4]);
    assert_eq!(next3, None);
    assert!(empty.is_empty());
    assert_eq!(next4, None);
}
