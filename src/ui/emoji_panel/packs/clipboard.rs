//! Telegram Desktop MIME formats shared by the sticker panel and InputField.
use super::*;

#[cfg(windows)]
fn formats()->Option<(u32,u32)>{
    Some((clipboard_win::register_format("application/x-td-field-text")?.get(),
          clipboard_win::register_format("application/x-td-field-tags")?.get()))
}
#[cfg(all(windows, not(test)))]
pub(in crate::ui) fn write(alt:&str,encoded:&[u8])->Option<()>{
    use clipboard_win::{Clipboard,raw};
    let (text,tags)=formats()?;
    let _clip=Clipboard::new_attempts(5).ok()?;
    raw::set_string(alt).ok()?;
    raw::set_without_clear(text,alt.as_bytes()).ok()?;
    raw::set_without_clear(tags,encoded).ok()
}

#[cfg(windows)]
pub(in crate::ui) fn read(plain:&str)->Option<Vec<u8>>{
    use clipboard_win::{Clipboard,raw};
    let (text,tags)=formats()?;
    let _clip=Clipboard::new().ok()?;
    let get=|format|{
        let size=raw::size(format)?.get();
        if size>4*1024*1024{return None;}
        let mut bytes=vec![0;size];
        let count=raw::get(format,&mut bytes).ok()?;
        bytes.truncate(count);
        Some(bytes)
    };
    let value=get(text)?;
    if !value.starts_with(plain.as_bytes()) || !value[plain.len()..].iter().all(|&b|b==0){return None;}
    get(tags)
}

pub(super) fn copy_emoji(ui:&Ui,app:&mut App,item:Item){
    use crate::text::{entities::{Entity,EntityKind,TextWithEntities}, offsets::{Utf16Range,utf16_len}};
    let range=Utf16Range::new(0,utf16_len(&item.emoji));
    let kind=EntityKind::CustomEmoji{document_id:item.doc.id()};
    let rich=TextWithEntities{text:item.emoji,entities:vec![Entity::new(kind,range)]};
    crate::ui::chats::field::clipboard::copy(ui.ctx(),&rich,app.account.id);
}

pub(in crate::ui) fn allows(app:&App,chat:i64,id:i64,plain:&str)->bool{
    app.emoji_panel.media.document(id).or_else(||app.emoji_panel.custom_recents.iter()
        .find(|i|i.doc.id()==id)).is_some_and(|i|i.emoji==plain &&
            (app.account.premium||chat==app.account.id||i.free_custom_emoji()))
}
