//! boxes/send_gif_with_caption_box.cpp. A saved animation may be sent
//! immediately with a caption while the bytes needed for editing are loading.
use super::*;
use crate::{
    media::DecodedMedia,
    telegram::{stickers::{Item as Document,video::edit::Edit},settings_security::labels::tr},
    ui::{assets,channel_settings::{footer_response,modal_footer_button},chats,paint_icon,video_timeline},
};
use std::sync::Arc;
use tokio::sync::oneshot;

pub(in crate::ui) mod editor;
struct Original{bytes:Arc<Vec<u8>>,media:DecodedMedia}
type Loading=oneshot::Receiver<Option<(Vec<u8>,DecodedMedia)>>;

pub(super) struct Saved{
    document:Document,
    loading:Option<Loading>,
    original:Option<Original>,
    applied:Option<Edit>,
    editor:Option<editor::Editor>,
    frame:Option<(usize,bool,egui::TextureHandle)>,
    started:Instant,
}
pub(in crate::ui) fn open(app:&mut App,to:Target,document:Document){
    if target(app,to.chat)!=Some(to)||app.attachments.active(){return;}
    if restrictions(app,to.chat).gifs{app.global_error=Some("Отправка GIF запрещена".into());return;}
    let mut form=Form::new(app,to,vec![Item::saved_gif(document.clone())],Some(true));
    let (reply,rx)=oneshot::channel();
    app.send(Command::PrepareGif{item:document.clone(),reply});
    form.saved=Some(Box::new(Saved{document,loading:Some(rx),original:None,applied:None,
        editor:None,frame:None,started:Instant::now()}));
    app.attachments.form=Some(Box::new(form));
    app.context.request_repaint();
}

