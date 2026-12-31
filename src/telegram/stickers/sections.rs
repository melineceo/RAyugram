//! Source order for GifsListWidget::fillIcons. Configured emoji are
//! searchable only when Telegram has supplied their animated documents.
use super::{Client, Duration, Item, tl};
use std::collections::HashMap;

async fn configured(client:&Client)->Option<Vec<String>>{
    use tl::enums::{JsonobjectValue::JsonObjectValue, Jsonvalue::*};
    let tl::enums::help::AppConfig::Config(config)=client.invoke(&tl::functions::help::GetAppConfig{hash:0}).await.ok()? else{return None;};
    let JsonObject(root)=config.config else{return None;};
    root.value.into_iter().find_map(|JsonObjectValue(entry)|{
        if entry.key!="gif_search_emojies"{return None;}
        let JsonArray(list)=entry.value else{return None;};
        Some(list.value.into_iter().filter_map(|e|match e{JsonString(s)=>Some(s.value),_=>None}).collect())
    })
}

fn indexed(preference:Option<Vec<String>>, packs:Vec<tl::enums::StickerPack>, docs:Vec<Item>)->Vec<Item>{
    let keys=preference.unwrap_or_else(||["👍","😘","😍","😡","🥳","😂","😮","🙄","😎","👎"].map(String::from).to_vec());
    let norm=|e:&str|e.replace('\u{fe0f}',"");
    let mut ids=HashMap::new();
    for tl::enums::StickerPack::Pack(pack) in packs{
        if let Some(&id)=pack.documents.first(){ids.entry(norm(&pack.emoticon)).or_insert(id);}
    }
    let mut items=docs.into_iter().map(|item|{
        if !item.emoji.is_empty(){ids.entry(norm(&item.emoji)).or_insert(item.doc.id());}
        (item.doc.id(),item)
    }).collect::<HashMap<_,_>>();
    keys.into_iter().filter_map(|key|{
        let mut item=items.remove(ids.get(&norm(&key))?)?;
        item.emoji=key;
        Some(item)
    }).collect()
}

pub(super) async fn gifs(client:&Client)->anyhow::Result<Vec<Item>>{
    let get=tl::functions::messages::GetStickerSet{
        stickerset:tl::enums::InputStickerSet::AnimatedEmoji,hash:0,
    };
    let (set,order)=tokio::join!(client.invoke(&get),tokio::time::timeout(Duration::from_secs(2),configured(client)));
    let tl::enums::messages::StickerSet::Set(set)=set? else{return Ok(Vec::new());};
    Ok(indexed(order.ok().flatten(),set.packs,set.documents.into_iter().filter_map(Item::from_raw).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::stickers::test_item;
    #[test]
    fn server_order_and_pack_aliases_override_alts_without_guessed_documents(){
        let docs=||{
            let mut first=test_item(1);
            first.emoji="😂".to_owned();
            let mut second=test_item(2);
            second.emoji="👍".to_owned();
            vec![first,second]
        };
        let aliases=vec![tl::types::StickerPack{emoticon:"❤️".to_owned(),documents:vec![2]}.into()];
        let order=indexed(Some(vec!["😂".into(),"❤".into(),"🐬".into(),"👍".into()]),aliases,docs());
        assert_eq!(order.iter().map(|i|(&*i.emoji,i.doc.id())).collect::<Vec<_>>(),[("😂",1),("❤",2)]);
        assert!(indexed(Some(vec![]),vec![],docs()).is_empty());
        assert_eq!(indexed(None,vec![],docs()).iter().map(|i|i.doc.id()).collect::<Vec<_>>(),[2,1]);
    }
}
