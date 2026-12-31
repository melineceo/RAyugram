//! Emoji mappings in messages.stickerSet and messages.recentStickers are
//! many-to-many. A document's primary alt alone is not enough to match them.
use super::{Client, Item, tl};
use tl::{enums as e,functions as f};
use std::collections::HashMap;

#[derive(Debug,Clone,Default)]
pub(crate) struct Index{
    pub labels:Vec<(String,Vec<i64>)>,
    pub dates:HashMap<i64,i32>,
}
impl Index{
    pub(crate) fn new(packs:Vec<e::StickerPack>,docs:&[e::Document],dates:Vec<i32>)->Self{
        let labels=packs.into_iter().map(|e::StickerPack::Pack(p)|(p.emoticon,p.documents)).collect();
        let dates=docs.iter().zip(dates).filter_map(|(doc,date)|{
            if let e::Document::Document(d)=doc && date>0{Some((d.id,date))}else{None}
        }).collect();
        Self{labels,dates}
    }
}

#[derive(Default,Debug)]
pub(crate) struct ResultPage{
    pub hash:i64,
    pub items:Vec<Item>,
    pub ratios:Option<Ratios>,
}
#[derive(Debug,Clone,Copy)]
pub(crate) struct Ratios{
    pub normal_per_premium:usize,
    pub premium_at_end:usize,
}
impl Default for Ratios{
    fn default()->Self{Self{normal_per_premium:2,premium_at_end:0}}
}

async fn ratios(client:&Client)->Option<Ratios>{
    let e::help::AppConfig::Config(config)=client.invoke(&f::help::GetAppConfig{hash:0}).await.ok()? else{return None;};
    let e::Jsonvalue::JsonObject(data)=config.config else{return None;};
    let mut result=Ratios::default();
    for e::JsonobjectValue::JsonObjectValue(item) in data.value{
        let e::Jsonvalue::JsonNumber(n)=item.value else{continue;};
        match item.key.as_str(){
            "stickers_normal_by_emoji_per_premium_num"=>result.normal_per_premium=n.value as usize,
            "stickers_premium_by_emoji_num"=>result.premium_at_end=n.value as usize,
            _=>{}
        }
    }
    Some(result)
}

#[derive(Debug)]
pub(crate) struct Load{
    pub account:i64,
    pub generation:u64,
    pub emoji:String,
    pub hash:i64,
    pub config:bool,
    pub reply:tokio::sync::oneshot::Sender<Result<Option<ResultPage>,String>>,
}

impl Load{
    pub(crate) async fn execute(mut self,client:Client,ctx:eframe::egui::Context){
        // Callers derive this key exclusively from the Unicode emoji catalogue.
        // The user's draft and partial keyword strings are never included.
        let request=f::messages::GetStickers{emoticon:self.emoji,hash:self.hash};
        let config=self.config;
        let run=async{
            let (stickers,ratios)=tokio::join!(
                client.invoke(&request),
                async{if config{
                    tokio::time::timeout(std::time::Duration::from_millis(900),ratios(&client)).await.ok().flatten()
                }else{None}},
            );
            Ok(match stickers.map_err(|e|e.to_string())?{
                e::messages::Stickers::Stickers(s)=>Some(ResultPage{
                    hash:s.hash,items:s.stickers.into_iter().filter_map(Item::from_raw).collect(),ratios,
                }),
                _=>None,
            })
        };
        tokio::select!{
            biased;
            _=self.reply.closed()=>{},
            result=run=>{if self.reply.send(result).is_ok(){ctx.request_repaint();}}
        }
    }
}
impl Item{
    pub(crate) fn animated_sticker(&self)->bool{
        matches!(&self.doc.raw.document,Some(e::Document::Document(raw))
            if matches!(raw.mime_type.as_str(),"application/x-tgsticker"|"video/webm"))
    }
    pub(crate) fn premium_sticker(&self)->bool{
        matches!(&self.doc.raw.document,Some(e::Document::Document(raw))
            if raw.video_thumbs.iter().flatten().any(|v|matches!(v,e::VideoSize::Size(s)if s.r#type=="f")))
    }
}
