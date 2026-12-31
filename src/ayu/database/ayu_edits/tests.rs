use super::super::{Command, open_database, process};
use super::*;
use crate::text::entities::EntityKind;
use grammers_tl_types::{Serializable, types::MessageEntityBold};

struct Fixture(std::path::PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
async fn fixture() -> Fixture {
    let path = std::env::temp_dir().join(format!("rayu-edits-{}.db", uuid::Uuid::new_v4()));
    let db = libsql::Builder::new_local(&path)
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    db.execute_batch(
        "CREATE TABLE EditedMessage(
        fakeId INTEGER PRIMARY KEY, userId,dialogId,peerId,messageId,date,fromId,flags,editDate,
        entityCreateDate,text,textEntities);
        INSERT INTO EditedMessage VALUES
        (1,3,-88,88,7,100,88,16384,105,105,'Первый',NULL),
        (2,3,-88,88,7,100,88,49152,105,109,'Второй',NULL),
        (3,3,-88,88,7,100,88,49152,109,110,'Третий',NULL),
        (4,5,-88,88,7,100,88,16384,0,103,'Другой профиль',NULL),
        (5,3,-88,88,7,101,88,16384,0,103,'Другая дата',NULL),
        (6,3,-88,88,7,100,99,0,0,103,'Другой автор',NULL),
        (7,3,-88,88,7,100,88,0,0,103,'Повреждено',x'15c4b51cffffffff'),
        (8,3,99,99,8,100,99,0,0,103,'Бот',NULL),
        (9,3,123,123,8,100,123,0,0,103,'Чат',NULL),
        (10,3,123,123,8,100,3,0,0,103,'Своё',NULL),
        (11,3,-88,88,7,100,88,2097152,0,103,'Скрытое',NULL);",
    )
    .await
    .unwrap();
    let bold: Vec<MessageEntity> = vec![
        MessageEntityBold {
            offset: 0,
            length: 6,
        }
        .into(),
    ];
    db.execute(
        "UPDATE EditedMessage SET textEntities=?1 WHERE fakeId=1",
        params![bold.to_bytes()],
    )
    .await
    .unwrap();
    Fixture(path)
}
const CHAT: i64 = -1000000000088;
const KEY: Key = Key {
    message: 7,
    posted: 100,
    author: 88,
};

#[tokio::test]
async fn opt_in_import_is_read_only_deduplicated_and_bound_to_profile_post_time_and_author() {
    let fixture = fixture().await;
    let bytes = std::fs::read(&fixture.0).unwrap();
    let mut db = open_database(Path::new(":memory:")).await.unwrap();
    let allow = HashSet::from([123]);
    let first = import(&db, 3, &fixture.0, Some(&allow)).await.unwrap();
    assert_eq!(
        first,
        Counts {
            added: 6,
            skipped: 4
        }
    );
    assert_eq!(
        import(&db, 3, &fixture.0, Some(&allow))
            .await
            .unwrap()
            .added,
        0
    );
    assert_eq!(std::fs::read(&fixture.0).unwrap(), bytes);
    assert!(keys(&db, 3, CHAT).await.unwrap().imported.contains(&KEY));
    for (account, chat) in [(5, CHAT), (3, -89), (3, 99)] {
        assert!(keys(&db, account, chat).await.unwrap().imported.is_empty());
    }
    assert_eq!(keys(&db, 3, 123).await.unwrap().imported.len(), 1);
    let p = page(&db, 3, CHAT, KEY, None).await.unwrap();
    assert_eq!(p.rows.len(), 3);
    assert_eq!(p.rows[0].1.edit_date, Some(109));
    assert_eq!(p.rows[2].1.edit_date, None);
    assert_eq!(p.rows[2].1.saved_at, 105);
    assert_eq!(p.rows[2].1.formatted.text, "Первый");
    assert_eq!(p.rows[2].1.formatted.entities[0].kind, EntityKind::Bold);
    assert!(
        page(&db, 3, CHAT, Key { posted: 200, ..KEY }, None)
            .await
            .unwrap()
            .rows
            .is_empty()
    );
    let mut revision = p.rows[0].1.clone();
    revision.sender_id = Some(CHAT);
    revision.post_author = Some("Автор".into());
    for i in 0..52 {
        if i > 0 {
            revision.formatted =
                crate::text::entities::TextWithEntities::plain(format!("Вариант {i}"));
        }
        process(
            &mut db,
            Path::new("."),
            Command::SaveRevision {
                account_id: 3,
                chat_id: CHAT,
                message_id: 7,
                revision: revision.clone(),
            },
            &mut None,
            &Default::default(),
        )
        .await
        .unwrap();
    }
    let mut before = None;
    let mut history = vec![];
    for size in [20, 30, 4] {
        let p = page(&db, 3, CHAT, KEY, before).await.unwrap();
        assert_eq!(p.rows.len(), size);
        history.extend(p.rows);
        before = p.before;
    }
    assert!(before.is_none());
    assert!(history.windows(2).all(|w| w[0].0 > w[1].0));
    assert_eq!(history[51].1.post_author.as_deref(), Some("Автор"));
    assert_eq!(history.last().unwrap().1.formatted.text, "Первый");
    let temp = std::env::temp_dir().join(format!("rayu-edits-clean-{}", uuid::Uuid::new_v4()));
    process(
        &mut db,
        &temp,
        Command::ClearAccount(3),
        &mut None,
        &Default::default(),
    )
    .await
    .unwrap();
    let keys = keys(&db, 3, CHAT).await.unwrap();
    assert!(keys.imported.is_empty() && keys.local.is_empty());
}

#[tokio::test]
async fn wrong_schema_or_failed_write_leaves_no_partial_import() {
    let fixture = fixture().await;
    let db = open_database(Path::new(":memory:")).await.unwrap();
    db.execute_batch(
        "CREATE TRIGGER stop_import BEFORE INSERT ON imported_edits
        WHEN NEW.saved_at=109 BEGIN SELECT RAISE(ABORT,'db full'); END;",
    )
    .await
    .unwrap();
    assert!(import(&db, 3, &fixture.0, None).await.is_err());
    assert!(keys(&db, 3, CHAT).await.unwrap().imported.is_empty());
    db.execute("DROP TRIGGER stop_import", ()).await.unwrap();
    let source = libsql::Builder::new_local(&fixture.0)
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    source
        .execute_batch("DROP TABLE EditedMessage; CREATE VIEW EditedMessage AS SELECT 1;")
        .await
        .unwrap();
    assert!(import(&db, 3, &fixture.0, None).await.is_err());
    assert!(keys(&db, 3, CHAT).await.unwrap().imported.is_empty());
}
