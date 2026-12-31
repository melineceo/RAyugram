//! Settings / Advanced / Device storage. Sizes and mutations are serialized
//! off the UI thread. Clicking Back tears down this page's receiver without
//! redirecting a pending operation to a different account.
use crate::{
    app::RAyugramApp as App,
    storage::cache::{ALL, CATEGORIES, GB, Limits, MB, Selection, Snapshot, Store},
    telegram::settings_security::labels::tr,
    ui::{appearance,calls::join,theme::{color,semibold},SettingsPage},
};
use eframe::egui::{self,Align2,Color32,FontId,Pos2,Rect,Sense,Vec2,pos2,vec2};
use std::{path::Path,sync::mpsc,time::{Duration,Instant}};

macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
            "/.upstream/AyuGramDesktop/Telegram/Resources/icons/",$name,".png")).as_slice()
    };
}

mod chart;
pub(in crate::ui) mod downloads;
mod path;
mod rows;

#[derive(Default)]
pub(crate) struct State {
    path: Option<path::Draft>,
    device:Option<Device>,
    pub(in crate::ui) downloads:downloads::Panel,
    pub(in crate::ui) history_files:Option<Box<downloads::Panel>>,
}
impl State{
    pub(crate) fn close(&mut self){*self=Self::default();}
}

pub(super) fn advanced(ui:&mut egui::Ui, app:&mut App){
    path::row(ui,app);
    if appearance::source_settings_row(ui,icon!("menu/storage"),
        tr("lng_settings_manage_local_storage","Управление памятью устройства"),None,app.session_path().is_some()).clicked(){
        app.open_settings(SettingsPage::Storage);
    }
    if appearance::source_settings_row(ui,icon!("menu/download"),
        tr("lng_downloads_section","Загрузки"),None,app.downloads.is_some()&&!app.ayu.streamer_mode).clicked(){
        app.open_settings(SettingsPage::Downloads);
    }
    if appearance::toggle_row(ui,tr("lng_download_path_ask","Спрашивать путь для сохранения файла"),&mut app.settings.downloads.ask,true){
        app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
    }
}

#[derive(Clone,Copy,Debug,PartialEq)]
enum Operation{Read,Change(Limits),Clear(Selection)}
struct Device{
    tx:mpsc::Sender<Operation>,
    rx:mpsc::Receiver<(Operation,std::io::Result<Snapshot>)>,
    data:Option<Snapshot>,
    limits:Limits,
    sent:Limits,
    pending:usize,
    selection:Selection,
    chart:chart::View,
    shake:Option<(usize,Instant)>,
    clearing:Option<Clearing>,
    toast:Option<(String,Instant)>,
    error:Option<String>,
}

struct Clearing{
    requested:Instant,
    started:Option<Instant>,
    result:Option<std::io::Result<Snapshot>>,
    base:u64,
}

impl Device{
    fn open(ctx:&egui::Context,session:&Path)->Self{
        let store=Store::new(session);
        let ctx=ctx.clone();
        let (tx,jobs)=mpsc::channel();
        let (done,rx)=mpsc::channel();
        std::thread::spawn(move||{
            let mut version=None;
            loop {
                let op=match jobs.recv_timeout(Duration::from_millis(900)){
                    Ok(op)=>op,
                    Err(mpsc::RecvTimeoutError::Timeout) if version!=Some(store.version())=>Operation::Read,
                    Err(mpsc::RecvTimeoutError::Timeout)=>continue,
                    Err(mpsc::RecvTimeoutError::Disconnected)=>break
                };
                version=Some(store.version());
                let result=match op{
                    Operation::Read if version==Some(0)=>store.inspect(),
                    Operation::Read=>store.stats(),
                    Operation::Change(limits)=>store.change(limits),
                    Operation::Clear(selected)=>store.clear(selected)
                };
                // Queued slider changes must finish even after the view closes.
                if done.send((op,result)).is_ok(){ctx.request_repaint();}
            }
        });
        let _=tx.send(Operation::Read);
        Self{tx,rx,data:None,limits:Limits::default(),sent:Limits::default(),pending:0,selection:ALL,chart:Default::default(),shake:None,clearing:None,toast:None,error:None}
    }

