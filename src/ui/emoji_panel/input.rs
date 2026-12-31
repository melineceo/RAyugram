//! Text fields share AyuGram's keyboard completion, without posting drafts to
//! Telegram. Handle completion keys before chat/box shortcuts (especially Enter).
mod edit;
mod popup;
pub(crate) mod stickers;

use self::edit::{Change,Query,Token};
use self::popup::Strip;
use super::{emoji,EmojiPanelState,Item,Shelf,recent};
use crate::{app::RAyugramApp,text::composer::DraftEmoji};
use eframe::egui::{self,text::{CCursor,CCursorRange},Id,Key,Rect,Ui};
use std::time::Duration;

#[derive(Clone,Copy,PartialEq,Eq,Debug,serde::Serialize,serde::Deserialize)]
#[serde(default)]
pub(crate) struct Options{
    pub replace:bool,
    pub suggest:bool,
    pub animated:bool,
    pub by_emoji:bool,
}
impl Default for Options{
    fn default()->Self{Self{replace:true,suggest:true,animated:true,by_emoji:true}}
}

pub(crate) fn settings(ui:&mut Ui,state:&mut crate::ui::appearance::AppearanceState,premium:bool){
    use crate::telegram::settings_security::labels::tr;
    let mut add=|key,label,checked:&mut bool|{
        if crate::ui::appearance::check(ui,tr(key,label),*checked){*checked^=true;}
    };
    let input=&mut state.emoji_input;
    add("lng_settings_large_emoji","Крупные эмодзи",&mut state.large_emoji);
    add("lng_settings_replace_emojis","Автозамена эмодзи",&mut input.replace);
    add("lng_settings_suggest_emoji","Подсказка эмодзи",&mut input.suggest);
    if premium && input.suggest{
        add("lng_settings_suggest_animated_emoji","Подсказывать вместо стикеров",&mut input.animated);
    }
    add("lng_settings_suggest_by_emoji","Предлагать популярные стикеры",&mut input.by_emoji);
    add("lng_settings_loop_stickers","Зациклить анимацию",&mut state.loop_animated_stickers);
}

#[derive(Default)]
pub(super) struct State{
    scope:Option<(i64,u64)>,
    strip:Option<Strip>,
    stickers:stickers::Hints,
    undo:Option<Pending>,
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Snapshot{
    field:Id,
    hash:Id,
    caret:usize,
}
impl Snapshot{
    fn new(field:Id,text:&str,caret:usize)->Self{Self{field,hash:field.with(text),caret}}
}

#[derive(Clone)]
struct Pending{
    at:Snapshot,
    change:Change,
    record:Option<Choice>,
}
#[derive(Clone)]
enum Choice{Plain(u32),Custom(Item)}
impl Choice{
    fn into_change(self,query:&Query,at:Snapshot)->Option<Pending>{
        let n=if let Token::Emoji(_,n)=query.token{n}else{1};
        let change=match &self{
            Self::Plain(i)=>Change::plain(query.bytes.clone(),emoji::text(*i)?),
            Self::Custom(item)=>Change{bytes:query.bytes.clone(),value:item.emoji.repeat(n),document:Some((item.doc.id(),n))},
        };
        Some(Pending{at,change,record:Some(self)})
    }
}

#[derive(Clone,Default)]
struct Frame{
    options:Options,
    limit:usize,
    edit:Option<Pending>,
    typed:Option<char>,
    capture:Option<Id>,
    anchor:Option<(Snapshot,usize)>,
}
#[derive(Clone)]
struct Observed{
    at:Snapshot,
    query:Option<Query>,
    custom:Option<i64>,
    anchor:Rect,
    changed:bool,
    undo:Option<Pending>,
    record:Option<Choice>,
}

fn key()->Id{Id::unique("emoji-field-input")}
pub(super) fn enabled(ctx:&egui::Context)->bool{
    ctx.data(|d|d.get_temp::<bool>(key().with("enabled")).unwrap_or(true))
}

pub(crate) fn begin(ui:&Ui,app:&mut RAyugramApp){
    let state=&mut app.emoji_panel.input;
    let scope=(app.account.id,app.auth_generation);
    if state.scope!=Some(scope){
        state.scope=Some(scope);
        state.stickers=Default::default();
        state.strip=None;
        state.undo=None;
    }
    let options=app.appearance.emoji_input;
    let mut frame=Frame{limit:app.emoji_panel.max_word,options,anchor:state.strip.as_ref().map(Strip::anchor),..Default::default()};
    let focus=ui.memory(|m|m.focused());
    let ime=ui.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::Ime(_))));
    if !ime && !egui::Popup::is_any_open(ui.ctx()) && ui.is_enabled(){
        if let Some(undo)=state.undo.as_ref().filter(|p|focus==Some(p.at.field))
            && ui.input_mut(|i|i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE,Key::Backspace)){
            frame.edit=Some(undo.clone());
            state.undo=None;
            state.strip=None;
        }else if let Some(strip)=&mut state.strip{
            if options.suggest && (focus==Some(strip.at.field)||strip.held()){
                // A click on the separate dropdown is still a field operation.
                // TextEdit normally loses focus on a press outside its own rect.
                let held=strip.held();
                let close=strip.events(ui,&mut frame.edit);
                if held||strip.held()||frame.edit.is_some(){frame.capture=Some(strip.at.field);}
                if close{state.strip=None;}
            }else{state.strip=None;}
        }
        frame.typed=ui.input(|i|{
            let mut typed=i.events.iter().filter_map(|e|if let egui::Event::Text(s)=e{Some(s)}else{None});
            let one=typed.next()?;
            (typed.next().is_none() && one.len()==1).then(||one.as_bytes()[0] as char)
        });
    }else{state.strip=None;state.undo=None;}
    stickers::begin(ui,app,!ime&&frame.edit.is_none()&&ui.is_enabled()&&!egui::Popup::is_any_open(ui.ctx()));
    ui.data_mut(|d|{
        d.remove::<Option<Observed>>(key());
        d.insert_temp(key().with("enabled"),options.suggest);
        d.insert_temp(key().with("capture"),frame.capture);
        d.insert_temp(key(),frame);
    });
}

