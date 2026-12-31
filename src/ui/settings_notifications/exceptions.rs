//! Data::NotifySettings::loadExceptions, Settings::ExceptionsController.
//! Explicit zeroes are unmuted exceptions. A missing mute_until means inherit.
use super::{Category,State,Row,Tone,RAyugramApp as App,Command};
use crate::{model::Chat,telegram::{ChannelNotifyChange as Change,settings_notifications::exceptions::Entry}};
use std::collections::{BTreeMap,HashMap,HashSet,VecDeque};
use crate::telegram::filters::FilterDialog;

#[derive(Default)]
pub(super) struct Lists {
    pub(super) list:[Row<Vec<Entry>>;3],
    patches:[BTreeMap<i64,Option<Entry>>;3],
    pending_values:HashMap<i64,(Option<i32>,Option<Tone>)>,
    top:VecDeque<i64>,
    pub(super) clearing:VecDeque<i64>,
}

impl Lists{
    pub fn for_category(&self,cat:Category)->&Row<Vec<Entry>>{&self.list[cat as usize]}
    pub fn lookup(&self,id:i64)->Option<&Entry>{
        self.list.iter().filter_map(|row|row.values.as_ref()).find_map(|rows|rows.iter().find(|it|it.chat.id==id))
    }
    pub(super) fn load(&mut self,app:&App,category:Category){
        let i=category as usize;
        if self.list[i].pending{return}
        if self.list.iter().all(|r|!r.pending){ self.pending_values.clear(); }
        self.list[i].load();
        self.patches[i].clear();
        app.send(Command::NotifyExceptions{account:app.account.id,generation:app.auth_generation,category});
    }
    fn patch(&mut self,category:Category,peer:i64,update:Option<Entry>,bring_to_top:bool){
        let index=category as usize;
        let list=&mut self.list[index];
        if list.pending {
            self.patches[index].insert(peer,update.clone());
        }
        let Some(rows)=list.values.as_mut() else{return};
        if bring_to_top || update.is_none(){
            self.top.retain(|id|*id!=peer);
            if update.is_some(){self.top.push_front(peer);}
        }
        if let Some(row)=rows.iter_mut().find(|row|row.chat.id==peer)
            && let Some(update)=update.as_ref() && !bring_to_top{
            *row=update.clone();
            return;
        }
        rows.retain(|row|row.chat.id!=peer);
        if let Some(row)=update{
            if bring_to_top{rows.insert(0,row)}
            else{
                rows.push(row);
                sort(rows,&self.top);
            }
        }
    }
    fn next(&mut self)->Option<i64> {
        while let Some(id)=self.clearing.front().copied(){
            if self.lookup(id).is_some(){return Some(id)}
            self.clearing.pop_front();
        }
        None
    }
}
fn allowed(chat:&Chat)->bool{
    !matches!(chat.kind,crate::model::ChatKind::Saved|crate::model::ChatKind::Archive)
        && !chat.community && !chat.title.trim().is_empty()
}
fn sort(rows:&mut [Entry],top:&VecDeque<i64>){
    rows.sort_by_cached_key(|row|(top.iter().position(|id|*id==row.chat.id).unwrap_or(usize::MAX),crate::text::names::sort_key(&row.chat.title),row.chat.id));
}

