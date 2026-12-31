use super::*;
use crate::ui::{appearance,channel_settings::{footer_response,modal_footer_button},chats,controls,
    emoji_panel,paint_icon,settings_privacy::security::form::{field_at,take_focus}};

const WIDTH:f32=364.;
const MARGIN:f32=28.;
const TITLE:f32=56.;
const FOOTER:f32=54.;
const CHECK:f32=42.;

fn title(items:&[Item])->String{
    let count=items.len();
    if count==1{return match items[0].kind{
        Kind::Photo=>"Отправить изображение",Kind::Video=>"Отправить видео",_=>"Отправить файл"
    }.into()}
    let nouns=if items.iter().all(|i|i.kind==Kind::Photo){
        ["изображение","изображения","изображений"]
    }else{["файл","файла","файлов"]};
    let plural=match (count%100,count%10){
        (11..=14,_)=>2,(_,1)=>0,(_,2..=4)=>1,_=>2
    };
    format!("Выбрано {count} {}",nouns[plural])
}

pub(super) fn toggle(ui:&mut egui::Ui,icon:egui::TextureHandle,label:&str,value:bool)->bool{
    let hit=chats::menu_row_with_padding(ui,Some(&icon),label,color("windowFg"),42.);
    if value{
        let p=hit.rect.right_center()-vec2(19.,0.);
        let stroke=(1.6,color("windowActiveTextFg"));
        ui.painter().line_segment([p-vec2(6.,0.),p+vec2(-2.,3.)],stroke);
        ui.painter().line_segment([p+vec2(-2.,3.),p+vec2(6.,-4.)],stroke);
    }
    if hit.clicked(){ui.close();true}else{false}
}

pub(super) fn menu_width(ui:&egui::Ui,min:f32,rows:&[(bool,&str,f32)])->f32{
    rows.iter().filter(|(shown,_,_)|*shown).map(|(_,label,right)|{
        let text=ui.painter().layout_no_wrap((*label).to_owned(),FontId::proportional(13.),color("windowFg"));
        (54.+text.size().x+right).ceil()
    }).fold(min,f32::max)
}

fn menu(ui:&mut egui::Ui,app:&App,f:&mut Form,top:bool,action:&mut Action){
    let can_move=attachments::invert_allowed(&f.items,f.way)&&!f.caption.trim().is_empty();
    let quality=f.way.photos&&f.items.iter().any(Item::high_quality);
    let spoiler=f.items.iter().all(|item|item.spoiler_allowed(f.way));
    let width=menu_width(ui,229.,&[(quality,"Высокое качество",42.),(spoiler,"Скрыть под спойлер",42.),
        (can_move,"Переместить подпись вверх",17.),(top,"Отправить как стикер",17.)]);
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y=0.;
    if top&&f.items.len()==1&&f.items[0].kind==Kind::Photo
        &&chats::menu_row(ui,Some(&mask!(ui,"menu/stickers")),"Отправить как стикер",color("windowFg")).clicked(){
        *action=Action::Submit(Options::default(),true);
        ui.close();
    }
    if !f.welcome { match schedule::actions(ui,app,&[f.target.chat]){
        schedule::Entry::None=>{}
        schedule::Entry::When=>*action=Action::Schedule,
        schedule::Entry::Send(opts)=>*action=Action::Submit(opts,false),
    }}
    if (quality||spoiler||can_move) && (!f.welcome || top&&f.items.len()==1&&f.items[0].kind==Kind::Photo){
        let (bar,_)=ui.allocate_exact_size(vec2(ui.available_width(),6.),Sense::hover());
        ui.painter().rect_filled(bar,0.,color("boxDividerBg"));
    }
    if quality&&toggle(ui,svg!(ui,"menu/quality_hd"),"Высокое качество",f.way.large){f.way.large=!f.way.large;}
    if spoiler{
        let checked=f.items.iter().all(|file|file.spoiler);
        if toggle(ui,mask!(ui,"menu/spoiler_on"),"Скрыть под спойлер",checked){
            for file in &mut f.items{file.spoiler=!checked;}
        }
    }
    if can_move{
        let (icon,label)=if f.invert{(mask!(ui,"menu/link_below"),"Переместить подпись вниз")}
            else{(mask!(ui,"menu/link_above"),"Переместить подпись вверх")};
        if chats::menu_row(ui,Some(&icon),label,color("windowFg")).clicked(){
            f.invert=!f.invert;
            ui.close();
        }
    }
}

