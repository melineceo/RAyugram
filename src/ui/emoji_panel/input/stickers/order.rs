//! Stickers::getListByEmoji (data/stickers/data_stickers.cpp).
use super::{Library,Item,Shelf,emoji,Ratios};
use crate::telegram::stickers::packs::Reference;
use std::collections::{HashMap,HashSet};

const SLICE:i64=65536;

pub(super) fn single(text:&str)->Option<u32>{
    let hit=emoji::find(text)?;
    (usize::from(hit.byte_len)==text.len()).then(||emoji::keywords::base(hit.index))
}

fn mix<T>(values:Vec<T>,is_special:impl Fn(&T)->bool,premium:bool,r:Ratios)->Vec<T>{
    let size=values.len();
    let (special,normal):(Vec<_>,Vec<_>)=values.into_iter().partition(is_special);
    let mut result=Vec::with_capacity(size);
    let mut normal=normal.into_iter();
    let mut special=special.into_iter();
    if premium{
        while normal.len()>0 && special.len()>0{
            result.extend(normal.by_ref().take(r.normal_per_premium));
            if normal.len()>0 {result.extend(special.next());}
        }
    }
    result.extend(normal);
    result.extend(special.take(if premium{usize::MAX}else{r.premium_at_end}));
    result
}

fn set_id(item:&Item)->Option<i64>{
    match Reference::from_item(item){
        Some(Reference::Id(key))=>Some(key.id),
        _=>None,
    }
}

pub(super) fn collect(media:&Library,query:u32,cloud:&[Item],seed:u64,premium:bool,ratios:Ratios)->Vec<Item>{
    ranked(media, &[query], cloud, seed, premium, ratios)
}

