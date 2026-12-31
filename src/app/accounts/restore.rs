//! window_saved_windows.cpp, MainWidget::chatStackForSave. This client has
//! one primary history window. Secondary transient surfaces (calls, media,
//! payment and web views) are never reopened as a side effect of logging in.
use super::{AppPaths,RAyugramApp as App,Screen,ui};
use crate::{storage::{atomic::write_atomic,protected},telegram::directory::{Destination,PeerTarget}};
use eframe::egui;
use raw_window_handle::{HasWindowHandle,RawWindowHandle};
use serde::{Deserialize,Serialize};
use ring::digest::{digest,SHA256};
use std::{fs,io,path::{Path,PathBuf},time::{Duration,Instant}};
use windows_sys::Win32::{Foundation::{HWND,RECT},UI::WindowsAndMessaging::*};

const BINDING:&[u8]=b"RAyugram primary window 1";
const SAVE_DELAY:Duration=Duration::from_secs(1);

#[derive(Clone,Copy,PartialEq,Debug,Serialize,Deserialize)]
struct Placement {
    x:i32,y:i32,w:i32,h:i32,maximized:bool,
}

fn placement(hwnd:HWND)->Option<WINDOWPLACEMENT>{
    let mut current=WINDOWPLACEMENT{length:size_of::<WINDOWPLACEMENT>() as u32,..Default::default()};
    // SAFETY: handle borrowed from the current eframe frame on the UI thread.
    (unsafe{GetWindowPlacement(hwnd,&mut current)}!=0).then_some(current)
}

impl Placement{
    fn valid(self)->bool{
        self.x.unsigned_abs()<1_000_000&&self.y.unsigned_abs()<1_000_000
            &&(200..=65536).contains(&self.w)&&(200..=65536).contains(&self.h)
    }
    fn read(hwnd:HWND)->Option<Self>{
        let wp=placement(hwnd)?;
        let r=wp.rcNormalPosition;
        let p=Self{x:r.left,y:r.top,w:r.right.checked_sub(r.left)?,h:r.bottom.checked_sub(r.top)?,
            maximized:wp.showCmd==SW_SHOWMAXIMIZED as u32 || wp.flags&WPF_RESTORETOMAXIMIZED!=0};
        p.valid().then_some(p)
    }
    fn apply(self,hwnd:HWND){
        if !self.valid(){return}
        let Some(mut wp)=placement(hwnd) else{return};
        wp.rcNormalPosition=RECT{left:self.x,top:self.y,right:self.x+self.w,bottom:self.y+self.h};
        wp.flags=0;
        wp.showCmd=if self.maximized{SW_SHOWMAXIMIZED}else{SW_SHOWNORMAL} as u32;
        // Keep workspace coordinates paired with GetWindowPlacement. Windows
        // corrects off-screen bounds when the saved monitor is disconnected.
        unsafe{SetWindowPlacement(hwnd,&wp);}
    }
}

#[derive(Clone,Copy,PartialEq,Eq,Debug,Serialize,Deserialize)]
enum Section{Chat,Topic(i32),Direct(i64),Discussion(i32)}

#[derive(Clone,Copy,PartialEq,Eq,Debug,Serialize,Deserialize)]
struct Active{peer:i64,section:Section}
impl Active{
    fn get(app:&App)->Option<Self>{
        let peer=app.selected_chat?;
        let section=if let Some(d)=&app.channel_tools.discussion && d.source.0==peer{
            Section::Discussion(d.source.1)
        }else if let Some(id)=app.forum.topic_id(peer){
            Section::Topic(id)
        }else if app.direct_topics.chat==Some(peer)&&let Some(id)=app.direct_topics.selected{
            Section::Direct(id)
        }else{Section::Chat};
        Some(Self{peer,section})
    }
    fn valid(self)->bool{
        self.peer!=crate::model::ARCHIVE_ROW_ID&&grammers_session::types::PeerId::from_bot_api_dialog_id(self.peer).is_some()&&
            match self.section{
                Section::Topic(id)|Section::Discussion(id)=>id>0,
                Section::Direct(id)=>id!=0,
                _=>true,
            }
    }
}

