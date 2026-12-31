//! Phone calls are media in the history, even though they arrive as service
//! messages. Keep the result separate from the call log's direction.
use grammers_session::types::PeerId;
use grammers_tl_types::enums::{MessageAction,PhoneCallDiscardReason};
use serde::{Deserialize,Serialize};
use crate::telegram::settings_security::labels::{counted,tr};

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
enum ResultKind { Regular, Missed, Busy, Invitation, Active }

#[derive(Debug,Clone,Serialize,Deserialize)]
pub(crate) struct Call {
 result:ResultKind,
 pub video:bool,
 pub conference_id:Option<i64>,
 pub other_participants:Vec<i64>,
 duration:u32,
}

impl Call {
 pub fn from_action(action:&MessageAction)->Option<Self>{
  use ResultKind::*;
  Some(match action{
   MessageAction::PhoneCall(call)=>Self{
     result:match call.reason.as_ref(){
      Some(PhoneCallDiscardReason::Missed)=>Missed,
      Some(PhoneCallDiscardReason::Busy)=>Busy,
      _=>Regular,
     },
     video:call.video, conference_id:None, other_participants:Vec::new(),
     duration:call.duration.unwrap_or_default().max(0) as u32,
   },
   MessageAction::ConferenceCall(call)=>{
    let duration=call.duration.unwrap_or_default().max(0) as u32;
    let result=if duration!=0{Regular}else if call.missed{Missed}else if call.active{Active}else{Invitation};
    Self{ result, duration, video:call.video, conference_id:(call.call_id!=0).then_some(call.call_id),
     other_participants:call.other_participants.iter().flatten().filter_map(|p|PeerId::from(p.clone()).bot_api_dialog_id()).collect() }
   },
   _=>return None,
  })
 }

 pub fn conference(&self)->bool{self.conference_id.is_some()}
 pub fn missed(&self)->bool{matches!(self.result,ResultKind::Missed|ResultKind::Busy)}

 // Data::MediaCall::Text has different labels for missed outgoing, busy
 // incoming and expired group invitations. It does not infer from duration.
 pub fn title(&self,outgoing:bool)->&'static str{
  use ResultKind::*;
  match (self.result,outgoing){
   (Active,_)=>tr("lng_call_ongoing","Групповой звонок"),
   (Invitation,_)=>tr("lng_call_invitation","Приглашение в групповой звонок"),
   (Missed,true)=>match (self.conference(),self.video) {
 (true,_)=>tr("lng_call_group_declined","Отклонённый групповой звонок"),
 (false,true)=>tr("lng_call_video_cancelled","Отменённый видеозвонок"),
 (false,false)=>tr("lng_call_cancelled","Отменённый звонок"),
},
   (_,true)=>match (self.conference(),self.video) {
 (true,_)=>tr("lng_call_group_outgoing","Исходящий групповой звонок"),
 (false,true)=>tr("lng_call_video_outgoing","Исходящий видеозвонок"),
 (false,false)=>tr("lng_call_outgoing","Исходящий звонок"),
},
   (Missed,false)=>match (self.conference(),self.video) {
 (true,_)=>tr("lng_call_group_missed","Пропущенный групповой звонок"),
 (false,true)=>tr("lng_call_video_missed","Пропущенный видеозвонок"),
 (false,false)=>tr("lng_call_missed","Пропущенный звонок"),
},
   (Busy,false) if self.video=>tr("lng_call_video_declined","Отклонённый видеозвонок"),
   (Busy,false)=>tr("lng_call_declined","Отклонённый звонок"),
   (Regular,false)=>match (self.conference(),self.video) {
 (true,_)=>tr("lng_call_group_incoming","Входящий групповой звонок"),
 (false,true)=>tr("lng_call_video_incoming","Входящий видеозвонок"),
 (false,false)=>tr("lng_call_incoming","Входящий звонок"),
},
  }
 }

 pub fn preview(&self,outgoing:bool)->String{
  let title=self.title(outgoing);
  if self.duration==0{return title.to_owned();}
  tr("lng_call_type_and_duration","{type} ({duration})")
    .replace("{type}",title).replace("{duration}",&duration_words(self.duration))
 }

 pub fn status(&self,time:String)->String{
  if self.duration==0||self.missed(){return time;}
  tr("lng_call_duration_info","{time}, {duration}").replace("{time}",&time).replace("{duration}",&duration_words(self.duration))
 }
}

fn duration_words(seconds:u32)->String{
 let n=seconds as usize;
 if n<60{return counted("lng_seconds",n,["{count} секунда","{count} секунды","{count} секунд"]);}
 let mins=counted("lng_duration_minsec_minutes",n/60,["{count} мин.";3]);
 let secs=counted("lng_duration_minsec_seconds",n%60,["{count} сек.";3]);
 tr("lng_duration_minutes_seconds","{minutes_count} {seconds_count}")
   .replace("{minutes_count}",&mins).replace("{seconds_count}",&secs)
}

#[cfg(test)]
mod tests{
 use super::*;
 use grammers_tl_types::types::{MessageActionPhoneCall,MessageActionConferenceCall};
 fn phone(reason:Option<PhoneCallDiscardReason>,seconds:i32,video:bool)->Call{
  Call::from_action(&MessageActionPhoneCall{call_id:1,video,duration:Some(seconds),reason}.into()).unwrap()
 }
 #[test]
 fn missed_is_cancelled_only_for_the_caller(){
  use PhoneCallDiscardReason::{Busy,Missed};
  let c=phone(Some(Missed),0,false);
  assert_eq!(c.title(true),"Отменённый звонок");
  assert_eq!(c.title(false),"Пропущенный звонок");
  let busy=phone(Some(Busy),9,true);
  assert_eq!(busy.title(true),"Исходящий видеозвонок");
  assert_eq!(busy.title(false),"Отклонённый видеозвонок");
  assert!(busy.missed());
  assert_eq!(busy.status("10:00".into()),"10:00");
  assert_eq!(phone(None,31,false).preview(false),"Входящий звонок (31 секунда)");
  assert_eq!(phone(None,14,false).status("9:14".into()),"9:14, 14 секунд");
  assert_eq!(phone(None,65,false).status("9:14".into()),"9:14, 1 мин. 5 сек.");
 }
 #[test]
 fn conference_results_respect_duration_then_missed_then_active(){
   for (duration,missed,active,result) in [
     (Some(9),true,true,ResultKind::Regular),(Some(0),true,true,ResultKind::Missed),
     (None,false,true,ResultKind::Active),(None,false,false,ResultKind::Invitation)]{
      let action=MessageActionConferenceCall{missed,active,video:true,call_id:37,duration,other_participants:None};
      let c=Call::from_action(&action.into()).unwrap();
      assert!(c.conference());
      assert_eq!(c.result,result);
   }
 }
}
