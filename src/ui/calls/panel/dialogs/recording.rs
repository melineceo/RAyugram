//! calls/group/ui/calls_group_recording_box.cpp. The format page is local.
//! Only confirmation on the filename page may submit ToggleGroupCallRecord.
use super::*;
use crate::ui::{assets::load_svg_art, power::interface_duration};

const AUDIO: &[u8] = include_bytes!("../../../../../.upstream/AyuGramDesktop/Telegram/Resources/art/recording/recording_info_audio.svg");
const LANDSCAPE: &[u8] = include_bytes!("../../../../../.upstream/AyuGramDesktop/Telegram/Resources/art/recording/recording_info_video_landscape.svg");
const PORTRAIT: &[u8] = include_bytes!("../../../../../.upstream/AyuGramDesktop/Telegram/Resources/art/recording/recording_info_video_portrait.svg");

fn illustration(ui:&egui::Ui, clip:Rect, center:Pos2, key:&'static str, data:&[u8], size:[u32;2], outline:f32) {
    let rect=Rect::from_center_size(center.floor(),vec2(size[0] as f32,size[1] as f32));
    if !rect.intersects(clip){return;}
    let paint=ui.painter_at(clip);
    if outline>0. {
        paint.rect_filled(rect.expand(2.),9.,color("groupCallActiveFg").gamma_multiply(outline));
    }
    paint.rect_filled(rect,9.,color("groupCallMembersBg"));
    let texture=load_svg_art(ui.ctx(),key,data,size);
    paint.image(texture.id(),rect,Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),Color32::WHITE);
}

fn format_switcher(ui:&mut egui::Ui,rect:Rect,video:bool,portrait:&mut bool) {
    let id=ui.scope_id().with("recording-format");
    let progress=ui.ctx().animate_bool_with_time_and_easing(id,video,interface_duration(ui.ctx(),0.2),egui::emath::easing::linear);
    let paint=ui.painter_at(rect);
    paint.rect_filled(rect,0.,color("groupCallBg"));
    let fg=color("groupCallMemberNotJoinedStatus");
    let origin=rect.min-vec2((rect.width()*progress).round(),0.);
    if progress < 1. {
        let subtitle=tr("lng_group_call_recording_start_audio_subtitle","Запись чата будет сохранена как аудиофайл");
        paint.text(origin+vec2(160.,31.),Align2::CENTER_CENTER,subtitle,FontId::proportional(13.),fg);
        illustration(ui,rect,origin+vec2(160.,125.),"recording-audio",AUDIO,[212,80],0.);
    }
    if progress > 0. {
        let origin=origin+vec2(rect.width(),0.);
        paint.text(origin+vec2(160.,31.),Align2::CENTER_CENTER,tr("lng_group_call_recording_start_video_subtitle","Выберите формат видео"),FontId::proportional(13.),fg);
        for (vertical,x,data,art,size) in [(false,80.,LANDSCAPE,"recording-landscape",[120,77]),(true,240.,PORTRAIT,"recording-portrait",[83,120])]{
            let center=origin+vec2(x,124.);
            let bounds=Rect::from_center_size(center,vec2(size[0] as f32+4.,size[1] as f32+4.));
            let hit=ui.interact(bounds.intersect(rect),id.with(vertical),if video{Sense::click()}else{Sense::hover()});
            if video && hit.clicked(){*portrait=vertical;}
            let selected=ui.ctx().animate_bool_with_time(id.with(("frame",vertical)),*portrait==vertical,interface_duration(ui.ctx(),0.12));
            illustration(ui,rect,center,art,data,size,selected);
        }
    }
}

pub(super) fn setup(ui:&mut egui::Ui,video:&mut bool,portrait:&mut bool)->(bool,bool) {
    let question=tr("lng_group_call_recording_start_sure","Начать запись этого голосового чата и сохранить результат как аудиофайл?\n\nДругие участники увидят, что чат записывается.");
    let text=message(ui,question);
    let height=48.+text.size().y+24.+22.+22.+204.+22.+50.;
    let r=body(ui,320.,height,tr("lng_group_call_recording_start","Начать запись"));
    let clip=Rect::from_min_max(r.min+vec2(0.,48.),r.max-vec2(0.,50.));
    scroll(ui,clip,|ui|{
        let (row,_)=ui.allocate_exact_size(vec2(320.,text.size().y),Sense::hover());
        ui.painter().galley(row.min+vec2(24.,0.),text,color("groupCallMembersFg"));
        ui.add_space(24.);
        let (row,_)=ui.allocate_exact_size(vec2(320.,22.),Sense::hover());
        check(ui,row.shrink2(vec2(24.,0.)),video,tr("lng_group_call_recording_start_checkbox","Также записать видео"));
        ui.add_space(22.);
        let (rect,_)=ui.allocate_exact_size(vec2(320.,204.),Sense::hover());
        format_switcher(ui,rect,*video,portrait);
        ui.add_space(22.);
    });
    footer(ui,r,tr("lng_continue","Продолжить"),true)
}

pub(super) fn input(ui:&mut egui::Ui,title:&mut String,heading:&str,hint:&str,rename:bool)->(bool,bool) {
    let rect=body(ui,320.,130.,heading);
    let field=Rect::from_min_size(rect.min+vec2(24.,48.),vec2(272.,32.));
    let id=ui.scope_id().with(("call-title",rename));
    let response=ui.put(field,egui::TextEdit::singleline(title)
        .id(id).align(Align2::LEFT_CENTER)
        .margin(egui::Margin{left:2,right:2,top:7,bottom:0})
        .font(FontId::proportional(14.))
        .text_color(color("groupCallMembersFg"))
        .hint_text(egui::RichText::new(hint).color(color("groupCallMemberNotJoinedStatus")).size(14.))
        .frame(egui::Frame::NONE));
    if response.changed() && rename { limit_title(title); }
    let enter=response.lost_focus() && ui.input(|i|i.key_pressed(egui::Key::Enter));
    if !response.has_focus() && !enter && !ui.input(|i|i.pointer.any_down()) {response.request_focus();}
    let active=response.has_focus();
    ui.painter().hline(field.x_range(),field.bottom()-1.,if active{(2.,color("groupCallActiveFg"))}else{(1.,color("groupCallMemberInactiveIcon"))});
    let label=if rename{tr("lng_settings_save","Сохранить")}else{tr("lng_group_call_recording_start_button","Начать")};
    let (submit,cancel)=footer(ui,rect,label,true);
    (submit || (enter && !cancel),cancel)
}

fn limit_title(text:&mut String){
    let mut count=0;
    for (idx,ch) in text.char_indices(){
        count+=ch.len_utf16();
        if count>40{text.truncate(idx);break;}
    }
}

pub(super) fn stop(ui:&mut egui::Ui)->(bool,bool){
    let text=message(ui,tr("lng_group_call_recording_stop_sure","Остановить запись видеочата?"));
    let r=body(ui,320.,22.+text.size().y+22.+50.,"");
    ui.painter().galley(r.min+vec2(24.,22.),text,color("groupCallMembersFg"));
    footer(ui,r,tr("lng_box_ok","ОК"),true)
}

#[test]
fn only_the_live_chat_title_has_the_forty_unit_limit() {
    let mut s=format!("{}🙂","я".repeat(39));
    limit_title(&mut s);
    assert_eq!(s,"я".repeat(39));
    let mut s="🌻".repeat(21);
    limit_title(&mut s);
    assert_eq!(s,"🌻".repeat(20));
}
