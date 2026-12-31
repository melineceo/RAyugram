use crate::{
    app::RAyugramApp,
    telegram::{Command,settings_privacy::{Audience,Exception,photo::{Request,Reply}}},
    ui::{appearance,avatar_crop::Crop,calls::join,theme::color,paint_icon},
};
use eframe::egui::{self,Align2,FontId,Vec2,Rect,Sense,vec2};
use std::{sync::Arc,time::Duration};
use tokio::sync::oneshot;
use super::editor::Draft;

enum Change {
    Upload(Arc<[u8]>),
    Clear,
}

#[derive(Default)]
pub(super) struct PublicPhoto{
    original:Option<i64>,
    preview:Option<egui::TextureHandle>,
    change:Option<Change>,
    loaded:bool,
    pub saving:bool,
    pending:Option<oneshot::Receiver<Reply>>,
    reading:Option<oneshot::Receiver<Result<image::RgbaImage,String>>>,
    crop:Option<Crop>,
    error:Option<String>,
}

pub(super) fn visible(draft:&Draft)->bool{
    draft.audience!=Audience::Everyone || draft.exceptions.values().any(|side|*side==Exception::Never)
}

impl PublicPhoto{
    fn request(&mut self,app:&RAyugramApp,request:Request){
        let (reply,receiver)=oneshot::channel();
        self.pending=Some(receiver);
        self.error=None;
        app.send(Command::PrivacyPhoto{account:app.account.id,generation:app.auth_generation,request,reply});
    }
    pub fn ready(&self)->bool{
        self.reading.is_none() && self.crop.is_none() && !self.saving
    }
    pub fn changed(&self)->bool{self.change.is_some()}
    pub fn cancel_crop(&mut self)->bool {
        self.crop.take().is_some()||self.reading.take().is_some()
    }
    pub fn save(&mut self,app:&RAyugramApp){
        let jpeg=match &self.change {
            Some(Change::Upload(bytes))=>Some(bytes.clone()),
            Some(Change::Clear)=>None,
            None=>return,
        };
        self.saving=true;
        self.request(app,Request::Save{expected:self.original,jpeg});
    }
    pub fn poll(&mut self,app:&RAyugramApp,shown:bool)->Option<bool>{
        use oneshot::error::TryRecvError;
        let ctx=&app.context;
        if let Some(rx)=self.pending.as_mut(){
            let result=match rx.try_recv(){
                Ok(reply)=>Some(reply),
                Err(TryRecvError::Closed)=>Some(Err("Нет соединения с Telegram.".into())),
                Err(TryRecvError::Empty)=>None,
            };
            if let Some(result)=result{
                self.pending=None;
                let saving=std::mem::take(&mut self.saving);
                match result{
                    Ok(_) if saving=>return Some(true),
                    Ok(photo)=>{
                        self.loaded=true;
                        if let Some((id,thumb))=photo{
                            self.original=Some(id);
                            self.preview=thumb.and_then(|image|crate::ui::avatar_texture(ctx,image,id,app.ayu.avatar_corners));
                        }
                    }
                    Err(e)=>{
                        self.error=Some(e);
                        if saving{return Some(false);}
                    }
                }
            }
        }
        if !self.loaded && shown && self.error.is_none() && self.pending.is_none(){
            self.request(app,Request::Load);
        }
        if let Some(rx)=&mut self.reading{
            match rx.try_recv(){
                Ok(Ok(img))=>{self.reading=None;self.crop=Some(Crop::new(ctx,img));}
                Ok(Err(e))=>{self.reading=None;self.error=Some(e);}
                Err(TryRecvError::Closed)=>{self.reading=None;self.error=Some("Не удалось открыть изображение.".into());}
                Err(TryRecvError::Empty)=>(),
            }
        }
        if self.pending.is_some()||self.reading.is_some(){ctx.request_repaint_after(Duration::from_millis(45));}
        None
    }
    pub fn show_crop(&mut self,root:&egui::Ui,app:&RAyugramApp)->bool{
        let Some(crop)=self.crop.as_mut()else{return false};
        let mut action=None;
        let dialog=join::dialog(root,"public-profile-crop").show(root.ctx(),|ui|{
            ui.set_width((root.max_rect().width()-20.).clamp(144.,480.));
            action=crop.show(ui,root.max_rect().height()-24.,true);
        });
        if dialog.should_close(){self.crop=None;}
        else if let Some(edit)=action{
            self.crop=None;
            if let Ok(image)=edit{
                let mut bytes=Vec::new();
                let image=image::DynamicImage::ImageRgba8(image);
                if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes,90).encode_image(&image.to_rgb8()).is_err(){
                    self.error=Some("Не удалось сохранить фотографию.".into());
                }else{
                    self.error=None;
                    self.preview=crate::ui::avatar_texture(root.ctx(),image.thumbnail(144,144).into_rgba8(),app.account.id,app.ayu.avatar_corners);
                    self.change=Some(Change::Upload(bytes.into()));
                }
            }
        }
        true
    }
    fn choose(&mut self,ctx:&egui::Context){
        let Some(path)=rfd::FileDialog::new().set_title("Выберите изображение")
            .add_filter("Изображения",&["jpg","jpeg","png","webp","gif","bmp"]).pick_file()else{return};
        self.error=None;
        let (tx,rx)=oneshot::channel();
        self.reading=Some(rx);
        let ctx=ctx.clone();
        std::thread::spawn(move||{
            let result=crate::telegram::settings_profile::read_photo(&path).map(|image|{
                if image.width().max(image.height())>2560 {image.thumbnail(2560,2560).into_rgba8()}
                else{image.into_rgba8()}
            });
            let _=tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn rows(&mut self,ui:&mut egui::Ui,app:&RAyugramApp){
        ui.add_space(6.);
        let has_photo=match self.change{Some(Change::Upload(_))=>true,Some(Change::Clear)=>false,None=>self.original.is_some()};
        let icon=appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/menu/photo_set@2x.png"));
        let ready=self.loaded && self.ready() && !app.ayu.streamer_mode;
        for clear in [false,true]{
            if clear&&!has_photo{break;}
            let (r,hit)=ui.allocate_exact_size(vec2(ui.available_width(),40.),if ready{Sense::click()}else{Sense::hover()});
            let label=if clear{"Удалить публичное фото"}else if has_photo{"Изменить публичное фото"}else{"Добавить публичное фото"};
            let fg=color(if !ready{"windowSubTextFg"}else if clear{"attentionButtonFg"}else{"lightButtonFg"});
            if ready&&hit.hovered(){ui.painter().rect_filled(r,0.,color("windowBgOver"));}
            let center=r.left_center()+vec2(32.,0.);
            if clear{
                if let Some(texture)=&self.preview{
                    paint_icon(ui.painter(),texture,Rect::from_center_size(center,Vec2::splat(20.)),egui::Color32::WHITE);
                }
            }else{paint_icon(ui.painter(),&icon,Rect::from_center_size(center,Vec2::splat(24.)),fg);}
            ui.painter().text(r.left_center()+vec2(60.,0.),Align2::LEFT_CENTER,label,FontId::proportional(14.),fg);
            if ready&&hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
                if clear{self.change=self.original.map(|_|Change::Clear);self.error=None;}
                else{self.choose(ui.ctx());}
            }
        }
        if let Some(error)=&self.error{
            appearance::divider_text(ui,error);
            if !self.loaded&&appearance::no_icon_settings_row(ui,"Повторить",None,true).clicked(){self.error=None;}
        }
        ui.add_space(6.);
        appearance::divider_text(ui,"Вы можете загрузить публичную фотографию для тех пользователей, от которых скрыли настоящую фотографию в своём профиле.");
    }
}
