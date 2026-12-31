//! window/notifications_manager_default.cpp, Notification and HideAllButton.
use super::{Action,App,Content,delivery::Alert,overlay::{self,HEIGHT,WIDTH}};
use crate::{ui::{app_icons,appearance,assets,theme::{color,semibold},widgets},telegram::settings_security::labels::tr};
use eframe::egui::{self,vec2,Align2,FontId,Pos2,Rect,Sense,Stroke,Vec2};
use std::time::{Instant,Duration};

pub(super) struct Popup{
    pub alert:Alert,
    pub hovered:bool,
    visible:Option<Instant>,
    queued:Instant,
    hide:Option<Instant>,
    editor:Option<String>,
    focus:bool,
    lines:usize,
}
impl Popup{
    pub(super) fn new(alert:Alert)->Self{
        Self{alert,hovered:false,visible:None,queued:Instant::now(),hide:None,editor:None,focus:false,lines:1}
    }
    pub(super) fn retry(&mut self,text:String){self.editor=Some(text);}
    pub(super) fn editing(&self)->bool{self.editor.is_some()}
    pub(super) fn expired_in_queue(&self,now:Instant,grace:Duration)->bool{
        !self.editing() && self.visible.is_none() && now.saturating_duration_since(self.queued)>grace
    }
    pub(super) fn height(&self)->f32{
        if self.editing(){HEIGHT+37.+18.*(self.lines.clamp(1,3)-1) as f32}else{HEIGHT}
    }
    fn id(&self)->egui::ViewportId{egui::ViewportId::from_hash_of(("message-alert",self.alert.target))}
    pub(super) fn defer(&mut self,ctx:&egui::Context){
        if self.visible.take().is_some(){ctx.send_viewport_cmd_to(self.id(),egui::ViewportCommand::Visible(false));}
        self.hide=None;
    }

    pub(super) fn show(&mut self,app:&App,origin:Pos2,content:&Content,now:Instant,busy:bool,hovered:bool)->Option<Action>{
        let ctx=&app.context;
        let start=*self.visible.get_or_insert(now);
        if !content.reply{self.editor=None;}
        if self.editing()||hovered||self.hovered{
            self.hide=None;
        }else if !busy&&self.hide.is_none(){
            self.hide=Some(now+Duration::from_secs(3));
        }
        let fade=self.hide.map_or(0.,|at|now.saturating_duration_since(at).as_secs_f32()/4.);
        if fade>=1.{return Some(Action::Dismiss);}
        if ctx.embed_viewports(){return None;}
        let builder=overlay::builder(origin,self.height(),false).with_transparent(true).with_visible(true);
        let opacity=(now.saturating_duration_since(start).as_secs_f32()/0.15).min(1.-fade);
        if opacity<1.{ctx.request_repaint_after(Duration::from_millis(16));}
        ctx.show_viewport_immediate(self.id(),builder,|ui,_|{
            ui.set_opacity(opacity);
            self.paint(ui,app,content)
        })
    }

