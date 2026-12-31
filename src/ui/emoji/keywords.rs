//! Shared by the panel, reactions, status, userpic editor and text suggestions.
//! Keyboard completion is local. Search requests use *exact* keys whereas the
//! visible matches use prefixes, in language and keyword order.
use super::{find,text};
use crate::telegram::emoji_keywords::Words;
use std::{collections::{BTreeMap,HashSet},sync::OnceLock};

fn whole(value:&str)->Option<u32>{
    let hit=find(value)?;
    (hit.byte_len as usize==value.len()).then_some(hit.index)
}
pub(crate) fn base(id:u32)->u32{
    if let Some(group)=super::variants(id){return group[0];}
    let Some(s)=text(id) else{return id};
    let tone=|c|('\u{1f3fb}'..='\u{1f3ff}').contains(&c);
    if !s.chars().any(tone){return id;}
    whole(&s.chars().filter(|&c|!tone(c)).collect::<String>()).unwrap_or(id)
}
fn skip_exact(language:&str,q:&str)->bool{
    let count=q.encode_utf16().count();
    q=="10" || (count==1 && !q.starts_with(char::is_alphabetic))
        || (language=="en" && (count==1 || (count==2 && !matches!(q,"us"|"uk"|"hi"|"ok"))))
}

pub(crate) fn matches(term:&str,words:&Words,recent:&[u32],exact:bool)->Vec<u32>{
    if term.is_empty(){return Vec::new();}
    let key=term.to_lowercase();
    let mut result=Vec::new();
    let mut seen=HashSet::new();
    for (language,pack) in &words.0{
        if exact && skip_exact(language,&key){continue;}
        for (word,choices) in pack.range(key.clone()..){
            if !word.starts_with(&key) || (exact && word!=&key){break;}
            for id in choices.iter().filter_map(|s|whole(s)){
                if seen.insert(id){result.push(id);}
            }
        }
    }
    if !exact && term.bytes().all(|c|c.is_ascii_alphanumeric()||b"_-+".contains(&c)){
        result.extend(aliases().search(term).into_iter().filter(|v|seen.insert(*v)));
    }
    // PrioritizeRecent only advances the insertion point if something moved.
    let mut next=0;
    for &id in recent{
        let id=base(id);
        if let Some(at)=result.iter().position(|&x|x==id) && at>next{
            result[next..=at].rotate_right(1);
            next+=1;
        }
    }
    result
}

#[derive(Default)]
pub(crate) struct Results{
    pub keys:HashSet<u32>, pub plain:Vec<u32>,
}
impl Results{
    pub fn emoticon(&self)->String{self.plain.iter().filter_map(|&id|text(id)).collect()}
}
pub(crate) fn search(terms:&[String],words:&Words,recent:&[u32],exact:bool)->Results{
    let mut result=Results::default();
    for term in terms{
        let matches=if let Some(emoji)=find(term){vec![emoji.index]}
            else{matches(term,words,recent,exact)};
        for id in matches{
            if result.keys.insert(id){
                result.keys.insert(base(id));
                result.plain.push(id);
                if result.plain.len()==32{return result;}
            }
        }
    }
    result
}

// Data from lib_ui/emoji_suggestions/emoji_autocomplete.json. The conversions and
// additional aliases follow the pinned AyuGram/codegen submodule's replaces.cpp.
// Sort by display order, so aliases of a glyph never reorder other glyphs.
struct Alias{
    id:u32, code:&'static str, pieces:Vec<&'static str>,
}
struct Aliases{
    entries:Vec<Alias>,
    spelling:BTreeMap<&'static str,u32>,
}
pub(crate) fn tooltip(id:u32)->Option<&'static str>{
    let base=base(id);
    aliases().entries.iter().find(|e|e.id==base).map(|e|e.code)
}
pub(crate) fn alias(code:&str)->Option<&'static str>{
    aliases().spelling.get(code).copied().and_then(text)
}
pub(crate) fn max_code()->usize{
    static LEN:OnceLock<usize>=OnceLock::new();
    *LEN.get_or_init(||aliases().entries.iter().map(|a|a.code.len()).max().unwrap_or_default())
}

