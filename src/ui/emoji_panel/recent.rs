//! Resolve and rank recents once, even when a selector opens before a chat.
//! The same rating order is used for completions and all search surfaces.
use super::{emoji,recent_id,Item};
use crate::{app::RAyugramApp,config::Settings,telegram::Command};
use eframe::egui::{Context,Ui};
use std::time::{Duration,Instant};

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(super) enum Key {Plain(u32),Custom(i64)}

const LIMIT:usize=54;
const DEFAULT:&str="😂 😘 ❤️ 😍 😊 😁 👍 ☺️ 😔 😄 😭 💋 😒 😳 😜 🙈 😉 😃 😢 😝 😱 😡 😏 😞 😅 😚 🙊 😌 😀 😋 😆 👌 😐 😕";
#[derive(Clone)]
struct Ratings(Vec<(Key,u16)>,Vec<String>);

impl Ratings{
    fn load(settings:Option<&Settings>,account:i64)->Self{
        let mut list=Vec::new();
        if let Some(settings)=settings{
            for (i,key) in settings.recent_emoji.iter().take(LIMIT).enumerate(){
                if let Some(index)=emoji::index_of(key)
                    && !list.iter().any(|&(id,_)|id==Key::Plain(index)){
                    let rating=settings.recent_emoji_ratings.get(i).copied().unwrap_or(1).clamp(1,0x8000);
                    list.push((Key::Plain(index),rating));
                }
            }
            if let Some(items)=settings.recent_custom_emoji.get(&account.to_string()){
                for &(pos,doc,rating) in items.iter().take(LIMIT) {
                    if doc!=0 && !list.iter().any(|&(id,_)|id==Key::Custom(doc)){
                        list.insert((pos as usize).min(list.len()),(Key::Custom(doc),rating.clamp(1,0x8000)));
                    }
                }
            }
        }
        let mut plain=list.iter().filter(|(k,_)|matches!(k,Key::Plain(_))).count();
        let hidden = settings.map(|s|s.recent_emoji_hidden.clone()).unwrap_or_default();
        for id in DEFAULT.split_whitespace().filter(|s| !hidden.iter().any(|v|v==s)).filter_map(emoji::index_of){
            if plain>=LIMIT{break;}
            if !list.iter().any(|&(item,_)|item==Key::Plain(id)){
                list.push((Key::Plain(id),1));
                plain+=1;
            }
        }
        Self(list,hidden)
    }
    fn record(&mut self,key:Key){
        if let Key::Plain(id)=key {
            self.1.retain(|s|emoji::index_of(s)!=Some(id));
        }
        let was=self.0.iter().position(|&(k,_)|k==key);
        let mut rating=was.map_or(1,|at|self.0.remove(at).1+1);
        if rating>0x8000{
            for (_,score) in &mut self.0{*score=(*score/2).max(1);}
            rating/=2;
        }
        // An equal score favours the most recently selected entry.
        let mut at=was.unwrap_or(self.0.len());
        while at>0 && self.0[at-1].1<=rating {at-=1;}
        self.0.insert(at,(key,rating));
        if was.is_none(){
            let custom=self.0.iter().filter(|(k,_)|matches!(k,Key::Custom(_))).count();
            self.0.truncate(LIMIT-1+custom);
        }
    }
    fn hide(&mut self,key:Key){
        self.0.retain(|(id,_)|*id!=key);
        if let Key::Plain(id)=key && let Some(text)=emoji::text(id)
            && DEFAULT.split_whitespace().any(|s|s==text) && !self.1.iter().any(|s|s==text){
            self.1.push(text.to_owned());
        }
    }
    fn save(&self,settings:&mut Settings,account:i64){
        let mut documents=Vec::new();
        settings.recent_emoji_hidden.clone_from(&self.1);
        settings.recent_emoji.clear();
        settings.recent_emoji_ratings.clear();
        for (i,&(key,n)) in self.0.iter().enumerate(){
            match key{
                Key::Plain(id)=>if let Some(s)=emoji::text(id){
                    settings.recent_emoji.push(s.to_owned());
                    settings.recent_emoji_ratings.push(n);
                },
                Key::Custom(doc)=>documents.push((i as u16,doc,n)),
            }
        }
        if account!=0{
            if documents.is_empty(){settings.recent_custom_emoji.remove(&account.to_string());}
            else{settings.recent_custom_emoji.insert(account.to_string(),documents);}
        }
    }
}

pub(super) fn all(ctx:&Context)->Vec<Key>{
    let data=ctx.data(|d|d.get_temp::<Ratings>(recent_id())).unwrap_or_else(||Ratings::load(None,0));
    data.0.into_iter().map(|(id,_)|id).collect()
}
pub(super) fn record(ctx:&Context,key:Key){
    modify(ctx,|data|data.record(key));
}
pub(super) fn hide(ctx:&Context,key:Key){
    modify(ctx,|data|data.hide(key));
}
pub(super) fn reset(ctx:&Context){
    modify(ctx,|data|*data=Ratings::load(None,0));
}
fn modify(ctx:&Context,edit:impl FnOnce(&mut Ratings)){
    ctx.data_mut(|d|{
        let mut data=d.get_temp::<Ratings>(recent_id()).unwrap_or_else(||Ratings::load(None,0));
        edit(&mut data);
        d.insert_temp(recent_id(),data);
        d.insert_temp(recent_id().with("changed"),true);
    });
}
pub(super) fn plain(ui:&Ui)->Vec<u32>{
    all(ui.ctx()).into_iter().filter_map(|id|if let Key::Plain(i)=id{Some(i)}else{None}).collect()
}