fn check(ui:&egui::Ui,r:Rect,y:&mut f32,label:&str,value:&mut bool)->bool{
    let full=Rect::from_min_size(pos2(r.left()+MARGIN,*y+10.),vec2(WIDTH-2.*MARGIN,CHECK));
    let hit=ui.interact(full,ui.scope_id().with(label),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked(){*value=!*value;}
    let rect=Rect::from_center_size(full.left_center()+vec2(11.,0.),Vec2::splat(22.));
    controls::check(ui,rect,*value,hit.hovered());
    ui.painter().text(full.left_center()+vec2(34.,0.),Align2::LEFT_CENTER,label,FontId::proportional(14.),color("windowFg"));
    *y+=CHECK;
    hit.clicked()
}

pub(super) fn caption_height(ui:&egui::Ui,text:&str)->f32{
    measured_caption_height(ui,text,276.)
}

pub(super) fn measured_caption_height(ui:&egui::Ui,text:&str,width:f32)->f32{
    let height=ui.painter().layout(text.to_owned(),FontId::proportional(14.),color("windowFg"),width.max(1.)).size().y;
    55.+(height-19.).clamp(0.,76.)
}

fn add_emoji(ctx:&egui::Context,id:egui::Id,value:&mut String,emoji:&str){
    let mut state=egui::TextEdit::load_state(ctx,id).unwrap_or_default();
    let range=state.cursor.char_range().map(|r|r.as_sorted_char_range());
    let index=|p|value.char_indices().nth(p).map_or(value.len(),|(i,_)|i);
    let (start,end)=range.map_or((value.len(),value.len()),|range|(index(range.start.0),index(range.end.0)));
    value.replace_range(start..end,emoji);
    let caret=value[..start+emoji.len()].chars().count();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(caret))));
    state.store(ctx,id);
    ctx.memory_mut(|m|m.request_focus(id));
}