    fn request(&mut self,op:Operation){
        if self.tx.send(op).is_err(){
            self.error=Some(std::io::Error::from(std::io::ErrorKind::BrokenPipe).to_string());
            self.clearing=None;
        }else if let Operation::Change(limits)=op{
            self.pending+=1;
            self.sent=limits;
        }
    }
    fn update(&mut self,ctx:&egui::Context){
        for (op,result) in self.rx.try_iter(){
            if let Operation::Clear(_)=op && let Some(progress)=self.clearing.as_mut(){
                progress.result=Some(result);
                continue;
            }
            if matches!(op,Operation::Change(_)){self.pending=self.pending.saturating_sub(1);}
            match result{
                Ok(data)=>{
                    if self.data.is_none() || (self.pending==0 && self.limits==self.sent) {
                        self.limits=data.limits;
                        self.sent=data.limits;
                    }
                    if let Some(progress)=self.clearing.as_mut() && matches!(progress.result,Some(Ok(_))){
                        progress.result=Some(Ok(data));
                    }else{
                        self.data=Some(data);
                    }
                }
                Err(e)=>{
                    self.error=Some(e.to_string());
                    if self.pending==0 && let Some(data)=&self.data{self.limits=data.limits;self.sent=data.limits;}
                }
            }
        }
        if let Some(progress)=self.clearing.as_mut(){
            if progress.started.is_none(){
                if progress.requested.elapsed()>=Duration::from_millis(if crate::ui::power::effective(ctx).interface{150}else{0}){
                    progress.started=Some(Instant::now());
                    self.request(Operation::Clear(self.selection));
                }
            }else if progress.started.is_some_and(|s|s.elapsed()>=Duration::from_millis(1200)) && let Some(result)=progress.result.take(){
                match result{
                    Ok(data)=>{
                        let freed=progress.base.saturating_sub(data.total());
                        if freed>0{
                            let message=tr("lng_local_storage_cleared","На устройстве освобождено {size}!").replace("{size}",&size(freed));
                            self.toast=Some((message,Instant::now()));
                        }
                        self.data=Some(data);
                        self.selection=ALL;
                    }
                    Err(e)=>{self.error=Some(e.to_string());self.request(Operation::Read);}
                }
                self.clearing=None;
            }
        }
        if self.clearing.is_some(){ctx.request_repaint_after(Duration::from_millis(32));}
        if let Some(data)=&self.data {
            for (i,item) in data.usage.iter().enumerate(){if item.bytes==0{self.selection[i]=true;}}
            if data.total()>0 && data.sizes(self.selection).iter().all(|v|*v==0){self.selection=ALL;}
        }
    }
}

