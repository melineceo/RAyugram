//! InputField::processInstantReplaces and SuggestionsController::getEmojiQuery.
//! Rust string edits use byte ranges. egui uses chars, Telegram uses UTF-16.
use super::emoji::{self,keywords};
use crate::text::{composer::DraftEmoji,offsets::{Utf16Range,utf16_len}};
use std::ops::Range;

#[derive(Debug,Clone,PartialEq,Eq)]
pub(super) enum Token {
    Colon(String),
    Exact(String),
    Emoji(u32,usize),
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub(super) struct Query {
    pub token:Token,
    pub bytes:Range<usize>,
    pub anchor:usize,
}

fn last_emoji(s:&str)->Option<(u32,usize)> {
    let mut start=s.len();
    let mut hit=None;
    // Only inspect the final grapheme-sized suffix. Include modifiers, flags
    // and ZWJ sequences rather than treating the last scalar as a new icon.
    for (at,_) in s.char_indices().rev().take(32){
        if let Some(e)=emoji::find(&s[at..]) && at+e.byte_len as usize==s.len(){
            start=at;
            hit=Some(e.index);
        }
    }
    Some((hit?,start))
}

pub(super) fn query(text:&str,end:usize,custom:Option<&DraftEmoji>,limit:usize)->Option<Query>{
    let head=text.get(..end)?;
    if let Some((id,last))=last_emoji(head){
        let glyph=&head[last..];
        let mut start=end;
        let mut count=0;
        let stop=custom.map_or(0,|c|c.last_custom_end_before(text,end));
        while start>=stop+glyph.len() && head[..start].ends_with(glyph){
            start-=glyph.len();
            count+=1;
        }
        return (count!=0).then_some(Query{bytes:start..end,token:Token::Emoji(id,count),anchor:last});
    }
    let tail=head.rsplit('\n').next()?;
    if let Some((prefix,word))=tail.rsplit_once(':'){
        if word.is_empty()||word.starts_with(char::is_whitespace)||prefix.ends_with(char::is_alphanumeric)
            ||utf16_len(word)>limit.max(keywords::max_code()) || word.char_indices().any(|(i,_)|emoji::find(&word[i..]).is_some()){
            return None;
        }
        let start=end-word.len()-1;
        let anchor=start+1+word.chars().next()?.len_utf8();
        return Some(Query{token:Token::Colon(word.into()),bytes:start..end,anchor});
    }
    // Keep the pending query during the first asynchronous dictionary load.
    // Its Snapshot will invalidate it if the draft/caret changes in the meantime.
    if head.is_empty()||tail.len()!=text.len()||head.starts_with(char::is_whitespace)
        || (limit!=0 && utf16_len(head)>limit){return None;}
    Some(Query{bytes:0..end,token:Token::Exact(head.into()),anchor:0})
}

// Codegen::Emoji::Replaces (data.cpp) plus lib_ui's InstantReplaces::Default.
// The reverse trie in lib_ui accepts the first (shortest) completed suffix.
const PAIRS:&[(&str,&str)]=&[
    ("--","—"),("<<","«"),(">>","»"),(":shrug:","¯\\_(ツ)_/¯"),(":o ","😨"),("xD ","😆"),
    (":-)","😊"),("8-)","😍"),("<3","❤️"),(":-*","😚"),("B-)","😎"),(":-D","😃"),
    (";-)","😉"),(";-P","😜"),(":-p","😋"),("3(","😔"),(":-(","😞"),(":]","😏"),
    (":'(","😢"),(":_(","😭"),(":((","😩"),(":|","😐"),("3-)","😌"),(">(","😠"),
    (">((","😡"),("O:)","😇"),(";o","😰"),("8|","😳"),("8o","😲"),(":X","😷"),("}:)","😈"),
];

pub(super) fn instant(text:&str,end:usize,markdown:bool)->Option<(Range<usize>,&'static str)>{
    let before=text.get(..end)?;
    let pair=PAIRS.iter().filter(|(key,_)|before.ends_with(key)).min_by_key(|(key,_)|key.len()).copied();
    let (what,with)=pair.or_else(||{
        let prefix=before.strip_suffix(':')?;
        let (_,word)=prefix.rsplit_once(':')?;
        let n=word.len()+2;
        if word.is_empty()||n>keywords::max_code(){return None;}
        let code=&before[end-n..];
        Some((code,keywords::alias(code)?))
    })?;
    let from=end-what.len();
    if markdown && in_code(text,from){return None;}
    Some((from..end,with))
}

fn in_code(text:&str,end:usize)->bool{
    let mut block=false;
    let mut inline=false;
    let mut prefix=&text[..end];
    while let Some(pos)=prefix.find(['\u{60}','\\','\n']){
        prefix=&prefix[pos..];
        if let Some(rest)=prefix.strip_prefix('\\'){
            prefix=rest.chars().next().map_or("",|c|&rest[c.len_utf8()..]);
        }else if !inline && let Some(rest)=prefix.strip_prefix("\u{60}\u{60}\u{60}"){
            block=!block;
            prefix=rest;
        }else{
            if !block{inline=prefix.starts_with('\u{60}')&&!inline;}
            prefix=&prefix[1..];
        }
    }
    block||inline
}

#[derive(Clone,Debug)]
pub(super) struct Change{
    pub bytes:Range<usize>,
    pub value:String,
    pub document:Option<(i64,usize)>,
}
impl Change{
    pub fn plain(bytes:Range<usize>,value:impl Into<String>)->Self{
        Self{bytes,value:value.into(),document:None}
    }
    pub fn apply(&self,text:&mut String,entities:Option<&mut DraftEmoji>,limit:usize)->Option<Self>{
        let range=self.bytes.clone();
        let previous=text.get(range.clone())?;
        let chars=text.chars().count()-previous.chars().count()+self.value.chars().count();
        if chars>limit{return None;}
        let target=Utf16Range::new(utf16_len(&text[..range.start]),utf16_len(previous));
        let undo=Self::plain(range.start..range.start+self.value.len(),previous);
        if let Some(entities)=entities{
            entities.update(text);
            text.replace_range(range,&self.value);
            let size=utf16_len(&self.value);
            entities.replace(text,target,size);
            if let Some((doc,count))=self.document && count!=0 && size%count==0{
                let width=size/count;
                for i in 0..count{
                    entities.push(Utf16Range::new(target.offset+i*width,width),doc);
                }
            }
        }else if self.document.is_some(){return None;}
        else{text.replace_range(range,&self.value);}
        Some(undo)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn colon_ignores_urls_and_replaces_only_at_caret(){
        for raw in ["\n:",": foo","12:34","https://site","abc:like","a:к","привет\nкот"," :","a😀"]{
            assert!(query(raw,raw.len(),None,30).is_none_or(|q| matches!(q.token,Token::Emoji(..))),"{raw}");
        }
        let head="😀 :ко";
        let q=query(&format!("{head}т"),head.len(),None,30).unwrap();
        assert_eq!(q.token,Token::Colon("ко".into()));
        assert_eq!(q.bytes,5..head.len());assert_eq!(q.anchor,8);
        assert_eq!(query("кот",6,None,30).unwrap().token,Token::Exact("кот".into()));
    }
    #[test]fn source_pairs_and_legacy_aliases_reversible_without_touching_code(){
        for (s,expected) in PAIRS.iter().copied().chain([(":like:","👍"),(":party:","🥳")]){
            let mut text=format!("Я {s} хвост");
            let (r,v)=instant(&text,3+s.len(),true).unwrap();
            assert_eq!(v,expected);
            let undo=Change::plain(r,v).apply(&mut text,None,128).unwrap();
            assert_eq!(text,format!("Я {expected} хвост"));
            undo.apply(&mut text,None,128).unwrap();
            assert_eq!(text,format!("Я {s} хвост"));
        }
        for raw in ["\u{60}git --","\u{60}\u{60}\u{60}rust\n:snowman:","xD",":o"]{assert!(instant(raw,raw.len(),true).is_none());}
    }
    #[test]fn same_emoji_sequence_has_one_entity_per_copy_and_skips_existing(){
        let icon="👨‍👩‍👧‍👦";
        let mut text=format!("Я {icon}{icon}{icon}");
        let mut draft=DraftEmoji::default();
        draft.update(&text);
        draft.push(Utf16Range::new(2,utf16_len(icon)),101);
        let q=query(&text,text.len(),Some(&draft),36).unwrap();
        assert!(matches!(q.token,Token::Emoji(_,2)));
        let change=Change{bytes:q.bytes,value:"👍🏻👍🏻".into(),document:Some((102,2))};
        let undo=change.apply(&mut text,Some(&mut draft),128).unwrap();
        let rich=draft.preview(&text).unwrap();
        assert_eq!(rich.entities.len(),3);
        assert_eq!(rich.entities[2].range,Utf16Range::new(2+utf16_len(icon)+4,4));
        assert!(query(&text,text.len(),Some(&draft),36).is_none());
        undo.apply(&mut text,Some(&mut draft),128).unwrap();
        assert_eq!(draft.preview(&text).unwrap().entities.len(),1);
    }
}
