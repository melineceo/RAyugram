//! Compact settings boxes. Use the same viewport centre as the settings layer,
//! keeping the heading and action area fixed when the list needs to scroll.
use crate::ui::{channel_settings::modal_footer_button,theme::{color,semibold}};
use eframe::egui::{self,Align2,Id,Rect,Sense,Ui,pos2,vec2};

pub(in crate::ui) fn row(ui:&mut Ui,h:f32)->Rect{
    ui.allocate_exact_size(vec2(ui.available_width(),h),Sense::hover()).0
}

pub(in crate::ui) fn small(ui:&Ui,id:Id,title:&str,body_h:f32,ok:&str,body:impl FnOnce(&mut Ui))->bool{
    let ctx=ui.ctx();
    let popup=egui::Popup::is_any_open(ctx);
    let screen=ctx.content_rect();
    let width=320f32.min((screen.width()-16.).max(1.));
    let height=(screen.height()-24.-102.-20.).max(1.).min(body_h);
    let layer=egui::Modal::new(id)
        .area(egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER,vec2(0.,12.)))
        .frame(egui::Frame::NONE.fill(color("windowBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx,|ui|{
            ui.spacing_mut().item_spacing=egui::Vec2::ZERO;
            ui.set_width(width);
            let heading=row(ui,48.);
            ui.painter().with_clip_rect(heading).text(pos2(heading.left()+24.,heading.center().y),
                Align2::LEFT_CENTER,title,semibold(16.),color("windowFg"));
            if height<body_h {
                egui::ScrollArea::vertical().id_salt(id.with("body"))
                    .max_height(height).auto_shrink([false,false]).show(ui,body);
            }else{body(ui);}
            let footer=row(ui,54.);
            modal_footer_button(ui,footer,footer.right()-10.,ok,true).0
        });
    layer.inner || (!popup && layer.should_close())
}