fn map_id(raw:&str)->Option<u32>{
    let converted=match raw {
        "#️"|"*️"|"♀️"|"♂️"|"⚕️"=>return None,
        "🤦"=>"🤦‍♂️","🤷"=>"🤷‍♀️","🤸"=>"🤸‍♂️","🤹"=>"🤹‍♂️","🤼"=>"🤼‍♂️","🤽"=>"🤽‍♂️","🤾"=>"🤾‍♀️",
        "👩‍❤️‍💋‍👨"=>"💏","👨‍👩‍👦"=>"👪","👩‍❤️‍👨"=>"💑",
        "🇦🇨"|"🇹🇦"=>"🇸🇭","🇧🇻"|"🇸🇯"=>"🇳🇴","🇨🇵"|"🇲🇫"=>"🇫🇷","🇩🇬"=>"🇮🇴",
        "🇪🇦"=>"🇪🇸","🇭🇲"=>"🇦🇺","🇺🇲"=>"🇺🇸",
        _=>raw,
    };
    if converted.chars().count()==1 && matches!(converted.chars().next()?,'🇦'..='🇿'|'🏻'..='🏿'){return None;}
    if converted.len()==4 && converted.starts_with(|c:char|c.is_ascii_digit()) && converted.ends_with('\u{fe0f}'){return None;}
    if let Some(id)=whole(converted){return Some(id);}
    for modifier in ["\u{200d}♂️","\u{200d}♀️"]{
        if let Some(b)=converted.strip_suffix(modifier){
            if let Some(id)=whole(b){return Some(id);}
        }else if let Some(id)=whole(&format!("{converted}{modifier}")){return Some(id);}
    }
    None
}

fn pieces(s:&'static str)->Vec<&'static str>{
    let mut words=Vec::new();
    let mut start=0;
    for (i,c) in s.bytes().enumerate(){
        if !(c.is_ascii_alphanumeric() || (matches!(c,b'-'|b'+') && s.as_bytes().get(i+1).is_some_and(u8::is_ascii_digit))){
            if start<i{words.push(&s[start..i]);}
            start=i+1;
        }
    }
    if start<s.len(){words.push(&s[start..]);}
    words.sort_unstable();
    words
}
fn aliases()->&'static Aliases{
    static DATA:OnceLock<Aliases>=OnceLock::new();
    DATA.get_or_init(||{
        #[derive(serde::Deserialize)]
        struct Entry<'a>{output:&'a str, alpha_code:&'a str, aliases:&'a str}
        let json=include_str!("../../../.upstream/AyuGramDesktop/Telegram/lib_ui/emoji_suggestions/emoji_autocomplete.json");
        let data:BTreeMap<&str,Entry<'static>>=serde_json::from_str(json).expect("embedded emoji aliases");
        let mut entries=Vec::new();
        let mut spelling=BTreeMap::new();
        let mut add=|id,code:&'static str|{
            if code.is_empty()||code==":shrug:"||!code.is_ascii(){return;}
            let parts=pieces(code);
            if parts.is_empty(){return;}
            spelling.insert(code,id);
            entries.push(Alias{id,code,pieces:parts});
        };
        for entry in data.into_values(){
            if entry.alpha_code.contains("_tone"){continue;}
            let Some(s):Option<String>=entry.output.split('-').map(|s|char::from_u32(u32::from_str_radix(s,16).ok()?)).collect()else{continue};
            let Some(id)=map_id(&s) else{continue};
            add(id,entry.alpha_code);
            for code in entry.aliases.split('|'){add(id,code);}
        }
        for (code,glyph) in [(":like:","👍"),(":dislike:","👎"),(":hmm:","🤔"),(":party:","🥳")]{
            if let Some(id)=whole(glyph){add(id,code);}
        }
        entries.reverse();
        entries.sort_by_key(|item|item.id);
        Aliases{entries,spelling}
    })
}

