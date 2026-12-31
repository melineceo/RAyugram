//! chat_helpers/emoji_sets_manager.cpp. The loader outlives the modal, and only
//! the current request's channel can change the artwork used by this window.
use crate::{
    app::RAyugramApp,
    telegram::{Command,emoji_sets::{self,Load,Progress,SETS},settings_security::labels::tr},
    ui::{appearance::layer,theme::{color,semibold}},
};
use eframe::egui::{self,Align2,Color32,ColorImage,FontId,Id,Rect,Sense,Stroke,Ui,pos2,vec2};
use std::{path::PathBuf,sync::mpsc::{self,Receiver,TryRecvError},time::{Instant,Duration}};
const PREVIEWS:[&[u8];4]=[
    include_bytes!("../../../assets/emoji/set0_preview.webp"),
    include_bytes!("../../../assets/emoji/set1_preview.webp"),
    include_bytes!("../../../assets/emoji/set2_preview.webp"),
    include_bytes!("../../../assets/emoji/set3_preview.webp"),
];

#[derive(Clone,Copy,PartialEq,Eq)]
enum Mode{Restore,Cache,Download}
struct Task{
    id:u8, mode:Mode, bytes:usize,
    scope:(i64,u64), updates:Receiver<Progress>,
}
#[derive(Default)]
pub(crate) struct State{
    open:bool, active:u8, ready:[bool;4], failed:Option<u8>,
    directory:Option<PathBuf>, pending:Option<Task>,
}

impl State {
    pub fn new(directory:Option<PathBuf>,id:u8)->Self{
        let mut state=Self{directory,..Self::default()};
        if (1..=3).contains(&id) && let Some(request)=state.request(id,Mode::Restore,(0,0)){
            cached(request);
        }
        state
    }
    fn request(&mut self,id:u8,mode:Mode,scope:(i64,u64))->Option<Load>{
        let directory=self.directory.clone()?;
        let (send,updates)=mpsc::channel();
        self.pending=Some(Task{id,mode,bytes:0,scope,updates});
        self.failed=None;
        Some(Load{account:scope.0,generation:scope.1,id,directory,count:super::emoji::count(),updates:send})
    }
    fn refresh(&mut self){
        self.ready[0]=true;
        for (i,set) in SETS.iter().enumerate().skip(1){
            self.ready[i]=self.directory.as_deref().is_some_and(|dir|{
                std::fs::metadata(emoji_sets::path(dir,i as u8)).is_ok_and(|m|m.is_file()&&m.len()==set.size as u64)
            });
        }
        self.failed=None;
    }
    pub fn leave(&mut self){
        self.open=false;
        if self.pending.as_ref().is_some_and(|task|task.mode!=Mode::Restore){self.pending=None;}
    }
}
fn cached(request:Load){
    let _=std::thread::Builder::new().name("emoji-artwork".to_owned()).spawn(move||{
        if let Ok(cells)=request.cached(){let _=request.updates.send(Progress::Ready(cells));}
    });
}

fn choose(ctx:&egui::Context,app:&mut RAyugramApp,id:u8,mode:Mode){
    if id as usize>=SETS.len(){return;}
    if id==0 {
        apply(ctx,app,0,None);
        return;
    }
    let scope=(app.account.id,app.auth_generation);
    if let Some(request)=app.emoji_sets.request(id,mode,scope){
        if mode==Mode::Download{app.send(Command::DownloadEmojiSet(request));}
        else{cached(request);}
        ctx.request_repaint();
    }else{app.emoji_sets.failed=Some(id);}
}

