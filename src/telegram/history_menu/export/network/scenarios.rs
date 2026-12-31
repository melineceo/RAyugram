//! Serialized Telegram replies without credentials, a transport or a live history.
use super::super::{Control, Format, tests::Temp};
use super::*;
use grammers_tl_types::{Deserializable, RemoteCall, Serializable};
use std::{cell::RefCell, collections::VecDeque, fs, sync::Arc};

const ID: i64 = 0x1020_3040_5060_7080;
struct Exchange {
    request: Vec<u8>,
    response: Result<Vec<u8>, InvocationError>,
    cancel: Option<Arc<Control>>,
}
enum Part {
    Bytes(&'static [u8]),
    Error(&'static str),
    Skip(Arc<Control>),
    Done,
}
#[derive(Default)]
struct Script(RefCell<VecDeque<Exchange>>, RefCell<VecDeque<Part>>);
impl Takeout for Script {
    async fn invoke<R: RemoteCall>(&self, q: &R) -> Result<R::Return, InvocationError> {
        let next = self.0.borrow_mut().pop_front().expect("unexpected request");
        assert_eq!(q.to_bytes(), next.request);
        if let Some(control) = next.cancel {
            control.cancel();
        }
        Ok(R::Return::from_bytes(&next.response?).expect("well-formed boxed response"))
    }
    async fn file_part(
        &self,
        _source: &mut FileDownload,
        session: i64,
    ) -> Result<Option<Vec<u8>>, InvocationError> {
        assert_eq!(session, ID);
        let next = self
            .1
            .borrow_mut()
            .pop_front()
            .expect("unexpected file offset");
        match next {
            Part::Bytes(bytes) => Ok(Some(bytes.to_vec())),
            Part::Done => Ok(None),
            Part::Error(name) => Err(InvocationError::Rpc(
                t::RpcError {
                    error_code: 400,
                    error_message: name.to_owned(),
                }
                .into(),
            )),
            Part::Skip(control) => {
                let file = control.snapshot().file.expect("active progress");
                assert_eq!(file.bytes, 2);
                file.skip.notify_one();
                std::future::pending().await
            }
        }
    }
}
impl Script {
    fn reply<R: RemoteCall>(&self, q: R, r: R::Return)
    where
        R::Return: Serializable,
    {
        self.0.borrow_mut().push_back(Exchange {
            request: q.to_bytes(),
            response: Ok(r.to_bytes()),
            cancel: None,
        });
    }
    fn fail(&self, q: impl RemoteCall, name: &str) {
        self.0.borrow_mut().push_back(Exchange {
            request: q.to_bytes(),
            response: Err(InvocationError::Rpc(
                t::RpcError {
                    error_code: 400,
                    error_message: name.to_owned(),
                }
                .into(),
            )),
            cancel: None,
        });
    }
    fn begin(&self, job: &Job) {
        self.reply(init(job), t::account::Takeout { id: ID }.into());
    }
    fn ranges(&self, ranges: Vec<e::MessageRange>) {
        self.reply(takeout(ID, f::messages::GetSplitRanges {}), ranges);
    }
    fn finish(&self, success: bool, accept: bool) {
        self.reply(
            takeout(ID, f::account::FinishTakeoutSession { success }),
            accept,
        );
    }
    fn done(&self) {
        assert!(self.0.borrow().is_empty(), "not all requests made");
        assert!(self.1.borrow().is_empty(), "unread file replies");
    }
}
fn user() -> PeerRef {
    let raw: e::InputPeer = t::InputPeerUser {
        user_id: 8,
        access_hash: 33,
    }
    .into();
    PeerRef::from(&raw)
}
fn range(min_id: i32, max_id: i32) -> e::MessageRange {
    t::MessageRange { min_id, max_id }.into()
}
fn message(id: i32, date: i32) -> e::Message {
    let mut m = crate::telegram::message_tests::incoming(
        t::PeerUser { user_id: 8 }.into(),
        &format!("message{id}"),
    );
    m.id = id;
    m.date = date;
    m.into()
}
fn page(messages: Vec<e::Message>, last: bool) -> e::messages::Messages {
    if last {
        t::messages::Messages {
            messages,
            topics: vec![],
            users: vec![],
            chats: vec![],
        }
        .into()
    } else {
        t::messages::MessagesSlice {
            messages,
            topics: vec![],
            users: vec![],
            chats: vec![],
            inexact: false,
            count: 7,
            next_rate: None,
            offset_id_offset: None,
            search_flood: None,
        }
        .into()
    }
}
fn read_ids(done: &Done) -> Vec<i64> {
    let body = fs::read(done.path.join("result.json")).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
    parsed["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn takeout_orders_pages_once_across_split_ranges_and_writes_equal_formats() {
    let tmp = Temp::new();
    let mut job = tmp.job(Format::Both);
    job.options.from = Some(100);
    job.options.till = Some(140);
    let calls = Script::default();
    let peer = user();
    calls.begin(&job);
    let a = range(1, 4);
    let b = range(5, 999);
    calls.ranges(vec![b.clone(), a.clone()]);
    calls.reply(
        takeout(ID, history(peer.into(), a.clone(), 1)),
        page(
            vec![message(3, 110), message(2, 100), message(1, 90)],
            false,
        ),
    );
    calls.reply(
        takeout(ID, history(peer.into(), a, 4)),
        page(vec![message(4, 120), message(3, 110)], true),
    );
    calls.reply(
        takeout(ID, history(peer.into(), b, 1)),
        page(
            vec![
                message(7, 141),
                message(6, 140),
                message(5, 130),
                message(4, 120),
            ],
            false,
        ),
    );
    calls.finish(true, true);
    let done = transfer(&calls, peer, job.clone()).await.unwrap();
    calls.done();
    assert_eq!(done.messages, 4);
    assert_eq!(job.control.snapshot().messages, 4);
    assert_eq!(read_ids(&done), vec![2, 3, 4, 5]);
    let html = fs::read_to_string(done.path.join("messages.html")).unwrap();
    let ids: Vec<i64> = html
        .split("id=\"message")
        .skip(1)
        .filter_map(|part| part.split_once('"')?.0.parse::<i64>().ok())
        .filter(|id| *id > 0)
        .collect();
    assert_eq!(ids, read_ids(&done));
}

#[tokio::test]
async fn forum_limits_the_request_to_the_open_topic_and_never_fetches_all_messages() {
    let tmp = Temp::new();
    let mut job = tmp.job(Format::Json);
    let raw: e::InputPeer = t::InputPeerChannel {
        channel_id: 42,
        access_hash: 22,
    }
    .into();
    let peer = PeerRef::from(&raw);
    job.dialog.chat = peer.id.bot_api_dialog_id().unwrap();
    job.dialog.topic = Some(77);
    job.dialog.kind = "public_supergroup";
    let calls = Script::default();
    calls.begin(&job);
    calls.ranges(vec![range(1, 10), range(11, 9999)]);
    let get = |offset_id| {
        takeout(
            ID,
            f::messages::GetReplies {
                peer: peer.into(),
                msg_id: 77,
                offset_id,
                offset_date: 0,
                add_offset: -100,
                limit: 100,
                max_id: 0,
                min_id: 0,
                hash: 0,
            },
        )
    };
    let mut m =
        crate::telegram::message_tests::incoming(t::PeerChannel { channel_id: 42 }.into(), "topic");
    m.id = 81;
    calls.reply(get(1), page(vec![m.into()], false));
    calls.reply(get(82), page(vec![], false));
    calls.finish(true, true);
    let done = transfer(&calls, peer, job).await.unwrap();
    calls.done();
    assert_eq!(read_ids(&done), vec![81]);
}

#[tokio::test]
async fn cancellation_during_init_finishes_without_reading_or_publishing_anything() {
    let tmp = Temp::new();
    let job = tmp.job(Format::Both);
    let calls = Script::default();
    calls.begin(&job);
    calls.0.borrow_mut().back_mut().unwrap().cancel = Some(job.control.clone());
    calls.finish(false, true);
    assert!(transfer(&calls, user(), job).await.is_err());
    calls.done();
    assert!(tmp.0.read_dir().unwrap().next().is_none());
}

#[tokio::test]
async fn failed_or_unconfirmed_export_does_not_publish_a_partial_history() {
    for reason in [
        "TAKEOUT_INIT_DELAY_3600",
        "TAKEOUT_INVALID",
        "CHANNEL_PRIVATE",
        "WRONG_CHAT",
        "REFUSED_FINISH",
    ] {
        let tmp = Temp::new();
        let job = tmp.job(Format::Json);
        let calls = Script::default();
        let peer = user();
        if reason.starts_with("TAKEOUT_INIT_DELAY") {
            calls.fail(init(&job), reason);
        } else {
            calls.begin(&job);
            calls.ranges(vec![]);
            let get = |cursor| takeout(ID, history(peer.into(), range(1, i32::MAX), cursor));
            calls.reply(get(1), page(vec![message(10, 101)], false));
            match reason {
                "REFUSED_FINISH" => calls.reply(get(11), page(vec![], true)),
                "WRONG_CHAT" => {
                    let mut m = crate::telegram::message_tests::incoming(
                        t::PeerUser { user_id: 9 }.into(),
                        "other peer",
                    );
                    m.id = 11;
                    calls.reply(get(11), page(vec![m.into()], true));
                }
                _ => calls.fail(get(11), reason),
            }
            calls.finish(reason == "REFUSED_FINISH", reason != "REFUSED_FINISH");
        }
        let err = transfer(&calls, peer, job).await.unwrap_err();
        if reason.starts_with("TAKEOUT_INIT_DELAY") {
            assert!(err.to_string().contains("отложил"));
        }
        calls.done();
        assert!(tmp.0.read_dir().unwrap().next().is_none(), "{reason}");
    }
}

fn photo_msg(id: i32, photo: i64, reference: u8) -> e::Message {
    let e::Message::Message(mut m) = message(id, 100 + id) else {
        unreachable!()
    };
    m.media = Some(changed_photo(
        t::Photo {
            has_stickers: false,
            id: photo,
            access_hash: 77,
            file_reference: vec![reference],
            date: m.date,
            dc_id: 3,
            video_sizes: None,
            sizes: vec![
                t::PhotoSize {
                    r#type: "x".to_owned(),
                    w: 64,
                    h: 64,
                    size: 4,
                }
                .into(),
            ],
        }
        .into(),
    ));
    m.into()
}

fn with_media(job: &Job, messages: Vec<e::Message>) -> Script {
    let calls = Script::default();
    calls.begin(job);
    calls.ranges(vec![range(1, 110)]);
    calls.reply(
        takeout(ID, history(user().into(), range(1, 110), 1)),
        page(messages, true),
    );
    calls
}

fn refresh_photo(calls: &Script, message: e::Message) {
    calls.reply(
        takeout(
            ID,
            f::InvokeWithMessagesRange {
                range: range(1, 110),
                query: f::messages::GetMessages {
                    id: vec![t::InputMessageId { id: 1 }.into()],
                },
            },
        ),
        page(vec![message], true),
    );
}

fn photo_path(done: &Done, n: usize) -> String {
    let body = fs::read(done.path.join("result.json")).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
    data["messages"][n]["photo"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn expired_link_refreshes_only_the_same_photo_in_the_original_split() {
    for same in [true, false] {
        let tmp = Temp::new();
        let job = tmp.job(Format::Both);
        let calls = with_media(&job, vec![photo_msg(1, 31, 1)]);
        calls
            .1
            .borrow_mut()
            .extend([Part::Bytes(b"ab"), Part::Error("FILE_REFERENCE_EXPIRED")]);
        refresh_photo(&calls, photo_msg(1, if same { 31 } else { 32 }, 2));
        if same {
            calls
                .1
                .borrow_mut()
                .extend([Part::Bytes(b"cd"), Part::Done]);
        }
        calls.finish(true, true);
        let done = transfer(&calls, user(), job.clone()).await.unwrap();
        calls.done();
        let path = photo_path(&done, 0);
        let p = job.control.snapshot();
        assert!(p.file.is_none());
        if same {
            assert_eq!(fs::read(done.path.join(&path)).unwrap(), b"abcd");
            assert_eq!((p.bytes, p.files), (4, 1));
            assert!(
                fs::read_to_string(done.path.join("messages.html"))
                    .unwrap()
                    .contains(&path)
            );
        } else {
            assert!(path.starts_with("(File unavailable"));
            assert_eq!((p.bytes, p.files), (0, 0));
            assert_eq!(fs::read_dir(done.path.join("photos")).unwrap().count(), 0);
        }
    }
}

#[tokio::test]
async fn skipping_a_stalled_file_discards_only_its_partial_data() {
    let tmp = Temp::new();
    let job = tmp.job(Format::Both);
    let calls = with_media(&job, vec![photo_msg(1, 31, 1), photo_msg(2, 32, 1)]);
    calls.1.borrow_mut().extend([
        Part::Bytes(b"ab"),
        Part::Skip(job.control.clone()),
        Part::Bytes(b"next"),
        Part::Done,
    ]);
    calls.finish(true, true);
    let done = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        transfer(&calls, user(), job),
    )
    .await
    .unwrap()
    .unwrap();
    calls.done();
    assert!(photo_path(&done, 0).starts_with("(File unavailable"));
    assert_eq!(
        fs::read(done.path.join(photo_path(&done, 1))).unwrap(),
        b"next"
    );
    assert_eq!(fs::read_dir(done.path.join("photos")).unwrap().count(), 1);
}

#[tokio::test]
async fn unavailable_reference_can_be_skipped_but_network_and_privacy_errors_cannot() {
    for error in [
        "VERSION_INVALID",
        "FILE_REFERENCE_EXPIRED",
        "TAKEOUT_INVALID",
    ] {
        let tmp = Temp::new();
        let job = tmp.job(Format::Both);
        let calls = with_media(&job, vec![photo_msg(1, 31, 1)]);
        calls
            .1
            .borrow_mut()
            .extend([Part::Bytes(b"ab"), Part::Error(error)]);
        if error == "FILE_REFERENCE_EXPIRED" {
            let mut msg = photo_msg(1, 31, 2);
            if let e::Message::Message(m) = &mut msg {
                m.noforwards = true;
            }
            refresh_photo(&calls, msg);
        }
        let unavailable = error == "VERSION_INVALID";
        calls.finish(unavailable, true);
        let result = transfer(&calls, user(), job.clone()).await;
        calls.done();
        assert!(job.control.snapshot().file.is_none());
        if unavailable {
            let done = result.unwrap();
            assert!(photo_path(&done, 0).starts_with("(File unavailable"));
            assert_eq!(done.files, 0);
        } else {
            assert!(result.is_err());
            assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 0);
        }
    }
}

#[tokio::test]
async fn channels_refresh_by_message_with_no_split_and_bound_the_number_of_retries() {
    let tmp = Temp::new();
    let mut job = tmp.job(Format::Json);
    let raw: e::InputPeer = t::InputPeerChannel {
        channel_id: 42,
        access_hash: 22,
    }
    .into();
    let peer = PeerRef::from(&raw);
    job.dialog.chat = peer.id.bot_api_dialog_id().unwrap();
    job.dialog.kind = "private_channel";
    let calls = Script::default();
    let msg = |reference| {
        let mut msg = photo_msg(1, 31, reference);
        if let e::Message::Message(m) = &mut msg {
            m.peer_id = t::PeerChannel { channel_id: 42 }.into();
        }
        msg
    };
    calls.begin(&job);
    calls.ranges(vec![range(1, 50), range(51, 200)]);
    calls.reply(
        takeout(ID, history(peer.into(), range(51, 200), 1)),
        page(vec![msg(1)], true),
    );
    calls.reply(
        takeout(
            ID,
            f::channels::GetMessages {
                channel: peer.into(),
                id: vec![t::InputMessageId { id: 1 }.into()],
            },
        ),
        page(vec![msg(2)], true),
    );
    calls.1.borrow_mut().extend([
        Part::Error("FILE_REFERENCE_EXPIRED"),
        Part::Error("FILE_REFERENCE_EXPIRED"),
    ]);
    calls.finish(true, true);
    let done = transfer(&calls, peer, job).await.unwrap();
    calls.done();
    assert_eq!(done.files, 0);
    assert!(photo_path(&done, 0).starts_with("(File unavailable"));
}