impl Saved{
    fn poll(&mut self,f:&mut Form){
        let Some(rx)=&mut self.loading else{return;};
        match rx.try_recv(){
            Err(oneshot::error::TryRecvError::Empty)=>return,
            Ok(Some((bytes,media))) if !media.frames.is_empty() && !media.duration.is_zero()=>{
                let item=&mut f.items[0];
                (item.width,item.height)=(media.width,media.height);
                self.original=Some(Original{bytes:Arc::new(bytes),media});
            }
            _=>{}
        }
        self.loading=None;
    }
    fn apply(&mut self,f:&mut Form,edit:Edit){
        let Some(source)=&self.original else{return};
        let media=&source.media;
        let mut item=Item::saved_gif(self.document.clone());
        self.applied=(edit!=Edit::new(media.duration.as_millis()as u64)).then_some(edit);
        if self.applied.is_some(){
            let preview=edit.render(&media.frames[video_timeline::index(media,edit.cover)]);
            let image=egui::ColorImage::from_rgba_unmultiplied(
                [preview.width()as usize,preview.height()as usize],preview.as_raw());
            item=Item::edited_gif(source.bytes.clone(),edit,edit.dimensions(media.width,media.height),Arc::new(image));
        }
        item.spoiler=f.items[0].spoiler;
        f.items[0]=item;
        self.frame=None;
        self.started=Instant::now();
    }
    fn begin(&mut self){
        if let Some(source)=&self.original{
            self.editor=Some(editor::Editor::new(&source.media,self.applied));
        }
    }
    fn paint(&mut self,ui:&egui::Ui,app:&mut App,r:Rect,spoiler:bool){
        if let Some(source)=&self.original{
            let media=&source.media;
            let at=if let Some(edit)=self.applied{edit.cover}
                else if spoiler{0}else{
                    ui.ctx().request_repaint_after(Duration::from_millis(40));
                    (self.started.elapsed().as_millis()%media.duration.as_millis().max(1))as u64
                };
            let i=video_timeline::index(media,at);
            if self.frame.as_ref().is_none_or(|(last,hidden,_)|(*last,*hidden)!=(i,spoiler)){
                let frame=&media.frames[i];
                let mut img=self.applied.map_or_else(||frame.clone(),|edit|edit.render(frame));
                if spoiler{
                    img=image::imageops::blur(&image::imageops::thumbnail(&img,32,32),3.);
                }
                self.frame=Some((i,spoiler,assets::load_image(ui.ctx(),"saved-gif-preview",img)));
            }
            if let Some((_,_,tex))=&self.frame{paint_icon(ui.painter(),tex,r,Color32::WHITE);}
        }else if !spoiler{
            app.emoji_panel.media.paint_preview(ui,&self.document,r,true,Color32::WHITE);
        }
        if spoiler{preview::particles(ui,r);}
    }
    fn menu(&mut self,ui:&mut egui::Ui,item:&mut Item){
        let edit=tr("lng_context_edit_gif","Изменить GIF");
        let hide=tr("lng_context_spoiler_effect","Скрыть под спойлер");
        ui.set_width(view::menu_width(ui,229.,&[(self.original.is_some(),edit,17.),(true,hide,42.)]));
        ui.spacing_mut().item_spacing.y=0.;
        if self.original.is_some()&&chats::menu_row(ui,Some(&mask!(ui,"mediaview/draw")),edit,color("windowFg")).clicked(){
            self.begin();ui.close();
        }
        if view::toggle(ui,mask!(ui,"menu/spoiler_on"),hide,item.spoiler){item.spoiler=!item.spoiler;}
    }
    fn picture(&mut self,ui:&mut egui::Ui,app:&mut App,f:&mut Form,r:Rect){
        let item=&mut f.items[0];
        self.paint(ui,app,r,item.spoiler);
        let hit=ui.interact(r,ui.scope_id().with("saved-gif"),Sense::click());
        if self.original.is_some(){
            if hit.hovered(){ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
            if hit.clicked(){self.begin();}
        }
        let controls=Rect::from_center_size(r.right_top()+vec2(-20.,18.),Vec2::splat(26.));
        let dots=ui.interact(controls,ui.scope_id().with("gif-more"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().circle_filled(controls.center(),13.,color("videoPlayIconBg"));
        paint_icon(ui.painter(),&svg!(ui,"send_media/send_media_more"),Rect::from_center_size(controls.center(),Vec2::splat(24.)),Color32::WHITE);
        egui::Popup::menu(&dots).align(egui::RectAlign::BOTTOM_END).at_position(dots.interact_pointer_pos().unwrap_or(controls.center()))
            .gap(0.).frame(chats::popup_frame()).show(|ui|self.menu(ui,item));
        egui::Popup::context_menu(&hit).frame(chats::popup_frame()).show(|ui|self.menu(ui,item));
    }
    pub(super) fn show(&mut self,root:&egui::Ui,app:&mut App,f:&mut Form)->Action{
        self.poll(f);
        if let (Some(ed),Some(source))=(&mut self.editor,&self.original){
            if let Some(accepted)=ed.show(root,&source.media){
                let changes=ed.edit;
                self.editor=None;
                if accepted{self.apply(f,changes);}
                f.focus=true;
                root.ctx().request_repaint();
            }
            return Action::None;
        }
        let popup=egui::Popup::is_any_open(root.ctx());
        let mut action=Action::None;
        let item=&f.items[0];
        let body=crate::ui::window::body_rect(root);
        let w=320f32.min((body.width()-20.).max(128.));
        let inner=w-48.;
        let h=if item.width>0&&item.height>0{(inner*item.height as f32/item.width as f32).round().max(1.)}else{inner};
        let cap=view::measured_caption_height(root,&f.caption,inner-37.);
        let fixed=48.+cap+7.+54.;
        let visible=h.min((body.height()-fixed-20.).max(24.));
        let modal=join::dialog(root,"send-saved-gif").show(root.ctx(),|ui|{
            let (r,_)=ui.allocate_exact_size(vec2(w,visible+fixed),Sense::hover());
            join::heading(ui,r,tr("lng_send_gif_with_caption","Отправить GIF с подписью"));
            let area=Rect::from_min_size(r.min+vec2(0.,48.),vec2(w,visible));
            let mut content=ui.new_child(egui::UiBuilder::new().max_rect(area));
            content.shrink_clip_rect(area);
            let scroll=crate::ui::scroll::vertical(&content,"gif-attachment",false).max_height(visible)
                .show(&mut content,|ui|{
                    let (pic,_)=ui.allocate_exact_size(vec2(w,h),Sense::hover());
                    self.picture(ui,app,f,pic.shrink2(vec2(24.,0.)));
                });
            crate::ui::scroll::overlay(&content,&scroll,crate::ui::scroll::Kind::Dialogs);
            let field=Rect::from_min_size(area.left_bottom()+vec2(29.,7.),vec2(inner-5.,cap));
            if view::caption(ui,app,field,&mut f.caption,&mut f.focus,true,Some((f.target.chat,&mut f.emoji)))&&!popup{
                action=Action::Submit(Options::default(),false);
            }
            f.emoji.update(&f.caption);
            let footer=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
            let (send,left)=footer_response(ui,footer,r.right()-10.,if f.target.queue{"Запланировать"}else{tr("lng_send_button","Отправить")},true,false);
            if send.clicked(){action=Action::Submit(Options::default(),false);}
            egui::Popup::context_menu(&send).frame(chats::popup_frame()).show(|ui|{
                ui.set_width(schedule::standalone_width(ui,app,&[f.target.chat]));
                ui.spacing_mut().item_spacing.y=0.;
                match schedule::actions(ui,app,&[f.target.chat]){
                    schedule::Entry::When=>action=Action::Schedule,
                    schedule::Entry::Send(o)=>action=Action::Submit(o,false),
                    schedule::Entry::None=>{}
                }
            });
            if modal_footer_button(ui,footer,left-6.,tr("lng_cancel","Отмена"),true).0{action=Action::Cancel;}
            if let Some((msg,time))=&f.error && time.elapsed()<Duration::from_secs(4){
                let text=ui.painter().layout(msg.clone(),FontId::proportional(13.),Color32::WHITE,inner-32.);
                ui.painter().rect_filled(Rect::from_center_size(r.center(),text.size()+vec2(32.,20.)),6.,Color32::from_black_alpha(205));
                ui.painter().galley(r.center()-text.size()/2.,text,Color32::WHITE);
                ui.ctx().request_repaint_after(Duration::from_secs(4).saturating_sub(time.elapsed()));
            }
        });
        if !popup&&!egui::Popup::is_any_open(root.ctx())&&modal.should_close(){return Action::Cancel;}
        action
    }
}
