//! Language selection and keyword changes, matching chat_helpers/emoji_keywords.cpp.
//! The dictionaries are public. Only the locale identifiers are used to request
//! them; text being typed in the composer stays local.
use grammers_client::Client;
use grammers_tl_types::{enums as e,functions::messages as f};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Default,Debug,Clone)]
pub struct Words(pub BTreeMap<String,BTreeMap<String,Vec<String>>>);

#[cfg(test)]
impl<const N:usize> From<[(String,Vec<String>);N]> for Words {
    fn from(value:[(String,Vec<String>);N])->Self{
        Self(BTreeMap::from([("ru".to_owned(),BTreeMap::from(value))]))
    }
}

pub fn languages()->Vec<String>{
    let mut ids=BTreeSet::from(["en".to_owned(),"ru".to_owned()]);
    #[cfg(windows)] {
        use windows_sys::Win32::{Globalization::{GetUserDefaultLocaleName,LCIDToLocaleName},UI::Input::KeyboardAndMouse::GetKeyboardLayout};
        let mut add=|buf:&[u16],written:i32|{
            if written>1 && written as usize<=buf.len(){
                let locale=String::from_utf16_lossy(&buf[..written as usize-1]);
                if let Some(first)=locale.split('-').next().filter(|part|!part.is_empty()){
                    ids.insert(first.to_lowercase());
                    ids.insert(locale);
                }
            }
        };
        let mut buf=[0u16;85];
        // SAFETY: both locale APIs are given the exact writable buffer length.
        // A zero thread id queries the calling UI thread's keyboard language.
        let system=unsafe{GetUserDefaultLocaleName(buf.as_mut_ptr(),buf.len()as i32)};
        add(&buf,system);
        let language=unsafe{GetKeyboardLayout(0)} as usize as u32 & 0xffff;
        let keyboard=unsafe{LCIDToLocaleName(language,buf.as_mut_ptr(),buf.len()as i32,0)};
        add(&buf,keyboard);
    }
    ids.into_iter().collect()
}

fn merge(words:&mut BTreeMap<String,Vec<String>>,list:Vec<e::EmojiKeyword>){
    for item in list{
        let (key,mut values,deleted)=match item{
            e::EmojiKeyword::Keyword(v)=>(v.keyword,v.emoticons,false),
            e::EmojiKeyword::Deleted(v)=>(v.keyword,v.emoticons,true),
        };
        let key=key.trim().to_lowercase();
        if key.is_empty(){continue;}
        if deleted{
            if let Some(row)=words.get_mut(&key){
                row.retain(|s|!values.contains(s));
                if row.is_empty(){words.remove(&key);}
            }
        }else{
            let row=words.entry(key).or_default();
            row.append(&mut values);
        }
    }
}

pub async fn fetch(client:&Client,lang_codes:Vec<String>)->Words {
    let mut languages=client.invoke(&f::GetEmojiKeywordsLanguages{lang_codes}).await.unwrap_or_default()
        .into_iter().map(|e::EmojiLanguage::Language(v)|v.lang_code)
        .collect::<BTreeSet<_>>();
    if languages.is_empty(){languages.extend(["en".to_owned(),"ru".to_owned()]);}
    let mut jobs=tokio::task::JoinSet::new();
    for lang_code in languages{
        let c=client.clone();
        jobs.spawn(async move{
            let e::EmojiKeywordsDifference::Difference(pack)=c.invoke(&f::GetEmojiKeywords{lang_code:lang_code.clone()}).await.ok()?;
            let mut words=BTreeMap::new();
            merge(&mut words,pack.keywords);
            Some((lang_code,words))
        });
    }
    let mut out=Words::default();
    while let Some(item)=jobs.join_next().await {
        if let Ok(Some((id,words)))=item {out.0.insert(id,words);}
    }
    out
}