#[derive(Clone,Copy,PartialEq,Debug,Serialize,Deserialize)]
struct Snapshot{
    account:i64,
    slot:u32,
    placement:Option<Placement>,
    active:Option<Active>,
}

impl Snapshot{
    fn load(file:&Path,slot:u32,account:i64)->Option<Self>{
        let bytes=protected::small_file(file,16*1024).ok()?;
        // Also check the DPAPI envelope. Some header bytes are ignored by
        // Windows, so corruption there may still yield a valid plaintext.
        let (checksum,sealed)=bytes.split_first_chunk::<32>()?;
        if digest(&SHA256,sealed).as_ref()!=checksum{return None}
        let saved:Self=serde_json::from_slice(&protected::open(BINDING,sealed).ok()?).ok()?;
        (saved.account==account&&account>0&&saved.slot==slot
            && saved.placement.is_none_or(Placement::valid)&&saved.active.is_none_or(Active::valid)).then_some(saved)
    }
    fn save(self,file:&Path)->io::Result<()>{
        let sealed=protected::seal(BINDING,&serde_json::to_vec(&self)?)?;
        let checksum=digest(&SHA256,&sealed);
        write_atomic(file,&[checksum.as_ref(),sealed.as_slice()].concat())
    }
}

struct Pending{
    to:Active,
    lookup:Option<u64>,
    opening_direct:bool,
    generation:u64,
    started:Instant,
}
impl Pending {
    fn new(to:Active,generation:u64)->Self{
        Self{to,lookup:None,opening_direct:false,generation,started:Instant::now()}
    }
    fn advance(&mut self,app:&mut App)->bool{
        let id=self.to.peer;
        if self.generation!=app.auth_generation||app.show_menu||app.show_settings||!app.search.is_empty()
            ||app.forwarding.selecting()||app.attachments.active()||app.show_archive
            ||app.selected_chat!=self.opening_direct.then_some(id)
            ||self.started.elapsed()>Duration::from_secs(30){
            return true
        }
        let chat=app.chats.iter().chain(&app.archived_chats).find(|c|c.id==id).cloned();
        let Some(chat)=chat else{
            if let Some(token)=self.lookup{
                return app.pending_open_peer!=Some((token,Destination::Restore));
            }
            if app.loading_chats{return false}
            if app.worker.is_none()||app.pending_open_peer.is_some(){return true}
            app.open_peer_link(PeerTarget::Id(id),Destination::Restore);
            self.lookup=app.pending_open_peer.map(|p|p.0);
            return false;
        };
        if !self.opening_direct{app.select_chat(id);}
        match self.to.section{
            Section::Topic(t) if chat.forum||chat.community=>app.select_forum_topic(id,t),
            Section::Discussion(post) if chat.broadcast=>ui::channel_tools::discussion::open(app,id,post),
            Section::Direct(peer) if chat.direct_messages=>{
                self.opening_direct=true;
                return ui::direct_topics::restore(app,&chat,peer)
            }
            _=>()
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Restore{
    enabled:Option<bool>,
    pending:Option<Pending>,
    last:Option<Snapshot>,
    dirty:Option<(Instant,PathBuf)>,
}
impl Restore{
    pub(super) fn tick(&mut self,base:&AppPaths,ctx:&egui::Context,frame:&eframe::Frame,slot:u32,app:&mut App){
        if app.screen!=Screen::Main||app.account.id<=0||app.signing_out||app.accounts.session_ended{return}
        let enabled=app.settings.desktop.restore_windows;
        if !enabled&&self.enabled==Some(false){return}
        let file=base.session.with_file_name("windows.bin");
        if !enabled {
            if self.enabled==Some(true){let _=fs::remove_file(file);}
            self.enabled=Some(false);
            self.pending=None;
            self.last=None;
            self.dirty=None;
            return;
        }
        if app.ayu.streamer_mode||app.passcode.locked(){return}
        let Some(RawWindowHandle::Win32(h))=frame.window_handle().ok().map(|h|h.as_raw()) else{return};
        let hwnd=h.hwnd.get() as HWND;
        if self.enabled.is_none(){
            // Do not display or mark anything read during a minimized launch.
            if unsafe{IsWindowVisible(hwnd)==0||IsIconic(hwnd)!=0}||!ctx.input(|i|i.focused){return}
            if let Some(saved)=Snapshot::load(&file,slot,app.account.id){
                if let Some(pos)=saved.placement{pos.apply(hwnd);}
                self.last=Some(saved);
                self.pending=saved.active.map(|to|Pending::new(to,app.auth_generation));
            }
        }
        self.enabled=Some(true);
        if self.last.is_some_and(|s|(s.slot,s.account)!=(slot,app.account.id)){
            self.pending=None;
        }
        if let Some(pending)=&mut self.pending{
            if !pending.advance(app){return}
            self.pending=None;
            ctx.request_repaint();
        }
        let current=Snapshot{account:app.account.id,slot,placement:Placement::read(hwnd),active:Active::get(app)};
        if self.last!=Some(current){
            self.last=Some(current);
            self.dirty=Some((Instant::now()+SAVE_DELAY,file));
        }
        if let Some((deadline,_))=&self.dirty{
            let remaining=deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero(){self.flush();}
            else{ctx.request_repaint_after(remaining);}
        }
    }
    fn flush(&mut self){
        if let Some((_,file))=self.dirty.take()&&let Some(snapshot)=self.last&&snapshot.save(&file).is_err(){
            tracing::warn!("Не удалось сохранить положение окна");
        }
    }
}
impl Drop for Restore{fn drop(&mut self){self.flush();}}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::app::test_dialog;

    #[test]
    fn snapshot_roundtrip_requires_the_matching_account_and_slot()->io::Result<()>{
        let path=std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let normal=Placement{x:-1200,y:30,w:890,h:630,maximized:true};
        let saved=Snapshot{account:800_184_211,slot:8,placement:Some(normal),
            active:Some(Active{peer:-1001111111111,section:Section::Topic(55)})};
        saved.save(&path)?;
        assert_eq!(Snapshot::load(&path,8,saved.account),Some(saved));
        assert_eq!(Snapshot::load(&path,2,saved.account),None);
        assert_eq!(Snapshot::load(&path,8,42),None);
        let bytes=fs::read(&path)?;
        assert!(!String::from_utf8_lossy(&bytes).contains("800184211"));
        for i in [0,32+6,bytes.len()/2,bytes.len()-1] {
            let mut corrupted=bytes.clone();
            corrupted[i]^=32;
            fs::write(&path,corrupted)?;
            assert_eq!(Snapshot::load(&path,8,saved.account),None);
        }
        fs::write(&path,&bytes[..31])?;
        assert_eq!(Snapshot::load(&path,8,saved.account),None);
        Snapshot{placement:Some(Placement{w:-40,..normal}),..saved}.save(&path)?;
        assert_eq!(Snapshot::load(&path,8,saved.account),None);
        fs::remove_file(path)
    }

    #[test]
    fn selection_and_session_changes_cancel_a_late_restore(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=6;
        app.loading_chats=true;
        let mut p=Pending::new(Active{peer:42,section:Section::Chat},app.auth_generation);
        assert!(!p.advance(&mut app));
        app.chats.extend([test_dialog(81),test_dialog(42)]);
        app.select_chat(81);
        assert!(p.advance(&mut app));
        assert_eq!(app.selected_chat,Some(81));
        app.close_chat();
        app.auth_generation+=1;
        assert!(p.advance(&mut app));
        assert_eq!(app.selected_chat,None);
    }

    #[test]
    fn restoring_a_topic_or_discussion_keeps_the_actual_parent(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.account.id=6;
        let mut chat=test_dialog(-1001111111111);
        chat.forum=true;
        chat.kind=crate::model::ChatKind::Group;
        let topic=Active{peer:chat.id,section:Section::Topic(61)};
        app.chats.push(chat);
        assert!(Pending::new(topic,app.auth_generation).advance(&mut app));
        assert_eq!(Active::get(&app),Some(topic));
        app.close_chat();
        let mut channel=test_dialog(-1002222222222);
        channel.broadcast=true;
        channel.kind=crate::model::ChatKind::Channel;
        let discussion=Active{peer:channel.id,section:Section::Discussion(7)};
        app.chats.push(channel);
        assert!(Pending::new(discussion,app.auth_generation).advance(&mut app));
        assert_eq!(Active::get(&app),Some(discussion));
        assert!(app.sending.is_empty());
    }
}
