use super::*;

fn permitted(own: bool, premium: bool, protected: bool) -> bool {
    own || premium && !protected
}

pub(super) async fn download_allowed(
    client: &Client,
    peer: PeerRef,
    protected: bool,
    users: &[tl::enums::User],
) -> bool {
    if peer.id == grammers_session::types::PeerId::self_user() {
        return true;
    }
    let resolved;
    let me = if let Some(me) = users.iter().find_map(|u| match u {
        tl::enums::User::User(raw) if raw.is_self => Some(raw),
        _ => None,
    }) {
        me
    } else {
        let Ok(user) = client.get_me().await else {
            return false;
        };
        resolved = user.raw;
        let tl::enums::User::User(ref me) = resolved else {
            return false;
        };
        me
    };
    let own = peer.id.kind() == PeerKind::User && peer.id.bare_id() == Some(me.id);
    permitted(own, me.premium, protected)
}

/// Re-fetch permission and identity when saving, including after an expired
/// file reference. A story can have been edited since the player opened.
pub(crate) async fn for_save(
    client: &Client,
    peer: PeerRef,
    id: i32,
    expected: i64,
) -> Result<Media> {
    let (story, users, _) = super::fetch_with_archive(client, peer, id, true).await?;
    ensure!(
        download_allowed(client, peer, story.noforwards, &users).await,
        "Сохранение этой истории недоступно"
    );
    let media = Media::from_raw(story.media).context("Файл истории недоступен")?;
    let actual = match &media {
        Media::Photo(photo) => photo.id(),
        Media::Document(doc)
            if doc
                .mime_type()
                .is_some_and(|mime| mime.starts_with("video/")) =>
        {
            doc.id()
        }
        _ => bail!("Формат истории не поддерживается"),
    };
    ensure!(
        actual == expected,
        "История изменилась. Откройте её заново."
    );
    Ok(media)
}

#[tokio::test]
async fn original_download_replaces_only_after_complete_transfer() {
    let dir = std::env::temp_dir().join(format!("story-save-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let destination = dir.join("chosen.mp4");
    tokio::fs::write(&destination, b"old").await.unwrap();
    for expected in [11, 3] {
        let temp = VideoFile(dir.join("partial"));
        let mut file = tokio::fs::File::create_new(&temp.0).await.unwrap();
        file.write_all(b"new").await.unwrap();
        let result = crate::telegram::verify_download(file, 3, Some(expected))
            .await
            .and_then(|_| {
                crate::storage::atomic::replace_file(&temp.0, &destination).map_err(Into::into)
            });
        assert_eq!(result.is_ok(), expected == 3);
        drop(temp);
        assert!(!dir.join("partial").exists());
        assert_eq!(
            tokio::fs::read(&destination).await.unwrap(),
            if expected == 3 { b"new" } else { b"old" }
        );
    }
    tokio::fs::remove_file(destination).await.unwrap();
    tokio::fs::remove_dir(dir).await.unwrap();
}

#[test]
fn saving_requires_premium_and_permission_except_on_own_stories() {
    for premium in [false, true] {
        for protected in [false, true] {
            assert!(permitted(true, premium, protected));
            assert_eq!(permitted(false, premium, protected), premium && !protected);
        }
    }
}