pub(super) fn show(ui:&mut egui::Ui,app:&mut App){
    if app.storage_ui.device.is_none() && let Some(session)=app.session_path(){
        app.storage_ui.device=Some(Device::open(ui.ctx(),session));
    }
    let Some(device)=app.storage_ui.device.as_mut() else{return;};
    device.update(ui.ctx());
    let background=ui.painter().add(egui::Shape::Noop);
    let min=ui.cursor().min;
    let width=ui.available_width();
    if let Some(data)=device.data.clone(){
        device.chart.show(ui,&data,device.selection);
        rows::usage(ui,&data);
        if data.total()>0{
            if rows::categories(ui,device,&data) && device.clearing.is_none(){
                device.clearing=Some(Clearing{requested:Instant::now(),started:None,result:None,base:data.total()});
                ui.ctx().request_repaint();
            }
            rows::about(ui,tr("lng_local_storage_about","Все медиа останутся в облаке Telegram, при необходимости Вы сможете загрузить их снова."));
        }
        let dragging=rows::limits(ui,&mut device.limits);
        if !dragging && device.limits!=device.sent{device.request(Operation::Change(device.limits));}
        rows::about(ui,tr("lng_local_storage_max_size_about","Если размер кэша превысит этот лимит, самые старые из неиспользуемых медиа будут удалены из памяти устройства."));
        ui.add_space(12.);
    }else if device.error.is_none(){
        let (r,_)=ui.allocate_exact_size(vec2(width,200.),Sense::hover());
        egui::Spinner::new().size(32.).paint_at(ui,Rect::from_center_size(r.center(),Vec2::splat(32.)));
        ui.add_space(430.);
    }
    if let Some(message)=&device.error{
        rows::about(ui,message);
        if appearance::settings_row_response(ui,22.,"Повторить",None,true,true).clicked(){
            device.error=None;
            device.request(Operation::Read);
        }
    }
    let r=Rect::from_min_size(min,vec2(width,ui.cursor().min.y-min.y+6.));
    ui.painter().set(background,egui::Shape::rect_filled(r,0.,color("windowBgOver")));
}

pub(super) fn overlay(root:&egui::Ui,app:&mut App){
    if app.settings_page==SettingsPage::Downloads{
        downloads::overlay(root,app);
        return;
    }
    path::overlay(root,app);
    let Some(device)=app.storage_ui.device.as_mut()else{return;};
    if let Some(progress)=&device.clearing{
        let result=join::dialog(root,"device-storage-clearing").show(root.ctx(),|ui|{
            ui.set_width(300.);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let (r,_)=ui.allocate_exact_size(vec2(300.,284.),Sense::hover());
            let elapsed=progress.started.map_or(0.,|start|start.elapsed().as_secs_f64());
            super::dialog_quick::animation::paint_asset(ui.painter(),include_bytes!(
                "../../.upstream/AyuGramDesktop/Telegram/Resources/animations/cleaning_cache.tgs"),
                Rect::from_center_size(r.center_top()+vec2(0.,95.),Vec2::splat(150.)),elapsed%1.2,Some(1.2));
            ui.painter().text(r.center_top()+vec2(0.,203.),Align2::CENTER_CENTER,tr("lng_local_storage_clearing","Очистка…"),semibold(16.),color("boxTitleFg"));
            let mut job=egui::text::LayoutJob::simple(tr("lng_local_storage_clearing_about","Пожалуйста, не закрывайте окно, пока идёт очистка кэша.").to_owned(),FontId::proportional(13.),color("windowSubTextFg"),252.);
            job.halign=egui::Align::Center;
            ui.painter().galley(r.center_top()+vec2(0.,224.),ui.painter().layout_job(job),color("windowSubTextFg"));
        });
        if result.is_top_modal && root.ctx().input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)) && progress.started.is_none(){device.clearing=None;}
    }
    if let Some((message,since))=&device.toast{
        if since.elapsed()<Duration::from_millis(1500){
            root.ctx().request_repaint_after(Duration::from_millis(100));
            egui::Area::new(egui::Id::unique("cache-freed")).order(egui::Order::Tooltip).interactable(false)
                .anchor(Align2::CENTER_CENTER,Vec2::ZERO).show(root.ctx(),|ui|{
                egui::Frame::new().fill(color("toastBg")).corner_radius(8.).inner_margin(egui::Margin::symmetric(18,12))
                    .show(ui,|ui|{ui.label(egui::RichText::new(message).color(color("toastFg")).size(13.));});
            });
        }else{device.toast=None;}
    }
}

pub(super) fn size(bytes:u64)->String{
    if bytes<1024{return format!("{bytes} B");}
    let (factor,unit)=if bytes>=MB{(MB,"MB")}else{(1024,"KB")};
    let tenths=u128::from(bytes)*10/u128::from(factor);
    format!("{}.{} {unit}",tenths/10,tenths%10)
}

