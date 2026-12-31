//! AyuGram Desktop, window/notifications_manager.cpp and media/audio/media_audio_track.cpp.
//! A player and an audio cache belong to one authenticated session. Requests for
//! previews must never wake a player in another account or supersede a later choice.
pub(super) mod overlay;
mod delivery;
mod popup;
pub(crate) use delivery::{enqueue,present};
#[cfg(windows)]
pub(super) mod windows;
use eframe::egui;

#[derive(Debug,PartialEq,Eq)]
enum Action {Open, Dismiss, Mark, Reply(String), Failed}

struct Content {
    title:String,
    subtitle:String,
    body:String,
    mark:bool,
    reply:bool,
    picture:bool,
}

#[derive(Default,Clone,Copy,PartialEq,Eq)]
struct Policy {
    locked:bool,
    suppress_custom:bool,
    suppress_sound:bool,
    suppress_flash:bool,
    busy:bool,
}
use crate::{
    app::RAyugramApp as App,
    config::NotificationPreferences,
    media::{chime, voice::AudioDevice},
    telegram::{
        Command, channel_tools::Tone,
        settings_notifications::{Category, tones::Request},
    },
};
use std::{collections::{HashSet, VecDeque}, sync::Arc, time::{Duration,Instant}};

#[derive(Default)]
pub(crate) struct Hub {
    traffic:delivery::Traffic,
    sounds: VecDeque<(i64, Arc<[i16]>)>,
    loading:HashSet<i64>,
    pending:Option<(i64,u8,Instant)>,
    pending_preview:Option<(i64,u8)>,
    sound: chime::Player,
    preview: chime::Player,
}

pub(crate) fn level_key(account:i64, category:Category, peer:Option<i64>)->String{
    match peer{
        Some(id)=>format!("{account}:peer:{id}"),
        None=>format!("{account}:{}",category as usize),
    }
}

pub(crate) fn level(prefs:&NotificationPreferences,account:i64,category:Category,peer:Option<i64>)->u8{
    prefs.volumes.get(&level_key(account,category,peer)).copied().unwrap_or(100).clamp(1,100)
}

fn delivery_level(prefs:&NotificationPreferences,account:i64,category:Category,peer:i64)->u8{
    // Zero means inherit. A thread override takes precedence over the category.
    [Some(peer),None].into_iter()
        .find_map(|key|prefs.volumes.get(&level_key(account,category,key)).filter(|&&v|v>0))
        .copied().unwrap_or(prefs.volume).clamp(1,100)
}

pub(crate) fn play(app:&mut App,tone:Tone,volume:u8,preview:bool){
    let hub=&mut app.alerts;
    if preview {
        hub.cancel_preview();
    }else{
        hub.pending=None;
    }
    let pcm=match tone {
        Tone::None=>return,
        Tone::Default=>chime::default_pcm().ok(),
        Tone::Ringtone(id)=>{
            if let Some((_,samples))=hub.sounds.iter().find(|(k,_)| *k==id){
                Some(samples.clone())
            }else{
                if preview{ hub.pending_preview=Some((id,volume)); }
                else { hub.pending=Some((id,volume,Instant::now())); }
                if hub.loading.insert(id){
                    app.send(Command::Tone{account:app.account.id,generation:app.auth_generation,request:Request::Play(id)});
                }
                return;
            }
        }
    };
    if let Some(pcm)=pcm{
        let output=app.settings.audio.output.clone();
        if preview{hub.preview.play(pcm,volume,output)}
        else{hub.sound.play(pcm,volume,output)}
    }
}
impl Hub {
    pub fn cancel_preview(&mut self){
        self.pending_preview=None;
        self.preview.stop();
    }
    pub fn invalidate_tones(&mut self){
        self.sounds.clear();
    }
    pub fn received(&mut self,id:i64,pcm:Result<Arc<[i16]>,String>,device:Option<AudioDevice>,allow_sound:bool)->Result<(),String>{
        self.loading.remove(&id);
        let preview=self.pending_preview.take_if(|(k,_)|*k==id);
        let alert=self.pending.take_if(|(k,_,_)|*k==id);
        if let Ok(samples)=&pcm {
            if self.sounds.len()>=4{ self.sounds.pop_front(); }
            self.sounds.push_back((id,samples.clone()));
        }
        if let Some((_,volume,when))=alert && allow_sound && when.elapsed()<Duration::from_secs(5)
            && let Some(samples)=pcm.clone().ok().or_else(||chime::default_pcm().ok()){
            self.sound.play(samples,volume,device.clone());
        }
        if let Some((_,volume))=preview {self.preview.play(pcm?,volume,device);}
        Ok(())
    }
}
