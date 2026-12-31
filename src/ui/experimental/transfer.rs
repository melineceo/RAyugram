//! Desktop's tdesktop-flags interchange format. Read a bounded stream before
//! parsing and validate all understood option types before mutating anything.
use super::{Action,OPTIONS,Settings};
use base64::{Engine,engine::general_purpose::{URL_SAFE,URL_SAFE_NO_PAD}};
use flate2::{Compression,read::ZlibDecoder,write::ZlibEncoder};
use std::io::{Read,Write};
use serde_json::{Map,Value};
type Values=Map<String,Value>;
const PREFIX:&str="tdesktop-flags:";
const LIMIT:usize=65536;

pub(super) fn values(settings:&mut Settings)->Values{
    let mut map=Values::new();
    for e in OPTIONS{
        if let Action::Flag(get)=e.action && *get(settings){
            map.insert(e.id.into(),Value::Bool(true));
        }
    }
    if !settings.ai_apply_tone_slug.is_empty(){map.insert("ai-apply-tone-slug".into(),Value::String(settings.ai_apply_tone_slug.clone()));}
    let link=&settings.experimental.favorite_link;
    if !link.is_empty(){map.insert("folder-favorite-link".into(),Value::String(link.clone()));}
    map
}

pub(super) fn encode(data:&Values)->Option<String>{
    let raw=serde_json::to_vec(data).ok()?;
    if raw.len()>LIMIT{return None;}
    let mut z=ZlibEncoder::new((raw.len() as u32).to_be_bytes().to_vec(),Compression::best());
    z.write_all(&raw).ok()?;
    Some(format!("{PREFIX}{}",URL_SAFE_NO_PAD.encode(z.finish().ok()?)))
}
fn decode(raw:&str)->Option<Values>{
    let text=raw.strip_prefix(PREFIX)?;
    if text.len()>LIMIT*2{return None;}
    let bytes=URL_SAFE_NO_PAD.decode(text).or_else(|_|URL_SAFE.decode(text)).ok()?;
    let size=u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?)as usize;
    if !(2..=LIMIT).contains(&size){return None;}
    let mut out=Vec::with_capacity(size);
    ZlibDecoder::new(&bytes[4..]).take(size as u64+1).read_to_end(&mut out).ok()?;
    if out.len()!=size{return None;}
    serde_json::from_slice(&out).ok()
}
pub(super) fn read_clipboard()->Option<Values>{
    let s=arboard::Clipboard::new().ok()?.get_text().ok()?;
    decode(&s)
}

pub(super) fn apply(settings:&mut Settings,data:&Values)->bool{
    if OPTIONS.iter().any(|e|matches!(e.action,Action::Flag(_)) && data.get(e.id).is_some_and(|v|!v.is_boolean())){return false;}
    let link=match data.get("folder-favorite-link"){
        None=>"",
        Some(Value::String(s)) if s.trim().is_empty()||super::favorite::valid(s.trim())=>s.trim(),
        _=>return false,
    };
    let tone=match data.get("ai-apply-tone-slug"){
        None=>"",
        Some(Value::String(s)) if s.len()<=512 && !s.chars().any(char::is_control)=>s.as_str(),
        _=>return false,
    };
    settings.ai_apply_tone_slug=tone.to_owned();
    settings.experimental.favorite_link=link.to_owned();
    for e in OPTIONS{
        if let Action::Flag(get)=e.action {
            *get(settings)=data.get(e.id).and_then(Value::as_bool).unwrap_or_default();
        }
    }
    true
}

#[test]
fn experimental_import_is_transactional_and_ignores_unrelated_settings(){
    let mut settings=Settings::default();
    settings.experimental.mute_icon=true;
    let mut data=values(&mut settings);
    data.insert("foreign-platform-flag".into(),Value::Bool(true));
    let wire=encode(&data).unwrap();
    assert_eq!(decode(&wire),Some(data.clone()));
    assert!(decode(&wire[..wire.len()-2]).is_none());
    assert!(decode("tdesktop-flags:_____w").is_none());
    assert!(decode("{}").is_none());
    settings.forum_hide_chats_list=true;
    settings.experimental.mute_icon=false;
    let mut invalid=data.clone();
    invalid.insert("new-windows-size-as-first".into(),Value::String("true".into()));
    assert!(!apply(&mut settings,&invalid));
    assert!(settings.forum_hide_chats_list && !settings.experimental.mute_icon);
    assert!(apply(&mut settings,&data));
    assert!(!settings.forum_hide_chats_list && settings.experimental.mute_icon);
    assert_eq!(values(&mut settings).len(),1);
}