fn apply(ctx:&egui::Context,app:&mut RAyugramApp,id:u8,cells:Option<std::sync::Arc<emoji_sets::Cells>>){
    let state=&mut app.emoji_sets;
    state.pending=None;
    state.failed=None;
    state.ready[id as usize]=true;
    state.active=id;
    super::sprites::switch(ctx,cells);
    if app.settings.emoji_set!=id{
        app.settings.emoji_set=id;
        app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
    }
}
pub(crate) fn poll(ctx:&egui::Context,app:&mut RAyugramApp){
    let Some(task)=app.emoji_sets.pending.as_mut() else{return};
    if task.mode!=Mode::Restore && task.scope!=(app.account.id,app.auth_generation){
        app.emoji_sets.pending=None;
        return
    }
    let id=task.id;
    loop{
        match task.updates.try_recv(){
            Ok(Progress::Bytes(n))=>task.bytes=n,
            Ok(Progress::Ready(cells))=>{apply(ctx,app,id,Some(cells));return;}
            Err(TryRecvError::Disconnected)=>{
                let mode=task.mode;
                app.emoji_sets.pending=None;
                app.emoji_sets.ready[id as usize]=false;
                match mode{
                    Mode::Cache=>choose(ctx,app,id,Mode::Download),
                    Mode::Download=>app.emoji_sets.failed=Some(id),
                    // Restoration never needs a Telegram session, and must not
                    // start a download automatically if the cache was removed.
                    Mode::Restore=>apply(ctx,app,0,None),
                }
                return;
            }
            Err(TryRecvError::Empty)=>{ctx.request_repaint_after(Duration::from_millis(65));return;}
        }
    }
}
fn mb(n:usize)->String{
    let tenths=n*10/(1024*1024);
    format!("{}.{}",tenths/10,tenths%10)
}
fn description(state:&State,index:usize)->String{
    let size=SETS[index].size;
    if index==state.active as usize {return tr("lng_emoji_set_active","Текущий набор").into();}
    if state.failed==Some(index as u8){return tr("lng_attach_failed","Ошибка").into();}
    if let Some(task)=state.pending.as_ref().filter(|t|t.id as usize==index&&t.mode==Mode::Download){
        let progress=tr("lng_save_downloaded","{ready} / {total} {mb}").replace("{ready}",&mb(task.bytes)).replace("{total}",&mb(size)).replace("{mb}","MB");
        let percent=(task.bytes.min(size)*100+size/2)/size.max(1);
        return tr("lng_emoji_set_loading","{percent}, {progress}").replace("{percent}",&format!("{percent}%")).replace("{progress}",&progress);
    }
    if state.ready[index]{return tr("lng_emoji_set_ready","Загружен").into();}
    tr("lng_emoji_set_download","Загрузить {size}").replace("{size}",&format!("{} MB",mb(size)))
}

fn preview(ui:&Ui,r:Rect,index:usize){
    let id=Id::unique(("emoji-set-preview",index));
    let texture=ui.data(|d|d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(||{
        let image=image::load_from_memory_with_format(PREVIEWS[index],image::ImageFormat::WebP).expect("embedded emoji set preview").into_rgba8();
        let texture=ui.ctx().load_texture("emoji-set-preview",ColorImage::from_rgba_unmultiplied(
            [image.width()as usize,image.height()as usize],image.as_raw()),egui::TextureOptions::LINEAR);
        ui.data_mut(|d|d.insert_temp(id,texture.clone()));
        texture
    });
    for (i,(x,y)) in [(0.,0.),(26.,0.),(0.,26.),(26.,26.)].into_iter().enumerate(){
        ui.painter().image(texture.id(),
            Rect::from_min_size(r.min+vec2(22.+x,9.+y),vec2(22.,22.)),
            Rect::from_min_size(pos2(i as f32*0.25,0.),vec2(0.25,1.)),Color32::WHITE);
    }
}
fn list(ui:&mut Ui,state:&State)->Option<u8>{
    let mut selected=None;
    for (i,set) in SETS.iter().enumerate(){
        let id=i as u8;
        let active=state.active==id;
        let pending=state.pending.as_ref().filter(|t|t.id==id);
        let usable=!active && pending.is_none() && state.failed!=Some(id);
        let (rect,response)=ui.allocate_exact_size(vec2(ui.available_width(),66.),if usable{Sense::click()}else{Sense::hover()});
        response.widget_info(||egui::WidgetInfo::selected(egui::Role::RadioButton,usable,active,set.name));
        let hovered=usable&&(response.hovered()||response.is_pointer_button_down_on());
        if usable && response.clone().on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){selected=Some(id);}
        if !ui.is_rect_visible(rect){continue;}
        if hovered{ui.painter().rect_filled(rect,0.,color("windowBgOver"));}
        preview(ui,rect,i);
        let p=ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let x=rect.left()+89.;
        p.text(pos2(x,rect.top()+22.),Align2::LEFT_CENTER,set.name,semibold(14.),color("windowBoldFg"));
        let status=color(if active{"contactsStatusFgOnline"}else if hovered{"contactsStatusFgOver"}else{"contactsStatusFg"});
        p.text(pos2(x,rect.top()+44.),Align2::LEFT_CENTER,description(state,i),FontId::proportional(14.),status);
        let center=rect.right_center()-vec2(34.,1.);
        let duration=crate::ui::power::interface_duration(ui.ctx(),0.15);
        let progress=ui.ctx().animate_bool_with_time(response.id.with("active"),active,duration);
        let ring=color(if active||pending.is_some(){"windowBgActive"}else{"windowSubTextFg"});
        if let Some(task)=pending && task.mode==Mode::Download{
            let ratio=(task.bytes as f32/set.size as f32).clamp(0.06,1.);
            let start=if duration>0.{ui.ctx().request_repaint_after(Duration::from_millis(30));ui.input(|i|i.time as f32)*4.}else{-std::f32::consts::FRAC_PI_2};
            let points=(0..=48).map(|j|center+egui::Vec2::angled(start+std::f32::consts::TAU*ratio*j as f32/48.)*10.).collect();
            p.add(egui::Shape::line(points,Stroke::new(2.,ring)));
        }else{
            p.circle_stroke(center,10.,Stroke::new(2.,ring));
            if progress>0.{p.circle_filled(center,6.*progress,color("windowBgActive"));}
        }
    }
    selected
}
pub(crate) fn title()->&'static str{tr("lng_emoji_manage_sets","Выбрать набор эмодзи")}