// The field stays outside the preview's scroll area. Shift+Enter inserts a line break.
pub(super) fn caption(ui:&mut egui::Ui,app:&mut App,r:Rect,value:&mut String,focus:&mut bool,enabled:bool,custom:Option<(i64,&mut crate::text::composer::DraftEmoji)>)->bool{
    let field=ui.scope_id().with("attachment-caption");
    let request=enabled&&take_focus(ui,focus);
    if request{ui.memory_mut(|m|m.request_focus(field));}
    let active=ui.memory(|m|m.has_focus(field));
    let enter=enabled&&active&&!egui::Popup::is_any_open(ui.ctx())&&ui.input_mut(|s|
        s.consume_key(egui::Modifiers::NONE,egui::Key::Enter)||
        s.consume_key(egui::Modifiers::COMMAND,egui::Key::Enter));
    let input=Rect::from_min_max(r.min+vec2(0.,23.),r.max-vec2(32.,3.));
    let mut child=ui.new_child(egui::UiBuilder::new().max_rect(input));
    child.set_clip_rect(input.intersect(ui.clip_rect()));
    let response=egui::ScrollArea::vertical().id_salt(field.with("scroll")).max_height(input.height())
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child,|ui|{
            egui::TextEdit::multiline(&mut *value).id(field).frame(egui::Frame::NONE).margin(egui::Margin::ZERO)
                .desired_rows(1).desired_width(input.width()).font(FontId::proportional(14.)).text_color(color("windowFg")).show(ui)
        }).inner;
    emoji_panel::input::observe(ui,&response,value,usize::MAX,custom);
    let response=response.response;
    let active=response.has_focus()||request;
    let fg=color(if active{"windowActiveTextFg"}else{"placeholderFg"});
    let floating=active||!value.is_empty();
    ui.painter().text(r.min+vec2(0.,if floating{14.}else{35.}),Align2::LEFT_CENTER,"Подпись",
        FontId::proportional(if floating{13.}else{14.}),fg);
    if ui.interact(Rect::from_min_max(r.min,input.right_top()),field.with("label"),Sense::click()).clicked(){response.request_focus();}
    ui.painter().hline(r.x_range(),r.bottom()-1.,(if active{2.}else{1.},fg));
    let icon=Rect::from_center_size(r.right_bottom()-vec2(15.,20.),Vec2::splat(34.));
    let smile=ui.interact(icon,field.with("emoji"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    paint_icon(ui.painter(),&app.assets.smile,Rect::from_center_size(icon.center(),Vec2::splat(40.)),
        color(if smile.hovered(){"menuIconFgOver"}else{"menuIconFg"}));
    egui::Popup::menu(&smile).align(egui::RectAlign::TOP_END).gap(2.).frame(chats::popup_frame()).show(|ui|{
        if let Some(emoji)=emoji_panel::pick_text_emoji(ui,&mut app.emoji_panel,field.value() as i64){
            add_emoji(ui.ctx(),field,value,emoji);
        }
    });
    enter
}

fn reply(ui:&egui::Ui,app:&App,r:Rect,f:&mut Form){
    let Some(id)=f.target.reply else{return};
    let Some(m)=app.message(f.target.chat,id)else{return};
    let rect=r.shrink2(vec2(MARGIN,4.));
    ui.painter().rect_filled(rect,4.,color("windowBgOver"));
    ui.painter().rect_filled(Rect::from_min_size(rect.min,vec2(2.,rect.height())),1.,color("windowActiveTextFg"));
    let text=if m.text.is_empty(){m.media.as_ref().map_or("",|media|media.file_name.as_deref().unwrap_or(""))}else{&m.text};
    let text=chats::ellipsize(ui,&text.replace(['\n','\r']," "),FontId::proportional(13.),rect.width()-20.);
    ui.painter().text(rect.left_center()+vec2(10.,0.),Align2::LEFT_CENTER,text,FontId::proportional(13.),color("windowFg"));
}

pub(super) fn show(root:&egui::Ui,app:&mut App,f:&mut Form,busy:bool)->Action{
    let popup=egui::Popup::is_any_open(root.ctx());
    if f.dialog.is_some(){return child(root,app,f);}
    if let Some(mut state)=f.saved.take(){
        let result=state.show(root,app,f);
        f.saved=Some(state);
        return result;
    }
    let mut action=Action::None;
    let layout=preview::Layout::new(f);
    let hint=f.items.iter().any(Item::editable);
    let group=attachments::can_group(&f.items);
    let photos=f.items.iter().any(Item::media);
    let remember=f.changed();
    let checks=usize::from(group)+usize::from(photos)+usize::from(remember);
    let caption_size=if attachments::caption_index(&f.items,f.way).is_some(){
        caption_height(root,&f.caption)+8.
    }else{0.};
    let reply_height=if f.target.reply.is_some(){44.}else{0.};
    let controls=TITLE+FOOTER+checks as f32*CHECK+if hint{29.}else{0.}+caption_size+reply_height;
    let client=crate::ui::window::body_rect(root);
    let preview_h=layout.height.min((client.height()-20.-controls).max(36.));
    let height=preview_h+controls;
    let modal=join::dialog(root,"send-files").show(root.ctx(),|ui|{
        if busy{ui.disable();}
        let (r,_)=ui.allocate_exact_size(vec2(WIDTH,height),Sense::hover());
        ui.painter().text(r.min+vec2(MARGIN,24.),Align2::LEFT_CENTER,title(&f.items),semibold(16.),color("boxTitleFg"));
        let rect=Rect::from_center_size(r.right_top()+vec2(-26.,26.),Vec2::splat(40.));
        let dots=ui.interact(rect,ui.scope_id().with("files-more"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let icon=appearance::source_texture(ui,include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),"/.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots.png")));
        paint_icon(ui.painter(),&icon,Rect::from_center_size(rect.center(),Vec2::splat(24.)),color(if dots.hovered(){"menuIconFgOver"}else{"menuIconFg"}));
        egui::Popup::menu(&dots).align(egui::RectAlign::BOTTOM_END).gap(0.)
            .frame(chats::popup_frame().inner_margin(egui::Margin::symmetric(0,8))).show(|ui|menu(ui,app,f,true,&mut action));
        let area=Rect::from_min_size(r.min+vec2(0.,TITLE),vec2(WIDTH,preview_h));
        let hit=layout.show(ui,f,area);
        if !matches!(hit,Action::None){action=hit;}
        let mut y=area.bottom();
        if hint{
            ui.painter().text(pos2(r.left()+MARGIN,y+20.),Align2::LEFT_CENTER,
                "Для редактирования нажмите на изображение.",FontId::proportional(13.),color("windowSubTextFg"));
            y+=29.;
        }
        if group&&check(ui,r,&mut y,"Группировать",&mut f.way.group){
            if f.way.group&&f.items.iter().any(Item::sticker){f.way.photos=true;}
            f.update();ui.ctx().request_repaint();
        }
        let mut as_file=!f.way.photos;
        let label=if f.items.len()==1{"Отправить как файл"}else{"Отправить как файлы"};
        if photos&&check(ui,r,&mut y,label,&mut as_file){
            f.way.photos=!as_file;f.update();ui.ctx().request_repaint();
        }
        if remember{check(ui,r,&mut y,"Запомнить выбор",&mut f.remember);}
        if reply_height>0.{
            reply(ui,app,Rect::from_min_size(pos2(r.left(),y),vec2(WIDTH,reply_height)),f);
            y+=reply_height;
        }
        if caption_size>0.{
            let field=Rect::from_min_size(pos2(r.left()+MARGIN,y+8.),vec2(WIDTH-2.*MARGIN,caption_size-8.));
            let enter=caption(ui,app,field,&mut f.caption,&mut f.focus,!busy,Some((f.target.chat,&mut f.emoji)));
            f.emoji.update(&f.caption);
            if enter&&!popup{action=Action::Submit(Options::default(),false);}
        }
        let footer=Rect::from_min_max(r.left_bottom()-vec2(0.,FOOTER),r.max);
        let (send,left)=footer_response(ui,footer,r.right()-10.,if f.target.queue{"Запланировать"}else{"Отправить"},!busy,false);
        if send.clicked(){action=Action::Submit(Options::default(),false);}
        if !f.welcome {egui::Popup::context_menu(&send).frame(chats::popup_frame()).show(|ui|menu(ui,app,f,false,&mut action));}
        if modal_footer_button(ui,footer,left-6.,"Отмена",true).0{action=Action::Cancel;}
        let add="Добавить";
        let width=ui.painter().layout_no_wrap(add.into(),semibold(14.),color("lightButtonFg")).size().x;
        if !f.welcome && modal_footer_button(ui,footer,r.left()+40.+width,add,!busy).0{action=Action::Load(Task::Append);}
        if let Some((msg,time))=&f.error && time.elapsed()<Duration::from_secs(4){
            let text=ui.painter().layout(msg.clone(),FontId::proportional(13.),Color32::WHITE,288.);
            let toast=Rect::from_center_size(r.center(),text.size()+vec2(32.,20.));
            ui.painter().rect_filled(toast,6.,Color32::from_black_alpha(205));
            ui.painter().galley(toast.min+vec2(16.,10.),text,Color32::WHITE);
            ui.ctx().request_repaint_after(Duration::from_secs(4).saturating_sub(time.elapsed()));
        }
    });
    if !popup&&!egui::Popup::is_any_open(root.ctx())&&modal.should_close(){return Action::Cancel}
    action
}