// Single emoji search uses the full Telegram sticker-pack mapping. For a
// keyword/group match, AyuGram scans each document's primary alt instead.
pub(in crate::ui::emoji_panel) fn ranked<'a>(media:&'a Library,keys:&[u32],cloud:&'a [Item],seed:u64,premium:bool,ratios:Ratios)->Vec<Item>{
    if keys.is_empty(){return Vec::new();}
    let one = if let [id]=keys {Some(*id)}else{None};
    let installed=media.editor_sets().iter().filter_map(|s|match s.key{
        Shelf::Set(id,_)=>Some((id,s.installed)),
        _=>None,
    }).collect::<HashMap<_,_>>();
    let mut scored=Vec::new();
    let mut seen=HashSet::new();
    let mut from_own=HashSet::new();
    let mut counter=0;
    let random=|item:&Item|((item.doc.id() as u64 ^ seed) % SLICE as u64) as i64
        + if item.animated_sticker(){SLICE}else{0};
    let shelves=std::iter::once((Shelf::Recent,0)).chain(media.editor_sets().iter().map(|s|(s.key,s.installed)));
    for (key,date) in shelves{
        let Some(items)=media.items(key)else{continue;};
        let index=media.emoji_index.get(&key);
        let mut append=|item:&'a Item|{
            let id=item.doc.id();
            let adjusted=|date:i32|i64::from(if item.animated_sticker(){date}else{date/2});
            let score=if key==Shelf::Recent{
                index.and_then(|i|i.dates.get(&id)).copied().map(i64::from)
                    .or_else(||installed.get(&set_id(item)?).copied().map(adjusted))
                    .filter(|&n|n>0).unwrap_or_else(||6*SLICE+random(item))
            }else{
                from_own.insert(id);
                if date>1{adjusted(date)}else{
                    counter+=1;
                    (if item.animated_sticker(){6}else{5})*SLICE-counter
                }
            };
            if seen.insert(id){scored.push((score,item));}
        };
        if let Some(query)=one && let Some(index)=index.filter(|i|!i.labels.is_empty()){
            for (_,ids) in index.labels.iter().filter(|(s,_)|single(s)==Some(query)){
                for id in ids{
                    if let Some(item)=items.iter().find(|item|item.doc.id()==*id){append(item);}
                }
            }
        }else{
            for item in items.iter().filter(|item| emoji::find(&item.emoji)
                .is_some_and(|e|keys.contains(&emoji::keywords::base(e.index)))){append(item);}
        }
    }
    for item in cloud{
        if seen.insert(item.doc.id()){scored.push((random(item),item));}
    }
    scored.sort_by_key(|entry|std::cmp::Reverse(entry.0));
    mix(scored,|s|s.1.premium_sticker(),premium,ratios).into_iter()
        .filter(|(_,item)|!media.only_added || from_own.contains(&item.doc.id())
            || set_id(item).is_some_and(|id|installed.contains_key(&id)))
        .map(|(_,item)|item.clone()).collect()
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::telegram::stickers::{Set,Page,test_item,suggestions::Index};
    #[test]
    fn one_emoji_only_including_tones_and_sequences(){
        assert_eq!(single("👍🏾"),single("👍"));
        assert!(single("👩‍💻").is_some());
        for value in [""," ", "😺 ", "😺🐱", ":cat", "👍💤"]{assert_eq!(single(value),None);}
    }
    #[test]
    fn server_ratio_respects_non_premium_caps_and_empty_sides(){
        let mixed=|n,premium,ratios|mix((0..n).collect(),|v|*v%2==1,premium,ratios);
        let r=Ratios::default();
        assert_eq!(mixed(10,true,r),[0,2,1,4,6,3,8,5,7,9]);
        assert_eq!(mixed(6,false,r),[0,2,4]);
        let r=Ratios{normal_per_premium:0,premium_at_end:2};
        assert_eq!(mixed(6,true,r),[1,3,5,0,2,4]);
        assert_eq!(mixed(6,false,r),[0,2,4,1,3]);
        assert_eq!(mix(vec![1,3],|_|true,true,r),[1,3]);
        assert!(mix(vec![1,3],|_|true,false,Ratios::default()).is_empty());
    }
    #[test]
    fn keyword_filters_by_main_emoji_and_ranks_by_date_without_stale_cloud_items() {
        use super::super::Matches;
        let mut media=Library::default();
        let mut one=test_item(1);
        one.emoji="🐈".into();
        let mut two=test_item(2);
        two.emoji="🦁".into();
        let mut three=test_item(3);
        three.emoji="😺".into();
        media.page(Shelf::Recent,Ok(Page::Indexed(vec![one,two,three],Index{
            labels:vec![("😺".into(),vec![2,3])],
            dates:[(1,100),(2,300),(3,200)].into(),
        })));
        let keys=[single("🐈").unwrap(),single("😺").unwrap()];
        let mut matches=Matches::default();
        let ids=matches.ranked(&media,&keys).into_iter().map(|i|i.doc.id()).collect::<Vec<_>>();
        assert_eq!(ids,[3,1]);
        let mut requests=Vec::new();
        let mut update=|keys:&[u32],now|matches.update(keys,Some((7,8)),now,|cmd|requests.push(cmd));
        assert!(update(&keys,0.));
        assert!(!update(&keys,1.));
        assert!(update(&keys[..1],2.));
        let [crate::telegram::Command::StickersByEmoji(first),crate::telegram::Command::StickersByEmoji(second)]=requests.as_slice()else{panic!()};
        assert_eq!(first.emoji,"🐈😺");
        assert!(first.reply.is_closed());
        assert!(!second.reply.is_closed());
    }
    #[test]
    fn secondary_emoji_dates_installed_only_and_document_deduplication(){
        let mut media=Library::default();
        let set=Shelf::Set(7,8);
        media.page(Shelf::Installed,Ok(Page::Sets(vec![
            Set{key:set,creator:false,installed:1700000001,hash:4,title:"set".into(),
                info:crate::telegram::forum::IconPack{set:crate::telegram::stickers::test_set(42,4,false),cover:None}}
        ])));
        let index=Index{labels:vec![("🦁".into(),vec![5]),("😺".into(),vec![5,6,7])],dates:Default::default()};
        let mut five=test_item(5);
        five.emoji="🦁".into();
        media.page(set,Ok(Page::Indexed(vec![five.clone(),test_item(6),test_item(7)],index)));
        media.page(Shelf::Recent,Ok(Page::Indexed(vec![five,test_item(8)],Index{
            labels:vec![("😺".into(),vec![5,8])],dates:[(8,1700000010),(5,1700000012)].into(),
        })));
        let ids=|media:&Library|collect(media,single("😺").unwrap(),&[test_item(9),test_item(5)],0,true,Default::default())
            .iter().map(|i|i.doc.id()).collect::<Vec<_>>();
        assert_eq!(ids(&media),[5,8,6,7,9]);
        media.only_added=true;
        assert_eq!(ids(&media),[5,6,7]);
    }
}