fn name(i:usize)->&'static str{
    match i{
        0=>tr("lng_local_storage_image_title","Изображения"),
        1=>tr("lng_local_storage_sticker_title","Стикеры"),
        2=>tr("lng_local_storage_voice_title","Голосовые сообщения"),
        3=>tr("lng_local_storage_round_title","Видеосообщения"),
        4=>tr("lng_local_storage_animation_title","GIF"),
        _=>tr("lng_local_storage_media_title","Другое")
    }
}
fn ink(i:usize)->Color32{
    match i{
        0=>color("statisticsChartLineLightblue"),1=>color("statisticsChartLineOrange"),
        2=>color("statisticsChartLineLightgreen"),3=>color("statisticsChartLinePurple"),
        4=>color("statisticsChartLineGreen"),_=>color("statisticsChartLineBlue")
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use egui::{Event,PointerButton};
    #[test]
    fn left_and_right_press_on_segments_category_clear_and_limit(){
        let ctx=egui::Context::default();
        let _app=App::isolated(&ctx);
        let session=std::env::temp_dir().join(format!("storage-view-test-{}",uuid::Uuid::new_v4())).join("session.sqlite3");
        let mut device=Device::open(&ctx,&session);
        let mut sample=Snapshot::default();
        sample.usage[0].bytes=2*MB;
        sample.usage[1].bytes=MB;
        sample.disk=Some((4*GB,2*GB));
        let mut clear=0;
        let mut time=0.;
        let mut frame=|view:&mut Device,position:Pos2,press:Option<(PointerButton,bool)>|{
            time+=if press.is_some(){1./60.}else{1.};
            let mut events=vec![Event::PointerMoved(position)];
            if let Some((button,pressed))=press{
                events.push(Event::PointerButton{button,pos:position,pressed,modifiers:Default::default()});
            }
            let mut output=ctx.run_ui(egui::RawInput{
                time:Some(time),events,screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(392.,880.))),..Default::default()
            },|ui|{
                ui.spacing_mut().item_spacing=Vec2::ZERO;
                view.chart.show(ui,&sample,view.selection);
                rows::usage(ui,&sample);
                if rows::categories(ui,view,&sample){clear+=1;}
                rows::limits(ui,&mut view.limits);
            });
            output.textures_delta.clear();
            output.shapes.iter().filter_map(|s|if let egui::Shape::Text(t)=&s.shape{Some(t.galley.job.text.clone())}else{None}).collect::<Vec<_>>()
        };
        let mut click=|view:&mut Device,x,y,button|{
            let where_=pos2(x,y);
            frame(view,where_,None);
            frame(view,where_,None);
            frame(view,where_,Some((button,true)));
            frame(view,where_,Some((button,false)))
        };
        let tooltip=click(&mut device,254.,135.,PointerButton::Secondary);
        assert!(tooltip.iter().any(|s|s.contains("67%")&&s.contains("2.0 MB")),"{tooltip:?}");
        let tooltip=click(&mut device,254.,135.,PointerButton::Primary);
        assert!(!tooltip.iter().any(|s|s.contains("67%")&&s.contains("2.0 MB")));
        click(&mut device,60.,269.,PointerButton::Secondary);
        assert_eq!(device.selection,ALL);
        click(&mut device,60.,269.,PointerButton::Primary);
        assert!(!device.selection[0]);
        click(&mut device,60.,313.,PointerButton::Primary);
        assert!(device.selection[1]);
        click(&mut device,47.,482.,PointerButton::Secondary);
        assert_eq!(device.limits,Limits::default());
        click(&mut device,47.,482.,PointerButton::Primary);
        assert_eq!(device.limits.total,0);
        assert_eq!(device.limits.media,0);
        click(&mut device,145.,360.,PointerButton::Secondary);
        click(&mut device,145.,360.,PointerButton::Primary);
        assert_eq!(clear,1);
        assert!(!session.parent().unwrap().exists());
    }
}
