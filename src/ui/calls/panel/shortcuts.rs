//! Hold-to-talk is scoped to an active group call. No global hook is
//! installed. Only the shortcut chosen in the visible recorder is polled.
use super::*;

pub(super) fn record(ui:&egui::Ui)->Option<(u16,u8,String)>{
    ui.input(|i|i.events.iter().find_map(|event|{
        let egui::Event::Key{key,pressed:true,repeat:false,modifiers,..}=event else{return None};
        let name=key.name();
        let code=match key{
            egui::Key::Space=>0x20,
            egui::Key::Tab=>0x09,
            egui::Key::Enter=>0x0d,
            egui::Key::Insert=>0x2d,
            egui::Key::Delete=>0x2e,
            egui::Key::Home=>0x24,
            egui::Key::End=>0x23,
            _ if name.len()==1 && name.as_bytes()[0].is_ascii_alphanumeric()=>u16::from(name.as_bytes()[0].to_ascii_uppercase()),
            _=>0x6f+name.strip_prefix('F')?.parse::<u16>().ok().filter(|v|(1..=24).contains(v))?,
        };
        let flags=u8::from(modifiers.ctrl)|u8::from(modifiers.alt)<<1|u8::from(modifiers.shift)<<2;
        let mut label=String::new();
        for (flag,part) in [(1,"Ctrl + "),(2,"Alt + "),(4,"Shift + ")]{
            if flags&flag!=0{label.push_str(part);}
        }
        label.push_str(if code==0x20{"Пробел"}else{name});
        Some((code,flags,label))
    }))
}

#[cfg(windows)]
fn held(key:u16,flags:u8)->bool{
    let down=|code:u16|unsafe{windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(i32::from(code))<0};
    (1..=0xfe).contains(&key) && down(key) && [(1,0x11),(2,0x12),(4,0x10)].into_iter().all(|(bit,vk)|flags&bit==0 || down(vk))
}

#[cfg(not(windows))]
fn held(_:u16,_:u8)->bool{false}

impl Panel{
    pub(super) fn hotkey(&mut self,ui:&egui::Ui,app:&RAyugramApp,view:&View){
        let pref=&app.settings.audio.push_to_talk;
        let allowed=self.dialog.is_none() && !self.menu && !self.chat_open && !view.room.locked && view.stage==Stage::Connected;
        let configured=pref.enabled && pref.combination.is_some();
        let global=allowed && configured && pref.combination.as_ref().is_some_and(|(vk,flags,_)|held(*vk,*flags));
        let space=allowed && ui.input(|i|i.focused && i.key_down(egui::Key::Space));
        if configured || self.key_held {ui.ctx().request_repaint_after(Duration::from_millis(20));}
        if global || space {
            self.release_key=None;
            if !self.key_held && view.muted {
                self.key_held=true;
                send(app,view,Control::Muted(false));
            }
        }else if self.key_held {
            let delay=if configured && allowed{pref.delay_ms.min(2000)}else{0};
            if self.release_key.get_or_insert_with(Instant::now).elapsed()>=Duration::from_millis(u64::from(delay)) || !allowed{
                self.release_key=None;
                self.key_held=false;
                if !view.room.locked{send(app,view,Control::Muted(true));}
            }
        }
    }
}