impl State {
    pub(crate) fn receive_exceptions<'a>(&mut self,cat:Category,result:Result<Vec<Entry>,String>,
        dialogs:impl Iterator<Item=&'a Chat>,settings:&HashMap<i64,FilterDialog>){
        let i=cat as usize;
        let patches=std::mem::take(&mut self.exceptions.patches[i]);
        // getNotifyExceptions is capped, and may return several peer types
        // together. AyuGram also indexes settings supplied by getDialogs.
        let sorted=result.map(|mut rows|{
            let mut seen:HashSet<_>=rows.iter().map(|r|r.chat.id).collect();
            for c in dialogs.filter(|c|Category::for_chat(c)==cat) {
                if let Some(d)=settings.get(&c.id) && d.notification_exception
                    && let Some(until)=d.mute_until && seen.insert(c.id) {
                    rows.push(Entry{chat:c.clone(),until,tone:d.tone});
                }
            }
            rows.retain_mut(|r|{
                if patches.contains_key(&r.chat.id){return false;}
                if let Some(&(until,tone))=self.exceptions.pending_values.get(&r.chat.id) {
                    let Some(until)=until else{return false;};
                    r.until=until;
                    r.tone=tone;
                }
                true
            });
            rows.extend(patches.into_values().flatten());
            rows.retain(|r|allowed(&r.chat)&&settings.get(&r.chat.id).is_none_or(|d|d.notification_exception));
            sort(&mut rows,&self.exceptions.top);
            rows
        });
        self.exceptions.list[i].receive(sorted);
        if self.exceptions.list.iter().all(|r|!r.pending){ self.exceptions.pending_values.clear(); }
    }

    pub(crate) fn update_dialogs(&mut self,chats:&[Chat],settings:&[FilterDialog]){
        if self.exceptions.list.iter().all(|r|r.values.is_none()&&!r.pending) {return;}
        let by_id:HashMap<_,_>=settings.iter().map(|d|(d.chat_id,d)).collect();
        for chat in chats{
            if let Some(d)=by_id.get(&chat.id) {
                self.push_peer(chat.id,Some(chat),d.mute_until.filter(|_|d.notification_exception),d.tone);
            }
        }
    }

    pub(crate) fn push_peer(&mut self,id:i64,chat:Option<&Chat>,until:Option<i32>,tone:Option<Tone>){
        if self.exceptions.list.iter().all(|r|r.values.is_none()&&!r.pending) {return;}
        let chat=chat.or_else(||self.exceptions.lookup(id).map(|e|&e.chat));
        if let Some(chat)=chat{
            let cat=Category::for_chat(chat);
            let value=until.filter(|_|allowed(chat)).map(|until|Entry{chat:chat.clone(),until,tone});
            self.exceptions.patch(cat,id,value,false);
        }else if self.exceptions.list.iter().any(|row|row.pending){
            // Grammers can replay our own RPC result before the peer vector is
            // available. Overlay values by id instead of requesting all pages again.
            self.exceptions.pending_values.insert(id,(until,tone));
        }
    }
    // The caller chains a batch only after Telegram accepted the previous reset.
    pub(crate) fn change_finished(&mut self,id:i64,chat:Option<&Chat>,change:Change,ok:bool)->Option<i64>{
        let resetting=matches!(change,Change::Reset)&&self.exceptions.clearing.front()==Some(&id);
        let adding=self.adding==Some(id);
        if adding{self.adding=None;}
        if !ok{
            if resetting{self.exceptions.clearing.clear()}
            return None;
        }
        let old=self.exceptions.lookup(id);
        if let Some(chat)=chat.or_else(||old.map(|e|&e.chat)){
            let cat=Category::for_chat(chat);
            let tone=old.and_then(|row|row.tone);
            let until=old.map(|row|row.until);
            let (until,tone)=match change{
                Change::Reset=>(None,None),
                Change::Muted(v)=>(Some(if v{i32::MAX}else{0}),tone),
                Change::MutedUntil(seconds)=>(Some(seconds),tone),
                Change::Sound(new_tone)=>(until,Some(new_tone)),
                Change::SilentPosts(_)=>return None,
            };
            self.exceptions.patch(cat,id,until.map(|until|Entry{chat:chat.clone(),until,tone}),adding);
        }
        if adding {self.picker=None;}
        if resetting{
            self.exceptions.clearing.pop_front();
            return self.exceptions.next();
        }
        None
    }
}
pub(super) fn advance(app:&mut App,state:&mut State){
    if let Some(id)=state.exceptions.next() && !app.change_exception(id,Change::Reset){
        state.exceptions.clearing.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::test_dialog,telegram::filters::PeerClass};

    fn value(peer:i64, until:i32)->Entry{
        Entry{chat:test_dialog(peer),until,tone:None}
    }

    fn dialog(chat_id:i64,notification_exception:bool,mute_until:Option<i32>)->FilterDialog{
        FilterDialog{
            chat_id,class:PeerClass::NonContact,folder_id:Some(1),muted:true,silent_posts:None,mute_until,
            tone:Some(Tone::Ringtone(25)),timer_access:Default::default(),history_ttl:0,
            admin_access:Default::default(),channel_menu:None,private_attachments:Default::default(),can_post_messages:false,
            notification_exception,notification_reply:Default::default(),no_forwards:false,
            channel_pts:Default::default(),read_inbox_max_id:0,unread_count:0,forum_badge:None,unread_mark:false,unread_mentions_count:0,fake_unread_while_opened:false,
        }
    }

    #[test]
    fn replay_of_own_updates_does_not_restore_deleted_accounts_or_request_another_page(){
        let mut state=State::default();
        let cat=Category::Private;
        state.exceptions.list[cat as usize].load();
        state.push_peer(50,None,Some(37),Some(Tone::Ringtone(15)));
        state.push_peer(51,None,Some(38),None);
        state.push_peer(52,None,None,None);
        let mut deleted=test_dialog(51);
        deleted.title.clear();
        let chats=[test_dialog(49),deleted.clone()];
        let settings=HashMap::from([(49,dialog(49,true,Some(0))),(51,dialog(51,false,Some(55)))]);
        state.receive_exceptions(cat,Ok(vec![value(50,1),value(51,1),value(52,1)]),chats.iter(),&settings);
        assert!(state.exceptions.pending_values.is_empty());
        state.push_peer(51,Some(&deleted),Some(38),None);
        let list=state.exceptions.for_category(cat);
        assert!(!list.needs_load()&&!list.pending);
        let rows=list.values.as_ref().unwrap();
        assert_eq!(rows.iter().map(|r|(r.chat.id,r.until,r.tone)).collect::<Vec<_>>(),[
            (49,0,Some(Tone::Ringtone(25))),(50,37,Some(Tone::Ringtone(15)))
        ]);
    }

    #[test]
    fn archived_dialogs_and_live_values_converge_before_or_after_full_page(){
        let cat=Category::Private;
        for late in [false,true]{
            let mut state=State::default();
            state.exceptions.list[cat as usize].load();
            let chats=[test_dialog(5),test_dialog(9),test_dialog(8)];
            let settings=[dialog(5,true,Some(0)),dialog(9,true,None),dialog(8,false,Some(18))];
            if !late {state.update_dialogs(&chats,&settings);}
            state.receive_exceptions(cat,Ok(vec![value(9,190),value(6,90),value(8,58)]),std::iter::empty(),&HashMap::new());
            if late {state.update_dialogs(&chats,&settings);}
            assert_eq!(state.exceptions.for_category(cat).values.as_ref().unwrap().iter().map(|r|r.chat.id).collect::<Vec<_>>(),[5,6]);
            state.adding=Some(6);
            state.change_finished(6,None,Change::Muted(true),true);
            assert_eq!(state.exceptions.for_category(cat).values.as_ref().unwrap()[0].chat.id,6);
            state.exceptions.clearing=VecDeque::from([6,5]);
            assert_eq!(state.change_finished(6,None,Change::Reset,true),Some(5));
            assert!(state.change_finished(5,None,Change::Reset,false).is_none());
            assert!(state.exceptions.lookup(5).is_some()&&state.exceptions.clearing.is_empty());
        }
    }
}
