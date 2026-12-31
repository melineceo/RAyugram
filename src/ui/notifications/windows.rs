//! Platform::Notifications, notifications_manager_win.cpp.
//! The desktop shortcut is only installed after an explicit opt-in. Keep
//! callbacks in process, scoped to one live notification and one session.
use super::{Action,Content,Policy,egui};
use crate::{desktop::links::{Links,Kind,APP_ID}, telegram::settings_security::labels::tr};
use std::{io,sync::mpsc::{self,Receiver},path::PathBuf};
use windows::{
    core::{HSTRING,Interface,IInspectable,PWSTR,Result as WinResult},
    Data::Xml::Dom::XmlDocument,
    Foundation::{IPropertyValue,TypedEventHandler},
    UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager as Manager,
        ToastActivatedEventArgs as Activated, ToastDismissalReason as Reason, ToastDismissedEventArgs as Dismissed,
        ToastNotificationMode as Mode, ToastNotifier},
    Win32::{System::RemoteDesktop::*,UI::Shell::*},
};

fn locked()->bool{
    let mut raw=PWSTR::null();
    let mut size=0;
    // SAFETY: WTS allocates the buffer. Only inspect the level-1 data
    // after validating both size and tag. Never retain a session name.
    unsafe {
        if WTSQuerySessionInformationW(None,WTS_CURRENT_SESSION,WTSSessionInfoEx,&mut raw,&mut size).is_err()
            ||raw.is_null(){return true;}
        let result=if size as usize>=std::mem::size_of::<WTSINFOEXW>(){
            let info=&*raw.0.cast::<WTSINFOEXW>();
            info.Level!=1 || info.Data.WTSInfoExLevel1.SessionFlags as u32!=WTS_SESSIONSTATE_UNLOCK
        }else{true};
        WTSFreeMemory(raw.0.cast());
        result
    }
}

fn policy_for(state:QUERY_USER_NOTIFICATION_STATE,lock:bool,focus:bool,native:bool,respect:bool)->Policy{
    let hide=state==QUNS_PRESENTATION_MODE;
    let custom=hide||state==QUNS_RUNNING_D3D_FULL_SCREEN||focus&&respect;
    Policy{
        locked:lock,
        suppress_custom:custom,
        suppress_sound:lock||hide||state==QUNS_NOT_PRESENT||focus&&(native||respect),
        suppress_flash:custom||focus&&native,
        busy:state==QUNS_BUSY,
    }
}
pub(super) fn policy(native:bool,respect:bool)->Policy{
    let state=unsafe{SHQueryUserNotificationState()}.unwrap_or(QUNS_ACCEPTS_NOTIFICATIONS);
    let focus=Manager::GetDefault().and_then(|settings|settings.NotificationMode())
        .is_ok_and(|mode|mode!=Mode::Unrestricted);
    policy_for(state,locked(),focus,native,respect)
}

fn notifier()->WinResult<ToastNotifier>{
    let id=HSTRING::from(APP_ID);
    unsafe { SetCurrentProcessExplicitAppUserModelID(&id)?; }
    Manager::CreateToastNotifierWithId(&id)
}

pub(in crate::ui) fn enable(links:&Links)->io::Result<()>{
    let had=links.registered()?;
    if !had{links.change(Kind::Notifications,true)?;}
    #[cfg(not(test))]
    if let Err(error)=notifier(){
        if !had{let _=links.change(Kind::Notifications,false);}
        return Err(error.into());
    }
    Ok(())
}

fn escape(s:&str)->String{
    let mut out=String::with_capacity(s.len());
    for c in s.chars(){
        match c{
            '<'=>out.push_str("&lt;"),'>'=>out.push_str("&gt;"),'&'=>out.push_str("&amp;"),
            '"'=>out.push_str("&quot;"),'\''=>out.push_str("&apos;"),
            '\n'|'\t'|'\r'=>out.push(c),
            '\u{fffe}'|'\u{ffff}'|'\0'..='\x1f'=>{},
            _=>out.push(c),
        }
    }
    out
}