pub(crate) fn focused(response:&egui::Response)->bool{
    response.enabled() && (response.has_focus()||response.ctx.data(|d|d.get_temp::<Option<Id>>(key().with("capture")).flatten())==Some(response.id))
}

/// Must run immediately after TextEdit::show on the field containing the caret.
/// A title/description field accepts ordinary Unicode only.
pub(crate) fn observe(
    ui:&Ui,output:&egui::text_edit::TextEditOutput,text:&mut String,
    max_chars:usize,mut custom:Option<(i64,&mut DraftEmoji)>,
){
    let response=&output.response;
    if !focused(response){return;}
    if !response.has_focus(){response.request_focus();}
    let Some(cursor)=output.cursor_range.or_else(||output.state.cursor.char_range()).filter(|r|r.is_empty()).map(|r|r.primary)else{return;};
    let frame=ui.data(|d|d.get_temp::<Frame>(key())).unwrap_or_default();
    let id=response.id;
    let mut caret=text.char_indices().nth(cursor.index.0).map_or(text.len(),|(i,_)|i);
    let mut at=Snapshot::new(id,text,caret);
    let mut changed=response.changed();
    let pending=frame.edit.filter(|e|e.at==at && !changed);
    let restoring=pending.as_ref().is_some_and(|e|e.record.is_none());
    let mut record=None;
    let edit=if let Some(p)=pending{
        record=p.record;
        Some(p.change)
    }else if changed && frame.options.replace && frame.typed.is_some_and(|c|text[..caret].ends_with(c)){
        edit::instant(text,caret,custom.is_some()).map(|(r,s)|Change::plain(r,s))
    }else{None};
    if let Some((_,draft))=custom.as_mut(){draft.update(text);}
    let mut undo=None;
    if let Some(change)=edit{
        if let Some(inverse)=change.apply(text,custom.as_mut().map(|(_,draft)|&mut **draft),max_chars){
            caret=inverse.bytes.end;
            at=Snapshot::new(id,text,caret);
            let mut state=output.state.clone();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(text[..caret].chars().count()))));
            state.store(ui.ctx(),id);
            if !restoring{undo=Some(Pending{at,change:inverse,record:None});}
            changed=true;
            ui.ctx().request_repaint();
        }else{record=None;}
    }
    let query=if changed && frame.options.suggest
        && (record.is_none() || (custom.is_some() && matches!(record,Some(Choice::Plain(_))))){
        edit::query(text,caret,custom.as_ref().map(|(_,draft)|&**draft),frame.limit)
    }else{None};
    let anchor=query.as_ref().map(|q|q.anchor)
        .or_else(||frame.anchor.filter(|(snap,_)|*snap==at).map(|(_,pos)|pos))
        .unwrap_or(caret);
    let cursor=CCursor::new(text[..anchor].chars().count());
    let anchor=output.galley.pos_from_cursor(cursor).translate(output.galley_pos.to_vec2());
    let observed=Observed{at,query,custom:custom.map(|(chat,_)|chat),anchor,changed,undo,record};
    ui.data_mut(|d|d.insert_temp(key(),Some(observed)));
}

