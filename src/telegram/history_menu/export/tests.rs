use super::{
    output::Writer,
    record::{Names, Record},
    *,
};
use grammers_tl_types::types as t;
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("rayugram-export-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub(super) fn job(&self, format: Format) -> Job {
        Job {
            dialog: Dialog {
                account: 4,
                generation: 7,
                chat: 8,
                title: "Канал <&>".into(),
                kind: "personal_chat",
                topic: None,
            },
            options: Options {
                format,
                folder: self.0.clone(),
                ..Default::default()
            },
            control: Arc::default(),
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        assert!(
            self.0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("rayugram-export-test-")
        );
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn record(job: &Job, id: i32) -> Record {
    let mut message = crate::telegram::message_tests::incoming(
        t::PeerUser { user_id: 8 }.into(),
        "😸 курс <script>",
    );
    message.id = id;
    message.date = 1728653821;
    message.entities = Some(vec![
        t::MessageEntityBold {
            offset: 3,
            length: 4,
        }
        .into(),
    ]);
    let names = Names::load(&job.dialog, vec![], vec![]);
    Record::message(&message, &names, &job.dialog)
}
fn contents(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative)).unwrap()
}

#[test]
fn source_size_steps_media_defaults_and_half_open_limits() {
    let mut o = Options::default();
    assert_eq!(o.format, Format::Html);
    assert_eq!(o.max_bytes(), 8 * MB);
    let mut previous = 0;
    for i in 0..100 {
        let size = size_mb(i);
        assert!(size > previous);
        previous = size;
    }
    for (i, size) in [
        (0, 1),
        (9, 10),
        (10, 12),
        (29, 50),
        (30, 55),
        (39, 100),
        (59, 300),
        (69, 500),
        (79, 1000),
        (89, 2000),
        (99, 4000),
    ] {
        assert_eq!(size_mb(i), size);
    }
    for kind in Kind::ALL {
        assert_eq!(
            attachments::policy(&o, kind, 4 * MB).is_none(),
            kind == Kind::Photo
        );
        o.media[kind as usize] = true;
        assert!(attachments::policy(&o, kind, 8 * MB).is_none());
        assert!(attachments::policy(&o, kind, 8 * MB + 1).is_some());
        assert!(attachments::policy(&o, kind, 0).is_some());
    }
    o.from = Some(200);
    o.till = Some(300);
    assert!(!o.contains(199) && o.contains(200) && o.contains(299) && !o.contains(300));
}

#[test]
fn json_and_html_match_utf16_entities_escape_markup_and_link_across_pages() {
    let temp = Temp::new();
    let job = temp.job(Format::Both);
    let mut writer = Writer::new(&job).unwrap();
    let mut r = record(&job, 1);
    assert_eq!(r.value["text_entities"][1]["text"], "курс");
    writer.append(&job, &r).unwrap();
    for id in 2..=1000 {
        r.id = id;
        r.value["id"] = json!(id);
        writer.append(&job, &r).unwrap();
    }
    let mut last = record(&job, 1001);
    last.value["reply_to_message_id"] = json!(3);
    last.value["text"] = json!([{"type":"text_link","text":"test","href":"javascript:alert(1)"},
        {"type":"spoiler","text":"<private>"},{"type":"link","text":"https://example.org/?a=1&b=2"}]);
    last.value["reactions"] =
        json!([{"type":"emoji","emoji":"❤","count":2,"recent":[{"from":"A","from_id":"user4"}]}]);
    writer.append(&job, &last).unwrap();
    let done = writer.finish(&job).unwrap();
    assert_eq!(done.messages, 1001);
    let first = contents(&done.path, "messages.html");
    let next = contents(&done.path, "messages2.html");
    assert!(first.contains("messages2.html") && first.contains("<strong>курс</strong>"));
    assert!(first.contains("clearfix joined") && first.contains("&lt;script&gt;"));
    assert!(next.contains("messages.html#go_to_message3") && next.contains("Previous messages"));
    assert!(
        next.contains("ShowSpoiler(this)")
            && next.contains("&lt;private&gt;")
            && next.contains("reaction active")
    );
    assert!(next.contains("https://example.org/?a=1&amp;b=2") && !next.contains("javascript:"));
    assert!(contents(&done.path, "js/script.js").contains("function GoToMessage("));
    assert!(contents(&done.path, "css/style.css").contains(".history"));
    assert!(done.path.join("images/media_video@2x.png").is_file());
    let json: Value = serde_json::from_str(&contents(&done.path, "result.json")).unwrap();
    assert_eq!(json["name"], job.dialog.title);
    assert_eq!(json["id"], 8);
    assert_eq!(json["messages"].as_array().unwrap().len(), 1001);
    assert_eq!(json["messages"][1000], last.value);
    assert_eq!(job.control.snapshot().messages, 1001);
}

#[test]
fn names_and_occupied_folders_are_never_overwritten() {
    let temp = Temp::new();
    fs::write(temp.0.join("messages.html"), "previous").unwrap();
    let job = temp.job(Format::Html);
    let mut writer = Writer::new(&job).unwrap();
    let mut r = record(&job, 1);
    assert!(writer.stage.create("../private").is_err());
    assert!(writer.stage.create("photos/../private").is_err());
    for expected in ["files/1 #%25.txt", "files/1 #%25 (1).txt"] {
        let (name, _) = attachments::create_file(&writer.stage, Kind::File, "1 #%25.txt").unwrap();
        assert_eq!(name, expected);
        r.value["file"] = json!(name);
    }
    writer.append(&job, &r).unwrap();
    let a = writer.finish(&job).unwrap();
    let job = temp.job(Format::Json);
    let b = Writer::new(&job).unwrap().finish(&job).unwrap();
    assert_ne!(a.path, b.path);
    assert!(
        b.path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("(1)")
    );
    assert_eq!(contents(&temp.0, "messages.html"), "previous");
    assert!(contents(&a.path, "messages.html").contains("files/1%20%23%2525%20(1).txt"));
    assert!(!a.path.join("result.json").exists());
    assert!(!b.path.join("messages.html").exists());
    let json: Value = serde_json::from_str(&contents(&b.path, "result.json")).unwrap();
    assert_eq!(json["messages"], json!([]));
}

#[test]
fn cancel_drops_unpublished_files_and_rejects_other_accounts() {
    let temp = Temp::new();
    let job = temp.job(Format::Both);
    assert!(job.dialog.matches(4, 7, 8));
    assert!(!job.dialog.matches(4, 8, 8));
    assert!(!job.dialog.matches(5, 7, 8));
    assert!(!job.dialog.matches(4, 7, 9));
    let mut writer = Writer::new(&job).unwrap();
    writer.append(&job, &record(&job, 1)).unwrap();
    job.control.cancel();
    assert!(writer.append(&job, &record(&job, 2)).is_err());
    assert!(writer.finish(&job).is_err());
    assert!(fs::read_dir(&temp.0).unwrap().next().is_none());
}
