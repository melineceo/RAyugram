//! Call waiting tracks loop. Other events are edge triggered, even if
//! Telegram publishes several participant updates for the same change.
use super::*;
use crate::media::voice::{self, AudioDevice, Playback};
use anyhow::Result;
use std::sync::mpsc;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Cue {Incoming, Outgoing, Connect, Busy, End, GroupConnect, GroupStart, GroupEnd, Allowed, Record}
impl Cue {
    fn bytes(self)->&'static [u8]{
        macro_rules! sound {
            ($file:literal)=>{include_bytes!(concat!("../../../.upstream/AyuGramDesktop/Telegram/Resources/sounds/",$file,".mp3"))};
        }
        match self{
            Self::Incoming=>sound!("call_incoming"),
            Self::Outgoing=>sound!("call_outgoing"),
            Self::Connect=>sound!("call_connect"),
            Self::Busy=>sound!("call_busy"),
            Self::End=>sound!("call_end"),
            Self::GroupStart=>sound!("group_call_start"),
            Self::GroupEnd=>sound!("group_call_end"),
            Self::GroupConnect=>sound!("group_call_connect"),
            Self::Allowed=>sound!("group_call_allowed"),
            Self::Record=>sound!("group_call_recording_start"),
        }
    }

    fn decode(self)->Result<Vec<i16>>{
        let mut result=crate::media::chime::mp3(self.bytes(),60)?;
        if self==Self::GroupConnect{
            // kPlayConnectingEach in calls_group_call.cpp.
            result.resize(voice::RATE*3056/1000,0);
        }
        Ok(result)
    }

    fn play(self,device:Option<AudioDevice>,cancel:mpsc::Receiver<()>){
        let Ok(pcm)=self.decode()else{return};
        if !matches!(cancel.try_recv(),Err(mpsc::TryRecvError::Empty)){return;}
        let repeat=matches!(self,Self::Incoming|Self::Outgoing|Self::GroupConnect);
        let Ok(track)=Playback::with_loop(pcm,device.as_ref(),repeat) else{return};
        while track.playing(){
            if !matches!(cancel.recv_timeout(Duration::from_millis(120)),Err(mpsc::RecvTimeoutError::Timeout)){break;}
        }
    }
}
#[derive(Default)]
pub(super) struct Sound{
    // Dropping the sender also stops the current track on logout or redial.
    playing:Option<(Cue,mpsc::Sender<()>)>,
}
#[derive(Debug,PartialEq,Eq)]
enum Change{Keep,Stop,Play(Cue)}

fn change(old:Option<&View>,view:&View)->Change{
    use Change::*;
    let old=old.filter(|was|was.token()==view.token());
    if view.direct(){
        if old.is_some_and(|p|p.stage==view.stage){return Keep;}
        return match view.stage{
            Stage::Requesting|Stage::Waiting|Stage::Ringing=>Play(Cue::Outgoing),
            Stage::Incoming=>Play(Cue::Incoming),
            Stage::Exchanging=>Play(Cue::Connect),
            Stage::Busy=>Play(Cue::Busy),
            Stage::Failed|Stage::Ended=>Play(Cue::End),
            Stage::Preview=>Stop,
            Stage::Connecting|Stage::Connected=>if old.is_some_and(|p|p.stage==Stage::Incoming){Stop}else{Keep},
        };
    }
    if view.room.scheduled.is_some(){return Stop;}
    if view.stage.finished(){return if view.started.is_some(){Play(Cue::GroupEnd)}else{Stop};}
    if view.stage==Stage::Connecting && old.is_some_and(|p|p.stage==Stage::Connected){return Play(Cue::GroupConnect);}
    if view.stage==Stage::Connected{
        if old.is_none_or(|p|p.started.is_none()){return Play(Cue::GroupStart);}
        if old.is_some_and(|p|!p.room.recording&&view.room.recording){return Play(Cue::Record);}
        if old.is_some_and(|p|p.room.locked&&!view.room.locked){return Play(Cue::Allowed);}
        if old.is_some_and(|p|p.stage!=Stage::Connected){return Stop;}
    }
    Keep
}

impl Sound {
    pub fn update(&mut self,old:Option<&View>,view:&View,device:Option<AudioDevice>){
        match change(old,view){
            Change::Keep=>(),
            Change::Stop=>self.playing=None,
            Change::Play(cue)=>{
                if self.playing.as_ref().is_some_and(|(previous,_)|*previous==cue) &&
                    matches!(cue,Cue::Outgoing|Cue::Incoming|Cue::GroupEnd){return;}
                let (tx,rx)=mpsc::channel();
                self.playing=Some((cue,tx));
                let _=std::thread::Builder::new().name("call-sound".into()).spawn(move||cue.play(device,rx));
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn every_ayu_call_track_decodes_without_opening_an_audio_device(){
        for c in [Cue::Incoming,Cue::Outgoing,Cue::Connect,Cue::Busy,Cue::End,Cue::GroupStart,Cue::GroupEnd,Cue::GroupConnect,Cue::Allowed,Cue::Record] {
            let pcm=c.decode().unwrap();
            assert!(pcm.len()>voice::RATE/20 && pcm.iter().any(|s|s.unsigned_abs()>20),"{c:?}");
            if c==Cue::GroupConnect{assert_eq!(pcm.len(),146688);}
        }
    }
    #[test]
    fn cue_requires_an_actual_transition(){
        let mut a=View::preview(7,"Example".into());
        assert_eq!(change(None,&a),Change::Stop);
        a.stage=Stage::Ringing;
        assert_eq!(change(None,&a),Change::Play(Cue::Outgoing));
        assert_eq!(change(Some(&a),&a),Change::Keep);
        let mut b=a.clone();
        b.stage=Stage::Busy;
        assert_eq!(change(Some(&a),&b),Change::Play(Cue::Busy));
        b.kind=Kind::Group{broadcast:false}; b.stage=Stage::Connected;b.started=Some(Instant::now());
        assert_eq!(change(None,&b),Change::Play(Cue::GroupStart));
        let mut c=b.clone();
        c.room.recording=true;
        assert_eq!(change(Some(&b),&c),Change::Play(Cue::Record));
        assert_eq!(change(Some(&c),&c),Change::Keep);
        b.stage=Stage::Ended;
        assert_eq!(change(Some(&c),&b),Change::Play(Cue::GroupEnd));
    }
}