    pub(super) fn paint(&mut self,ui:&mut egui::Ui,app:&App,content:&Content)->Option<Action>{
        let area=Rect::from_min_size(ui.max_rect().min,vec2(WIDTH,HEIGHT));
        let bg=ui.interact(area,ui.scope_id().with("alert"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        self.hovered=ui.input(|i|i.pointer.hover_pos().is_some_and(|p|area.contains(p)));
        if overlay::card(ui,area,&content.title).clicked()||ui.input(|i|i.viewport().close_requested())
            ||ui.input(|i|i.key_pressed(egui::Key::Escape)||i.pointer.secondary_pressed()&&self.hovered){
            return Some(Action::Dismiss);
        }
        let photo=Rect::from_min_size(area.min+vec2(9.,9.),Vec2::splat(62.));
        if content.picture{widgets::avatar(ui,photo,app.avatar_for(self.alert.chat),&content.title,self.alert.chat);}
        else{app_icons::draw(ui,&app.ayu.app_icon,photo);}
        let mut job=egui::text::LayoutJob::default();
        if !content.subtitle.is_empty(){
            job.append(&content.subtitle,0.,egui::TextFormat::simple(FontId::proportional(13.),color("dialogsTextFgService")));
            job.append("\n",0.,egui::TextFormat::simple(FontId::proportional(13.),color("dialogsTextFg")));
        }
        job.append(&content.body,0.,egui::TextFormat::simple(FontId::proportional(13.),color(if content.mark{"dialogsTextFg"}else{"dialogsTextFgService"})));
        job.wrap.max_rows=if content.subtitle.is_empty(){2}else{3};
        job.wrap.max_width=225.;
        let lines=ui.painter().layout_job(job);
        ui.painter().galley(area.min+vec2(83.,26.),lines,color("dialogsTextFg"));
        let possible=!self.editing() && content.reply;
        let alpha=ui.ctx().animate_bool_with_time(ui.scope_id().with("actions"),possible&&self.hovered,0.2);
        if possible && alpha>0.{
            let rect=Rect::from_min_size(area.right_bottom()-vec2(102.,45.),vec2(93.,36.));
            let reply=ui.interact(rect,ui.scope_id().with("answer"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let over=reply.hovered();
            let bg=color("notificationBg");
            for i in 0..18{
                ui.painter().rect_filled(Rect::from_min_size(rect.left_top()-vec2((18-i) as f32,0.),vec2(1.,rect.height())),0.,bg.gamma_multiply(alpha*i as f32/18.));
            }
            ui.painter().rect_filled(rect,4.,color(if over{"lightButtonBgOver"}else{"notificationBg"}).gamma_multiply(alpha));
            ui.painter().text(rect.center(),Align2::CENTER_CENTER,tr("lng_notification_reply","Ответить"),semibold(14.),
                color(if over{"lightButtonFgOver"}else{"lightButtonFg"}).gamma_multiply(alpha));
            if reply.clicked(){
                self.editor=Some(String::new());
                self.focus=true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                ui.ctx().request_repaint();
                return None;
            }
        }
        if bg.clicked(){return Some(Action::Open);}
        let height=self.height();
        if let Some(draft)=self.editor.as_mut(){
            let origin=area.left_bottom();
            let bottom=Rect::from_min_size(origin,vec2(WIDTH,height-HEIGHT));
            ui.painter().rect_filled(bottom,0.,color("windowBg"));
            ui.painter().rect_stroke(bottom,0.,Stroke::new(1.,color("windowShadowFgFallback")),egui::StrokeKind::Inside);
            let submit=ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)||i.consume_key(egui::Modifiers::CTRL,egui::Key::Enter));
            let input=Rect::from_min_max(bottom.min+vec2(9.,8.),bottom.max-vec2(42.,6.));
            let field=egui::TextEdit::multiline(draft).desired_rows(1).char_limit(4096)
                .font(FontId::proportional(13.)).frame(egui::Frame::NONE).hint_text(tr("lng_message_ph","Сообщение..."));
            let output=ui.scope_builder(egui::UiBuilder::new().max_rect(input),|ui|{
                ui.set_clip_rect(input);
                field.show(ui)
            }).inner;
            if std::mem::take(&mut self.focus){output.response.request_focus();}
            self.lines=output.galley.rows.len();
            let send=Rect::from_min_size(bottom.right_top()+vec2(-37.,0.),Vec2::splat(36.));
            let button=ui.interact(send,ui.scope_id().with("submit"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let icon=appearance::source_texture(ui,include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/chat/input_send@2x.png"));
            assets::paint_icon(ui.painter(),&icon,send.shrink(6.),color(if button.hovered(){"historySendIconFgOver"}else{"historySendIconFg"}));
            if (button.clicked()||submit)&&!draft.trim().is_empty() && draft.encode_utf16().count()<=4096{
                return Some(Action::Reply(std::mem::take(draft)));
            }
        }
        None
    }
}

pub(super) fn hide_all(ctx:&egui::Context,origin:Pos2)->bool{
    if ctx.embed_viewports(){return false;}
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("alerts-hide"),overlay::builder(origin,36.,false),|ui,_|{
        let rect=ui.max_rect();
        let r=ui.interact(rect,ui.scope_id().with("hide"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect,0.,color(if r.hovered(){"lightButtonBgOver"}else{"lightButtonBg"}));
        ui.painter().rect_stroke(rect,0.,Stroke::new(1.,color("windowShadowFgFallback")),egui::StrokeKind::Inside);
        ui.painter().text(rect.center(),Align2::CENTER_CENTER,tr("lng_notification_hide_all","Скрыть все"),semibold(13.),color(if r.hovered(){"lightButtonFgOver"}else{"lightButtonFg"}));
        r.clicked()||r.secondary_clicked()
    })
}