pub(crate) fn update_custom(ctx:&Context,app:&mut RAyugramApp,mut docs:Vec<Item>){
    let list=&mut app.emoji_panel.custom_recents;
    list.append(&mut docs);
    let order=all(ctx);
    list.retain(|doc|order.contains(&Key::Custom(doc.doc.id())));
    list.sort_by_key(|item|order.iter().position(|&k|k==Key::Custom(item.doc.id())));
    list.dedup_by_key(|item|item.doc.id());
}
pub(crate) fn custom(ctx:&Context,app:&mut RAyugramApp,item:Item){
    record(ctx,Key::Custom(item.doc.id()));
    update_custom(ctx,app,vec![item]);
}

pub(crate) fn sync(ctx:&Context,app:&mut RAyugramApp){
    let scope=(app.account.id,app.auth_generation);
    let first=app.emoji_panel.recent_scope!=Some(scope);
    if first{
        app.emoji_panel.recent_scope=Some(scope);
        let ratings=Ratings::load(Some(&app.settings),scope.0);
        ctx.data_mut(|d|{
            d.insert_temp(recent_id(),ratings);
            d.remove::<bool>(recent_id().with("changed"));
        });
        app.emoji_panel.custom_recents.clear();
        app.emoji_panel.custom_requested=false;
        app.emoji_panel.tones=super::tones::State::load(&app.settings.emoji_variants);
    }
    if scope.0!=0 && !app.emoji_panel.custom_requested && app.worker.is_some()
        && (app.emoji_panel.catalog_requested||app.emoji_panel.open||app.emoji_panel.docked){
        app.emoji_panel.custom_requested=true;
        let ids=all(ctx).into_iter().filter_map(|k|if let Key::Custom(id)=k{Some(id)}else{None}).collect::<Vec<_>>();
        if !ids.is_empty(){app.send(Command::RecentEmojiDocuments{account:scope.0,generation:scope.1,ids});}
    }
    if ctx.data_mut(|d|d.remove_temp::<bool>(recent_id().with("changed"))).is_some()
        && let Some(ratings)=ctx.data(|d|d.get_temp::<Ratings>(recent_id())){
        ratings.save(&mut app.settings,scope.0);
        update_custom(ctx,app,Vec::new());
        app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
    }
    if let Some(values)=app.emoji_panel.tones.changed(){
        app.settings.emoji_variants=values.clone();
        app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
    }
    app.emoji_panel.premium=app.account.premium;
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn ratings_survive_restart_and_custom_recent_is_account_specific(){
        let mut settings=Settings::default();
        let mut r=Ratings::load(None,0);
        let a=Key::Plain(emoji::index_of("😂").unwrap());
        let b=Key::Plain(emoji::index_of("😘").unwrap());
        r.record(a);r.record(a);r.record(b);
        assert_eq!(r.0[0],(a,3));
        r.record(b);
        assert_eq!(r.0[0],(b,3));
        r.record(Key::Custom(9234));
        r.save(&mut settings,87);
        let toml=toml::to_string(&settings).unwrap();
        let settings:Settings=toml::from_str(&toml).unwrap();
        assert_eq!(Ratings::load(Some(&settings),87).0,r.0);
        assert!(!Ratings::load(Some(&settings),88).0.iter().any(|(_,score)|*score==0));
        assert!(Ratings::load(Some(&settings),88).0.iter().all(|(k,_)|matches!(k,Key::Plain(_))));
    }
    #[test]
    fn removed_defaults_stay_hidden_until_selected_again_or_reset(){
        let mut s=Settings::default();
        let mut r=Ratings::load(None,1);
        let a=r.0[0].0;
        r.hide(a);
        r.save(&mut s,1);
        let mut loaded=Ratings::load(Some(&s),1);
        assert!(!loaded.0.iter().any(|&(k,_)|k==a));
        loaded.record(a);
        loaded.save(&mut s,1);
        assert!(s.recent_emoji_hidden.is_empty());
        assert_eq!(Ratings::load(Some(&s),1).0[0].0,a);
    }
    #[test]
    fn default_ratings_are_bounded_and_halved_before_overflow(){
        let mut r=Ratings(vec![(Key::Plain(0),0x8000),(Key::Plain(1),8),(Key::Plain(2),1)],vec![]);
        r.record(Key::Plain(0));
        assert_eq!(r.0.iter().map(|e|e.1).collect::<Vec<_>>(),[0x4000,4,1]);
        for n in 0..100{r.record(Key::Plain(n));}
        assert_eq!(r.0.len(),LIMIT-1);
    }
}