fn matched_words(query:&[u8],words:&[&str],used:u64)->Option<u32>{
    if query.is_empty(){return Some(used.count_ones());}
    for (i,word) in words.iter().enumerate().take(64){
        if used & (1<<i)!=0{continue;}
        let max=word.bytes().zip(query).take_while(|(a,b)|a==*b).count();
        for n in (1..=max).rev(){
            if let Some(k)=matched_words(&query[n..],words,used|(1<<i)){return Some(k);}
        }
    }
    None
}
impl Aliases{
    fn search(&self,query:&str)->Vec<u32>{
        let raw=query.as_bytes();
        if raw.len()>max_code(){return vec![];}
        let q=raw.iter().enumerate().filter_map(|(i,&b)|{
            (b.is_ascii_alphanumeric() || (matches!(b,b'-'|b'+') && raw.get(i+1).is_none_or(u8::is_ascii_digit))).then_some(b)
        }).collect::<Vec<_>>();
        let Some(&first)=q.first()else{return vec![]};
        let mut matched:Vec<(u32,u32,bool)>=Vec::new();
        for entry in &self.entries{
            if !entry.pieces.iter().any(|s|s.as_bytes()[0]==first){continue;}
            let used=if q.len()==1||entry.pieces.len()==1{
                if q.len()>1 && !entry.pieces[0].as_bytes().starts_with(&q){continue;}
                1
            }else if let Some(n)=matched_words(&q,&entry.pieces,0){n+1}else{continue;};
            let prefix=entry.code.as_bytes().get(1)==Some(&first);
            if let Some((id,n,p))=matched.last_mut() && *id==entry.id {
                if used<*n || (prefix && !*p){*n=used;*p=prefix;}
            }else{matched.push((entry.id,used,prefix));}
        }
        matched.sort_by_key(|&(_,n,p)| (n.min(3),!p));
        matched.into_iter().map(|(id,_,_)|id).collect()
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn legacy_codes_and_multi_word_matches_use_native_artwork(){
        for (code,symbol) in [(":like:","👍"),(":hmm:","🤔"),(":party:","🥳"),(":joy:","😂"),(":cat:","🐱"),(":+1:","👍")]{
            assert_eq!(alias(code).and_then(whole),whole(symbol),"{code}");
        }
        assert!(alias(":shrug:").is_none());
        assert!(aliases().entries.len()>1600);
        assert!(matches("cat",&Words::default(),&[],false).contains(&whole("😹").unwrap()));
        assert!(matches("cat",&Words::default(),&[],true).is_empty());
        assert_eq!(matched_words(b"catjo",&["cat","joy"],0),Some(2));
        assert_eq!(matched_words(b"catcat",&["cat","joy"],0),None);
    }
    #[test]
    fn isolate_exact_and_prefix_languages_and_order_recents(){
        let mut words=Words::from([
            ("кот".into(),vec!["🐱".into(),"😺".into(),"🐱".into()]),
            ("котёнок".into(),vec!["🐈".into()]),("скот".into(),vec!["🐄".into()]),
        ]);
        words.0.insert("en".to_owned(),BTreeMap::from([("it".to_owned(),vec!["🇮🇹".to_owned()])]));
        let cat=whole("😺").unwrap();
        assert_eq!(search(&["КОТ".to_owned()],&words,&[cat],false).emoticon(),"😺🐱🐈");
        assert_eq!(search(&["КОТ".to_owned()],&words,&[cat],true).emoticon(),"😺🐱");
        assert!(matches("it",&words,&[],true).is_empty());
        assert_eq!(matches("it",&words,&[],false).first().copied(),whole("🇮🇹"));
        assert!(skip_exact("en","10"));
        assert!(!skip_exact("en","hi"));
    }
}
