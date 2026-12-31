//! menu/menu_emoji_status.cpp: status set from a context menu can be undone
//! for five seconds. Restore the absolute expiry, never restart the timer.
use super::*;
use crate::telegram::{emoji_status::Current,settings_security::labels::tr};
use std::time::Duration;

#[derive(Clone,Copy)]
pub(super) struct Undo{
    previous:Current,
    expected:Current,
    started:Option<Instant>,
}

impl Undo{
    pub(super) fn begin(previous:Current,choice:Option<Choice>)->Self{
        Self{previous,expected:choice.map(|c|(c,None)),started:None}
    }
    pub(super) fn update(self,current:Current,saved:bool)->Option<Self>{
        if self.expected!=current{return None;}
        Some(Self{started:if saved{Some(Instant::now())}else{self.started},..self})
    }
    fn restore(self,now:i64)->Current{
        self.previous.filter(|(_,until)|until.is_none_or(|t|i64::from(t)>now))
    }
}

pub(in crate::ui) fn show(root:&egui::Ui,app:&mut App){
    let Some(undo)=app.emoji_panel.status.undo else{return};
    let Some(start)=undo.started else{return};
    let elapsed=start.elapsed().as_secs_f32();
    let duration=5.;
    let fade_in=power::interface_duration(root.ctx(),0.2);
    let fade_out=power::interface_duration(root.ctx(),1.);
    if elapsed>=duration+fade_out||app.profile.as_ref().is_none_or(|p|p.emoji_status!=undo.expected){
        app.emoji_panel.status.undo=None;
        return;
    }
    let opacity=if elapsed<fade_in{elapsed/fade_in}else if elapsed>duration{1.-(elapsed-duration)/fade_out}else{1.};
    if opacity<1.{root.ctx().request_repaint();}
    else{root.ctx().request_repaint_after(Duration::from_secs_f32((duration-elapsed).max(0.)));}
    let message=if undo.expected.is_some(){tr("lng_emoji_status_set_done","Эмодзи-статус установлен. {link}")}
        else{tr("lng_emoji_status_remove_done","Эмодзи-статус убран. {link}")};
    let (before,after)=message.split_once("{link}").unwrap_or((message,""));
    let action=tr("lng_emoji_status_undo","Отменить");
    let mut clicked=false;
    egui::Area::new(Id::unique("emoji-status-undo")).order(egui::Order::Tooltip)
        .pivot(Align2::CENTER_CENTER).fixed_pos(crate::ui::window::body_rect(root).center()).movable(false)
        .show(root.ctx(),|ui|{
            ui.multiply_opacity(opacity);
            let fg=palette_color("toastFg");
            let font=FontId::proportional(13.);
            let mut job=egui::text::LayoutJob::default();
            job.wrap.max_width=442f32.min(ui.ctx().content_rect().width()-64.).max(1.);
            let prefix=if undo.expected.is_some(){22.}else{0.};
            job.append(before,prefix,egui::TextFormat::simple(font.clone(),fg));
            job.append(action,0.,egui::TextFormat::simple(font.clone(),palette_color("mediaviewTextLinkFg")));
            job.append(after,0.,egui::TextFormat::simple(font,fg));
            let text=ui.painter().layout_job(job);
            let (r,_)=ui.allocate_exact_size(text.size()+vec2(38.,25.),Sense::hover());
            ui.painter().rect_filled(r,8.,palette_color("toastBg"));
            let pos=r.min+vec2(19.,13.);
            if let Some((choice,_))=undo.expected{
                app.emoji_panel.media.paint_inline_preview(ui,choice.document,
                    Rect::from_min_size(pos,Vec2::splat(18.)),power::effective(ui.ctx()).emoji_panel,fg);
            }
            if let Some(p)=ui.input(|i|i.pointer.hover_pos()).filter(|p|r.contains(*p)){
                let hit=text.cursor_from_pos(p-pos).index.0;
                let start=before.chars().count();
                if (start..start+action.chars().count()).contains(&hit)&&elapsed<duration{
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    clicked=ui.interact(r,ui.scope_id().with("undo"),Sense::click()).clicked();
                }
            }
            ui.painter().galley(pos,text,fg);
        });
    if clicked && !app.emoji_panel.status.saving && app.worker.is_some() && app.account.id>0{
        let (choice,until)=undo.restore(chrono::Utc::now().timestamp())
            .map_or((None,None),|(choice,expiry)|(Some(choice),expiry));
        app.emoji_panel.status.undo=None;
        app.emoji_panel.status.saving=true;
        command(app,Action::Set{choice,until});
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn undo_does_not_extend_a_collectible_or_override_another_device(){
        let old=Some((Choice{document:4,collectible:Some(77)},Some(110)));
        let target=Choice::document(15);
        let pending=Undo::begin(old,Some(target));
        let current=Some((target,None));
        assert!(pending.update(current,false).unwrap().started.is_none());
        let action=pending.update(current,true).unwrap();
        assert!(action.started.is_some());
        assert_eq!(action.restore(109),old);
        assert_eq!(action.restore(110),None);
        assert!(action.update(None,false).is_none());
        assert!(action.update(Some((target,Some(500))),false).is_none());
        assert_eq!(Undo::begin(None,Some(target)).restore(0),None);
    }
}