pub(crate) fn finish(ui:&mut Ui,app:&mut RAyugramApp){
    let field=ui.data_mut(|d|d.remove_temp::<Option<Observed>>(key()).flatten());
    let panel=&mut app.emoji_panel;
    let start=panel.media.commands.len();
    if app.worker.is_some() && app.appearance.emoji_input.animated
        && let Some(f)=field.as_ref().filter(|f|f.custom.is_some())
        && (matches!(f.query.as_ref().map(|q|&q.token),Some(Token::Emoji(..)))
            || panel.input.strip.as_ref().is_some_and(|s|s.at==f.at && s.emoji_query())) {
        panel.media.request_suggestion_set(panel.packs.iter().map(shelf));
    }
    stickers::finish(ui,app);
    finish_field(ui,app,field);
    // These requests were queued after the compose panel drained its outbox.
    // Dispatch now, including in windows that don't repaint while idle.
    let commands=&mut app.emoji_panel.media.commands;
    if app.worker.is_some() && commands.len()>start {
        for command in commands.split_off(start) {app.send(command);}
    }
}

fn finish_field(ui:&mut Ui,app:&mut RAyugramApp,field:Option<Observed>){
    let Some(mut field)=field else{
        app.emoji_panel.input.strip=None;
        app.emoji_panel.input.undo=None;
        return;
    };
    match field.record.take(){
        Some(Choice::Plain(id))=>recent::record(ui.ctx(),recent::Key::Plain(id)),
        Some(Choice::Custom(item))=>recent::custom(ui.ctx(),app,item),
        None=>{},
    }
    let panel=&mut app.emoji_panel;
    if field.changed||panel.input.undo.as_ref().is_some_and(|p|p.at!=field.at){
        panel.input.undo=field.undo.take();
    }
    let options=app.appearance.emoji_input;
    if !options.suggest || !ui.memory(|m|m.has_focus(field.at.field)) || egui::Popup::is_any_open(ui.ctx()){
        panel.input.strip=None;
        return;
    }
    let now=ui.input(|i|i.time);
    let online=app.worker.is_some();
    if field.changed && field.at.caret != 0 {
        panel.request_catalog(online);
    }
    if field.changed{
        let shown=panel.input.strip.as_ref().is_some_and(Strip::visible);
        panel.input.strip=field.query.take().map(|query|Strip::new(&field,query,shown,now));
    }
    let Some(mut strip)=panel.input.strip.take().filter(|s|s.at==field.at)else{return;};
    if !field.changed{strip.update_anchor(&field);}
    panel.request_catalog(online);
    if now<strip.deadline{
        ui.ctx().request_repaint_after(Duration::from_secs_f64(strip.deadline-now));
    }else{
        let custom=field.custom.filter(|_|options.animated);
        let unrestricted=app.account.premium||custom==Some(app.account.id);
        strip.populate(ui,panel,custom.is_some(),unrestricted,online);
        if strip.visible(){strip.paint(ui,&mut panel.media);}
    }
    panel.input.strip=Some(strip);
}

fn shelf(pack:&super::IconPack)->Shelf{Shelf::Set(pack.set.id,pack.set.access_hash)}
fn choices(panel:&EmojiPanelState,query:&Query,rank:&[u32],custom:bool,unrestricted:bool)->Vec<Choice>{
    use emoji::keywords::{base,matches};
    let plain=match &query.token{
        Token::Colon(s)=>matches(s,&panel.words,rank,s.encode_utf16().count()==1&&!s.chars().any(char::is_lowercase)),
        Token::Exact(s)=>matches(s,&panel.words,rank,true),
        Token::Emoji(id,_)=>vec![*id],
    };
    let mut rows=Vec::new();
    if !matches!(query.token,Token::Emoji(..)){
        rows.extend(plain.iter().map(|&i|Choice::Plain(panel.tones.display(i))));
    }
    if custom && !plain.is_empty(){
        let mut by_key=std::collections::HashMap::new();
        for (i,id) in plain.iter().enumerate(){by_key.entry(base(*id)).or_insert(i);}
        let mut found=Vec::new();
        for pack in &panel.packs{
            let Some(items)=panel.media.items(shelf(pack))else{continue;};
            for item in items{
                if !unrestricted&&!item.free_custom_emoji(){break;}
                if let Some(hit)=emoji::find(&item.emoji) && let Some(&i)=by_key.get(&base(hit.index)){
                    found.push((i,Choice::Custom(item.clone())));
                }
            }
        }
        found.sort_by_key(|(i,_)|*i);
        rows.extend(found.into_iter().map(|(_,choice)|choice));
    }
    rows
}
