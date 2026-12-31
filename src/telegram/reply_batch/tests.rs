use super::*;
use std::future::ready;

fn rpc(code: i32, name: &str, value: Option<u32>) -> InvocationError {
    InvocationError::Rpc(grammers_mtsender::RpcError {
        code,
        name: name.into(),
        value,
        caused_by: None,
    })
}

#[tokio::test]
async fn first_deadline_is_stable_and_each_chat_owns_its_ids() {
    let mut q = Queue::default();
    q.push(1, 9);
    let first = q.deadline;
    q.push(1, 9);
    q.push(2, 9);
    q.push(1, 7);
    assert_eq!(q.deadline, first);
    tokio::time::timeout(Duration::from_secs(2), q.ready())
        .await
        .unwrap();
    let groups = q.take().collect::<HashMap<_, _>>();
    assert_eq!(groups, HashMap::from([(1, vec![7, 9]), (2, vec![9])]));
    assert!(q.deadline.is_none());
    assert!(q.take().next().is_none());
}

#[tokio::test]
async fn a_large_history_uses_three_reads_for_205_replies_without_losing_slots() {
    let ids: Vec<_> = (1..=205).collect();
    let mut reads = Vec::new();
    let mut rows = Vec::new();
    fetch(
        90,
        &ids,
        |part| {
            reads.push(part.len());
            ready(Ok(part.iter().map(|_| None).collect()))
        },
        |event| {
            let Event::ReplyLoaded {
                chat_id: 90,
                message_id,
                preview: None,
            } = event
            else {
                panic!("wrong message")
            };
            rows.push(message_id);
            true
        },
    )
    .await;
    assert_eq!(reads, [100, 100, 5]);
    assert_eq!(rows, ids);
}

#[tokio::test]
async fn flood_applies_to_the_whole_remainder_and_does_not_look_like_deletion() {
    for name in ["FLOOD_WAIT", "FLOOD_PREMIUM_WAIT"] {
        let ids: Vec<_> = (1..=205).collect();
        let mut reads = 0;
        let mut done = Vec::new();
        let mut retry = Vec::new();
        fetch(
            -78,
            &ids,
            |part| {
                reads += 1;
                ready(if reads == 1 {
                    Ok(part.iter().map(|_| None).collect())
                } else {
                    Err(rpc(420, name, Some(136)))
                })
            },
            |event| {
                match event {
                    Event::ReplyLoaded {
                        chat_id: -78,
                        message_id,
                        preview: None,
                    } => done.push(message_id),
                    Event::ReplyInterrupted {
                        chat_id: -78,
                        message_id,
                        retry_after,
                    } => {
                        assert_eq!(retry_after, Duration::from_millis(136_010));
                        retry.push(message_id);
                    }
                    _ => panic!("unexpected result"),
                }
                true
            },
        )
        .await;
        assert_eq!(reads, 2);
        assert_eq!(done, ids[..100]);
        assert_eq!(retry, ids[100..]);
    }
}

#[tokio::test]
async fn incomplete_response_only_retries_the_missing_slots() {
    let mut finished = Vec::new();
    fetch(
        55,
        &[1, 2, 3],
        |_| ready(Ok(vec![None, None])),
        |event| {
            match event {
                Event::ReplyLoaded {
                    message_id,
                    preview: None,
                    ..
                } => finished.push((message_id, true)),
                Event::ReplyInterrupted {
                    message_id,
                    retry_after: Duration::ZERO,
                    ..
                } => finished.push((message_id, false)),
                _ => panic!(),
            }
            true
        },
    )
    .await;
    assert_eq!(finished, [(1, true), (2, true), (3, false)]);
    assert_eq!(
        retry_after(&rpc(500, "INTERNAL", None)),
        Some(Duration::ZERO)
    );
    assert_eq!(retry_after(&rpc(403, "CHANNEL_PRIVATE", None)), None);
}