fn xml(c:&Content,icon:Option<&str>)->String{
    let mut text=String::from(r#"<toast launch="open"><visual><binding template="ToastGeneric">"#);
    if let Some(url)=icon.filter(|_|c.picture){
        text+=&format!(r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#,escape(url));
    }
    text+=&format!(r#"<text hint-maxLines="1">{}</text>"#,escape(&c.title));
    if !c.subtitle.is_empty(){text+=&format!("<text>{}</text>",escape(&c.subtitle));}
    text+=&format!("<text>{}</text></binding></visual>",escape(&c.body));
    if c.mark{
        text+="<actions>";
        if c.reply{
            let placeholder=escape(tr("lng_message_ph","Сообщение..."));
            let send=escape(tr("lng_send_button","Отправить"));
            text+=&format!(r#"<input id="fastReply" type="text" placeHolderContent="{placeholder}"/><action content="{send}" arguments="reply" activationType="background" hint-inputId="fastReply"/>"#);
        }
        let mark=escape(tr("lng_context_mark_read","Прочитать"));
        text+=&format!(r#"<action content="{mark}" arguments="mark" activationType="background"/></actions>"#);
    }
    text+=r#"<audio silent="true"/></toast>"#;
    text
}

fn activation(args:&IInspectable)->Action{
    let Ok(args)=args.cast::<Activated>() else{return Action::Open};
    match args.Arguments().unwrap_or_default().to_string_lossy().as_str(){
        "reply"=>args.UserInput()
            .and_then(|input|input.Lookup(&HSTRING::from("fastReply")))
            .and_then(|input|input.cast::<IPropertyValue>())
            .and_then(|value|value.GetString())
            .map(|s|Action::Reply(s.to_string_lossy())).unwrap_or(Action::Dismiss),
        "mark"=>Action::Mark,
        "open"|""=>Action::Open,
        _=>Action::Dismiss,
    }
}

// ToastGeneric requires a file URI. Only the scaled visible thumbnail
// crosses the shell boundary, owned and removed with its notification.
struct Photo(PathBuf);
impl Drop for Photo{
    fn drop(&mut self){let _=std::fs::remove_file(&self.0);}
}
impl Photo{
    fn new(image:&image::RgbaImage)->Option<Self>{
        let name=std::env::temp_dir().join(format!("RAyugram-{}.png",uuid::Uuid::new_v4()));
        let f=std::fs::File::create_new(&name).ok()?;
        let photo=Self(name);
        let thumb=image::imageops::thumbnail(image,80,80);
        thumb.write_to(&mut std::io::BufWriter::new(f),image::ImageFormat::Png).ok()?;
        Some(photo)
    }
    fn url(&self)->String{
        let path=self.0.to_string_lossy().replace('\\',"/")
            .replace('%',"%25").replace('#',"%23").replace(' ',"%20");
        format!("file:///{path}")
    }
}
pub(super) struct Balloon {
    notifier:ToastNotifier,
    toast:ToastNotification,
    tokens:[i64;3],
    pub receiver:Receiver<Action>,
    _avatar:Option<Photo>,
}
impl Drop for Balloon{
    fn drop(&mut self){
        let _=self.toast.RemoveActivated(self.tokens[0]);
        let _=self.toast.RemoveDismissed(self.tokens[1]);
        let _=self.toast.RemoveFailed(self.tokens[2]);
        let _=self.notifier.Hide(&self.toast);
    }
}

pub(super) fn show(ctx:&egui::Context,links:&Links,c:&Content,image:Option<&image::RgbaImage>)->io::Result<Option<Balloon>>{
    if !links.registered()?||cfg!(test){return Err(io::ErrorKind::NotFound.into());}
    let notifier=notifier()?;
    if notifier.Setting()?!=NotificationSetting::Enabled{return Ok(None);}
    let avatar=image.filter(|_|c.picture).and_then(Photo::new);
    let document=XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml(c,avatar.as_ref().map(Photo::url).as_deref())))?;
    let toast=ToastNotification::CreateToastNotification(&document)?;
    let (tx,receiver)=mpsc::channel();
    let active={
        let tx=tx.clone();
        let ctx=ctx.clone();
        toast.Activated(&TypedEventHandler::<ToastNotification,IInspectable>::new(move |_,args|{
            let action=args.as_ref().map_or(Action::Open,activation);
            let _=tx.send(action);
            ctx.request_repaint();
            Ok(())
        }))?
    };
    let dismissed={
        let tx=tx.clone();
        let ctx=ctx.clone();
        toast.Dismissed(&TypedEventHandler::<ToastNotification,Dismissed>::new(move |_,args|{
            if args.as_ref().and_then(|a|a.Reason().ok())==Some(Reason::UserCanceled){
                let _=tx.send(Action::Dismiss);
                ctx.request_repaint();
            }
            Ok(())
        }))?
    };
    let failed={
        let ctx=ctx.clone();
        toast.Failed(&TypedEventHandler::new(move |_,_|{
            let _=tx.send(Action::Failed);
            ctx.request_repaint();
            Ok(())
        }))?
    };
    notifier.Show(&toast)?;
    Ok(Some(Balloon{notifier,toast,tokens:[active,dismissed,failed],receiver,_avatar:avatar}))
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn desktop_notification_policy_distinguishes_presentation_games_and_lock(){
        let mode=|s|policy_for(s,false,false,false,false);
        assert!(mode(QUNS_PRESENTATION_MODE).suppress_custom && mode(QUNS_PRESENTATION_MODE).suppress_sound);
        assert!(mode(QUNS_RUNNING_D3D_FULL_SCREEN).suppress_custom && !mode(QUNS_RUNNING_D3D_FULL_SCREEN).suppress_sound);
        assert!(mode(QUNS_NOT_PRESENT).suppress_sound && !mode(QUNS_NOT_PRESENT).suppress_custom);
        assert!(policy_for(QUNS_BUSY,true,false,false,false).suppress_sound);
        for (native,respect) in [(false,false),(false,true),(true,false)]{
            let p=policy_for(QUNS_BUSY,false,true,native,respect);
            assert_eq!(p.suppress_custom,respect);
            assert_eq!(p.suppress_sound,respect||native);
            assert_eq!(p.suppress_flash,respect||native);
        }
    }

    #[test]
    fn notification_template_escapes_chat_data_and_is_accepted_by_windows()->WinResult<()>{
        let unsafe_name="</text><action a='bad'/>&\0\"";
        let mut c=Content{title:unsafe_name.into(),body:"Привет 😺\u{1}".into(),subtitle:"<name>".into(),mark:true,reply:true,picture:true};
        for i in 0..3{
            let data=xml(&c,Some("file:///C:/A&B.png"));
            let doc=XmlDocument::new()?;
            doc.LoadXml(&HSTRING::from(data.as_str()))?;
            let _=ToastNotification::CreateToastNotification(&doc)?;
            assert!(!data.contains("<action a="));
            assert!(data.contains("&lt;/text&gt;"));
            assert_eq!(data.contains("fastReply"),i==0);
            assert_eq!(data.contains("arguments=\"mark\""),i<2);
            assert_eq!(data.contains("A&amp;B"),i<2);
            c.reply=false;
            c.mark=i==0;
            c.picture=i==0;
        }
        Ok(())
    }
}