fn child(root:&egui::Ui,app:&mut App,f:&mut Form)->Action{
    let mut dialog=f.dialog.take().expect("nested send dialog");
    let popup=egui::Popup::is_any_open(root.ctx());
    let mut close=false;
    let mut action=Action::None;
    match &mut dialog{
        Dialog::Schedule(when,sticker)=>match when.show(root,app){
            schedule::Decision::Send(opts)=>{close=true;action=Action::Submit(opts,*sticker);}
            schedule::Decision::Stay=>{}
            schedule::Decision::Cancel=>close=true,
        }
        Dialog::Editor(i,editor)=>{
            let bounds=crate::ui::window::body_rect(root);
            let modal=join::dialog(root,"send-files-editor").frame(egui::Frame::NONE)
                .backdrop_color(Color32::TRANSPARENT).show(root.ctx(),|ui|{
                let (r,_)=ui.allocate_exact_size(bounds.size(),Sense::hover());
                editor.show(ui,r,&mut app.emoji_panel.media,true)
            });
            match modal.inner{
                editor::Outcome::Keep=>{}
                editor::Outcome::Cancel=>close=true,
                editor::Outcome::Send{image,..}=>{
                    f.replace(*i,Item::from_image(image));
                    close=true;
                }
            }
        }
        Dialog::Rename(i,value,focus)=>{
            let modal=join::dialog(root,"rename-upload").show(root.ctx(),|ui|{
                let (r,_)=ui.allocate_exact_size(vec2(320.,131.),Sense::hover());
                join::heading(ui,r,"Переименовать файл");
                let request=take_focus(ui,focus);
                let text=field_at(ui,Rect::from_min_size(r.min+vec2(24.,31.),vec2(272.,55.)),"",value,
                    false,request,value.trim().is_empty(),255);
                if request{
                    let id=text.response.id;
                    let mut state=egui::TextEdit::load_state(ui.ctx(),id).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),egui::text::CCursor::new(value.chars().count()))));
                    state.store(ui.ctx(),id);
                }
                let (done,cancel)=join::footer(ui,r,"Сохранить",!value.trim().is_empty());
                if done||text.enter{
                    if f.items[*i].rename(value){close=true;}
                    else{*focus=true;}
                }
                close|=cancel;
            });
            close|=modal.should_close()&&!popup;
        }
        Dialog::Caption(i,value,focus)=>{
            let modal=join::dialog(root,"edit-upload-caption").show(root.ctx(),|ui|{
                let h=caption_height(ui,value);
                let (r,_)=ui.allocate_exact_size(vec2(320.,h+78.),Sense::hover());
                let enter=caption(ui,app,Rect::from_min_size(r.min+vec2(24.,20.),vec2(272.,h)),value,focus,true,None);
                let limit=crate::telegram::MAX_ATTACHMENT_CAPTION_UTF16*if app.account.premium{2}else{1};
                let valid=value.encode_utf16().count()<=limit;
                let (done,cancel)=join::footer(ui,r,"Сохранить",valid);
                if valid&&(done||enter){
                    if attachments::caption_index(&f.items,f.way)==Some(*i){
                        f.caption=value.clone();
                        f.emoji.update(value);
                    }else{
                        f.items[*i].caption=crate::text::composer::parse_outgoing(value);
                    }
                    close=true;
                }
                close|=cancel;
            });
            close|=modal.should_close()&&!popup;
        }
    }
    if !close{f.dialog=Some(dialog);}
    else{f.focus=true;root.ctx().request_repaint();}
    action
}
