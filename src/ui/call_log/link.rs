//! Calls::Group::ShowConferenceCallLinkBox. The initial link is a server
//! object, not a clipboard shortcut to an unrelated group call.
use super::*;
use grammers_tl_types::types::GroupCall;

pub(super) struct Link {
    url:String, call:Box<GroupCall>, opened:Instant, copied:Option<Instant>,
}

impl Link {
    pub fn new(url:String,call:Box<GroupCall>)->Self{
        Self{url,call,opened:Instant::now(),copied:None}
    }

    pub fn show(&mut self,root:&egui::Ui,app:&mut RAyugramApp)->bool{
        if app.forwarding.selecting(){return false;}
        let mut close=false;
        let modal=join::dialog(root,"call-link").show(root.ctx(),|ui|{
            let (r,_)=ui.allocate_exact_size(vec2(364.,388.),Sense::hover());
            let x=r.center().x;
            let y=r.top();
            let center=pos2(x,y+64.);
            let fg=color("windowFg");
            ui.painter().circle_filled(center,32.,color("windowBgActive"));
            super::super::dialog_quick::animation::paint_asset(ui.painter(),
                include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/starref_link.tgs"),
                Rect::from_center_size(center,Vec2::splat(48.)),self.opened.elapsed().as_secs_f64(),None);
            ui.painter().text(pos2(x,y+116.),Align2::CENTER_CENTER,"Ссылка на звонок",semibold(16.),fg);
            ui.painter().text(pos2(x,y+157.),Align2::CENTER_CENTER,
                "Любой пользователь Telegram сможет\nприсоединиться к звонку по этой ссылке.",FontId::proportional(14.),fg);
            let preview=Rect::from_center_size(pos2(x,y+213.),vec2(316.,46.));
            let link=ui.interact(preview,ui.scope_id().with("copy-url"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(preview,8.,color(if link.hovered(){"windowBgOver"}else{"boxDividerBg"}));
            let (text,_)=elided_text(ui,self.url.trim_start_matches("https://"),FontId::proportional(14.),fg,294.);
            ui.painter().text(preview.center(),Align2::CENTER_CENTER,text,FontId::proportional(14.),fg);
            let mut copy=link.clicked();
            for (dx,label,tex,share) in [(-82.,"Копировать",mask!(ui,"info/edit/links_copy"),false),(82.,"Поделиться",mask!(ui,"info/edit/links_share"),true)]{
                let rect=Rect::from_center_size(pos2(x+dx,r.bottom()-117.),vec2(152.,42.));
                let hit=ui.interact(rect,ui.scope_id().with(label),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let fg=color("activeButtonFg");
                ui.painter().rect_filled(rect,21.,color(if hit.hovered(){"activeButtonBgOver"}else{"activeButtonBg"}));
                paint_icon(ui.painter(),&tex,Rect::from_center_size(rect.left_center()+vec2(29.,0.),Vec2::splat(32.)),fg);
                ui.painter().text(rect.center()+vec2(13.,0.),Align2::CENTER_CENTER,label,semibold(13.),fg);
                if hit.clicked(){
                    if share{crate::ui::forwarding::share_link(app,self.url.clone());}else{copy=true;}
                }
            }
            if copy{ui.ctx().copy_text(self.url.clone());self.copied=Some(Instant::now());}
            let gray=color("windowSubTextFg");
            let sep=r.bottom()-75.;
            ui.painter().text(pos2(x,sep),Align2::CENTER_CENTER,"или",FontId::proportional(13.),gray);
            for a in [x-79.,x+24.]{ui.painter().hline(a..=a+55.,sep,(1.,gray.gamma_multiply(0.4)));}
            ui.painter().text(pos2(x,r.bottom()-49.),Align2::CENTER_CENTER,"Начните звонок и добавьте участников.",FontId::proportional(13.),fg);
            let open=ui.painter().text(pos2(x,r.bottom()-29.),Align2::CENTER_CENTER,"Открыть звонок  ›",FontId::proportional(13.),color("windowActiveTextFg"));
            if ui.interact(open.expand(3.),ui.scope_id().with("join"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){
                calls::start(app,Target::FromLink(self.call.clone()));close=true;
            }
            if let Some(left)=self.copied.and_then(|v|Duration::from_secs(2).checked_sub(v.elapsed())){
                let toast=Rect::from_center_size(r.center(),vec2(218.,42.));
                ui.painter().rect_filled(toast,8.,color("toastBg"));
                ui.painter().text(toast.center(),Align2::CENTER_CENTER,"Ссылка скопирована",FontId::proportional(13.),color("toastFg"));
                ui.ctx().request_repaint_after(left);
            }
        });
        close||modal.should_close()
    }

}