pub(crate) fn show(ui:&Ui,app:&mut RAyugramApp,open:bool){
    if open{app.emoji_sets.refresh();app.emoji_sets.open=true;}
    if !app.emoji_sets.open{return;}
    let mut selection=None;
    let close=layer::small(ui,Id::unique("emoji-set-manager"),title(),264.,tr("lng_close","Закрыть"),|u|{
        selection=list(u,&app.emoji_sets);
    });
    if close{app.emoji_sets.open=false;}
    if let Some(id)=selection{
        let mode=if app.emoji_sets.ready[id as usize]{Mode::Cache}else{Mode::Download};
        choose(ui.ctx(),app,id,mode);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn setup_order_size_and_real_selection(){
        let ctx=egui::Context::default();
        let mut app=RAyugramApp::isolated(&ctx);
        assert_eq!(SETS.map(|s|s.name),["Mac","Android","Twemoji","JoyPixels"]);
        assert_eq!(SETS.map(|s|mb(s.size)),["0.0","8.0","5.4","7.0"]);
        app.emoji_sets.directory=Some(PathBuf::from("unread"));
        let before=app.settings.emoji_set;
        let req=app.emoji_sets.request(2,Mode::Download,(app.account.id,app.auth_generation)).unwrap();
        req.updates.send(Progress::Bytes(SETS[2].size/2)).unwrap();
        poll(&ctx,&mut app);
        assert!(description(&app.emoji_sets,2).contains("50%"));
        app.auth_generation+=1;
        poll(&ctx,&mut app);
        assert!(req.updates.send(Progress::Bytes(SETS[2].size)).is_err());
        assert_eq!(app.settings.emoji_set,before);
        assert_eq!(app.emoji_sets.active,0);
    }
    #[test]
    fn click_selects_available_set_but_not_active_or_right_button(){
        let ctx=egui::Context::default();
        let state=State::default();
        let frame=|y:f32,click:Option<bool>,button:egui::PointerButton|{
            let pos=pos2(126.,y);
            let mut events=vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed)=click{events.push(egui::Event::PointerButton{pos,pressed,button,modifiers:egui::Modifiers::NONE});}
            let mut result=None;
            let mut out=ctx.run_ui(egui::RawInput{events,..Default::default()},|ui|{
                ui.spacing_mut().item_spacing=egui::Vec2::ZERO;
                ui.set_width(320.);
                result=list(ui,&state);
            });
            out.textures_delta.clear();
            result
        };
        for (y,button,expected) in [(30.,egui::PointerButton::Primary,None),(105.,egui::PointerButton::Secondary,None),(105.,egui::PointerButton::Primary,Some(1)),(231.,egui::PointerButton::Primary,Some(3))]{
            frame(y,None,button);
            frame(y,Some(true),button);
            assert_eq!(frame(y,Some(false),button),expected);
        }
    }
}
