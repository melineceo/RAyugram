use super::*;
use crate::model::{format_day,format_message_time};

impl State {
    pub(super) fn can_register(&self,app:&RAyugramApp)->bool{
        crate::telegram::passkeys::supported()
            && app.archive_preferences.settings.as_ref().and_then(|p|p.limits)
                .is_some_and(|l|l.display_passkeys && self.keys.as_ref().is_some_and(|k|k.len()<l.passkeys_max))
    }

    pub(super) fn registered(&mut self,key:Passkey){
        if !matches!(self.popup,Some(Popup::KeysAbout)){return;}
        self.keys_read=None;
        let keys=self.keys.get_or_insert_with(Vec::new);
        keys.retain(|k|k.id!=key.id);
        keys.push(key);
        self.keys_read_at=Some(Instant::now());
        self.goto(Page::Keys);
    }

    pub(super) fn passkeys(&mut self,ui:&mut egui::Ui,app:&mut RAyugramApp){
        illustration(ui,&mut self.header,Art::Passkeys,"",
            tr("lng_settings_passkeys_about","Управление ключами доступа, хранящимися\nв выбранном Вами облачном сервисе"));
        let items=self.keys.as_deref().unwrap_or_default();
        app.emoji_panel.media.include_dialog_emoji(items.iter().filter_map(|k| k.software_emoji_id));
        for key in items {
            let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),56.),Sense::hover());
            let at=r.left_center()+vec2(32.,0.);
            if let Some(doc)=key.software_emoji_id.filter(|id|app.emoji_panel.media.has_preview(*id)){
                app.emoji_panel.media.paint_inline_preview(ui,doc,Rect::from_center_size(at,Vec2::splat(22.)),
                    crate::ui::power::effective(ui.ctx()).emoji_chat,color("windowFg"));
            } else {
                paint_icon(ui.painter(),&source_texture(ui,icon!("permissions")),
                    Rect::from_center_size(at,Vec2::splat(24.)),color("windowBgActive"));
            }
            let name=if key.name.is_empty(){tr("lng_settings_passkey_unknown","Ключ доступа")}else{app.display_text(&key.name)};
            let (label,date)=if let Some(used)=key.last_usage_date.filter(|t| *t>0){
                (tr("lng_settings_passkeys_last_used","Использован {date}"),i64::from(used))
            }else{(tr("lng_settings_passkeys_created","Создан {date}"),i64::from(key.date))};
            let date=label.replace("{date}",&format!("{} в {}",format_day(date),format_message_time(date)));
            paint_left_elided(ui,r.translate(vec2(0.,-10.)),name,semibold(13.),color("windowFg"),r.left()+60.,r.right()-46.);
            paint_left_elided(ui,r.translate(vec2(0.,11.)),app.display_text(&date),FontId::proportional(13.),color("windowSubTextFg"),r.left()+60.,r.right()-46.);
            let more_rect=Rect::from_center_size(r.right_center()-vec2(22.,0.),vec2(32.,40.));
            let more=ui.interact(more_rect,ui.scope_id().with(("key-more",&key.id)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let dots=source_texture(ui,include_bytes!("../../../../.upstream/AyuGramDesktop/Telegram/lib_ui/icons/title_menu_dots@2x.png"));
            paint_icon(ui.painter(),&dots,Rect::from_center_size(more_rect.center(),vec2(8.,20.)),
                color(if more.hovered(){"boxTitleCloseFgOver"}else{"boxTitleCloseFg"}));
            egui::Popup::menu(&more).width(156.).align(egui::RectAlign::BOTTOM_END)
                .style(history_menu::menu_style).frame(history_menu::history_popup_frame()).show(|ui|{
                    ui.set_width(156.);
                    ui.spacing_mut().item_spacing=Vec2::ZERO;
                    if chats::menu_row(ui,Some(&source_texture(ui,icon!("delete"))),"Удалить",color("attentionButtonFg")).clicked(){
                        self.popup=Some(Popup::Delete(key.id.clone()));ui.close();
                    }
                });
        }
        if self.can_register(app) {
            let (rect,hit)=ui.allocate_exact_size(vec2(ui.available_width(),40.),Sense::click());
            if hit.hovered() || hit.is_pointer_button_down_on(){
                ui.painter().rect_filled(rect,0.,color("windowBgOver"));
            }
            let ink=color("windowActiveTextFg");
            paint_icon(ui.painter(),&source_texture(ui,icon!("permissions")),
                Rect::from_center_size(rect.left_center()+vec2(32.,0.),Vec2::splat(24.)),ink);
            let title=tr("lng_settings_passkeys_button","Добавить ключ доступа");
            ui.painter().text(rect.left_center()+vec2(60.,0.),Align2::LEFT_CENTER,title,FontId::proportional(14.),ink);
            if hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){self.popup=Some(Popup::KeysAbout);}
        }
        ui.add_space(6.);
        let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),66.),Sense::hover());
        ui.painter().rect_filled(r,0.,color("boxDividerBg"));
        let font=FontId::proportional(13.);
        let at=r.min+vec2(22.,17.);
        let muted=color("windowSubTextFg");
        let prefix="паролей. ";
        ui.painter().text(at,Align2::LEFT_CENTER,"Ключ доступа надёжно хранится в Вашем менеджере",font.clone(),muted);
        let prefix_rect=ui.painter().text(at+vec2(0.,18.),Align2::LEFT_CENTER,prefix,font.clone(),muted);
        let link=ui.painter().text(prefix_rect.right_center(),Align2::LEFT_CENTER,"Подробнее ›",font,color("windowActiveTextFg"));
        let hit=ui.interact(link,ui.scope_id().with("passkeys-about"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered(){
            ui.painter().line_segment([link.left_bottom(),link.right_bottom()],egui::Stroke::new(1.,color("windowActiveTextFg")));
        }
        if hit.clicked(){
            self.popup=Some(Popup::KeysAbout);
        }
        let copy="Копировать ссылку";
        let width=(ui.painter().layout_no_wrap(copy.to_owned(),FontId::proportional(13.),color("windowFg")).size().x.ceil()+34.).max(156.);
        egui::Popup::context_menu(&hit).width(width).style(history_menu::menu_style)
            .frame(history_menu::history_popup_frame().inner_margin(egui::Margin::symmetric(0,8))).show(|ui|{
            ui.set_width(width);
            if chats::menu_row(ui,None,copy,color("windowFg")).clicked(){
                // settings_passkeys.cpp explicitly uses the literal target "internal".
                ui.ctx().copy_text("internal".into());ui.close();
            }
        });
    }
    pub(super) fn about_keys(&mut self,root:&egui::Ui,app:&RAyugramApp)->Decision{
        let mut close=false;
        let mut create=false;
        let available=self.can_register(app) && app.store_settings.window.is_some_and(|h|h!=0);
        let modal=join::dialog(root,"security-passkey-info").show(root.ctx(),|ui|{
            let (r,_)=ui.allocate_exact_size(vec2(364.,487.),Sense::hover());
            let center=r.center_top();
            header::paint(ui,&mut self.about,Art::Passkeys,Rect::from_center_size(center+vec2(0.,75.),Vec2::splat(100.)));
            close=close_button(ui,r);
            let fg=color("windowFg");
            ui.painter().text(center+vec2(0.,153.),Align2::CENTER_CENTER,tr("lng_settings_passkeys_none_title","Защита Вашего аккаунта"),semibold(16.),fg);
            ui.painter().text(center+vec2(0.,179.),Align2::CENTER_CENTER,tr("lng_settings_passkeys_none_about","Безопасный вход и защита данных"),FontId::proportional(13.),fg);
            for (i,(icon,title,description)) in [
                (icon!("permissions").as_slice(),tr("lng_settings_passkeys_none_info1_title","Добавление ключа доступа"),
                    tr("lng_settings_passkeys_none_info1_about","Вы можете создать ключ доступа для быстрого и безопасного входа в аккаунт.")),
                (icon!("passcode_winhello").as_slice(),tr("lng_settings_passkeys_none_info2_title","Вход по биометрии"),
                    tr("lng_settings_passkeys_none_info2_about","Ключ позволяет использовать для входа лицо, отпечаток пальца или ПИН-код устройства.")),
                (icon!("lock").as_slice(),tr("lng_settings_passkeys_none_info3_title","Безопасное хранение ключа"),
                    tr("lng_settings_passkeys_none_info3_about","Ключ доступа хранится в выбранном Вами облачном сервисе, где он надёжно защищён.")),
            ].into_iter().enumerate(){
                let at=r.min+vec2(60.,216.+i as f32*67.);
                paint_icon(ui.painter(),&source_texture(ui,icon),Rect::from_center_size(at+vec2(-28.,5.),Vec2::splat(24.)),fg);
                ui.painter().text(at,Align2::LEFT_CENTER,title,semibold(13.),fg);
                let mut job=egui::text::LayoutJob::simple(description.into(),FontId::proportional(12.),color("windowSubTextFg"),282.);
                job.sections[0].format.line_height=Some(17.);
                ui.painter().galley(at+vec2(0.,12.),ui.painter().layout_job(job),color("windowSubTextFg"));
            }
            let rect=Rect::from_min_size(r.min+vec2(12.,431.),vec2(340.,34.));
            if let Some(error)=&self.error {
                paint_left_elided(ui,rect.translate(vec2(0.,-25.)),error,FontId::proportional(12.),color("attentionButtonFg"),rect.left(),rect.right());
            }
            let enabled=available && self.action.is_none();
            let hit=enabled.then(||ui.interact(rect,ui.scope_id().with("create-key"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand));
            let over=hit.as_ref().is_some_and(|h|h.hovered()||h.is_pointer_button_down_on());
            ui.painter().rect_filled(rect,4.,color(if over{"activeButtonBgOver"}else{"activeButtonBg"}));
            let label=if available{tr("lng_settings_passkeys_none_button","Создать ключ доступа")}else{tr("lng_settings_passkeys_none_button_unsupported","Не поддерживается")};
            ui.painter().text(rect.center(),Align2::CENTER_CENTER,label,semibold(13.),color("activeButtonFg").gamma_multiply(if enabled{1.}else{0.5}));
            create=hit.is_some_and(|h|h.clicked());
        });
        if close||modal.should_close(){Decision::Cancel}else if create{Decision::Ok}else{Decision::Stay}
    }
    pub(super) fn delete_key(&mut self,root:&egui::Ui,app:&RAyugramApp,id:&str)->Decision{
        let Some(key)=self.keys.as_ref().and_then(|keys| keys.iter().find(|k| k.id==id)) else{return Decision::Cancel;};
        let summary=if key.name.is_empty(){
            tr("lng_settings_passkeys_delete_sure_about","После удаления этот ключ доступа нельзя будет использовать для входа в аккаунт.").to_owned()
        }else{
            tr("lng_settings_passkeys_delete_sure_about_name","После удаления {name} больше нельзя будет использовать для входа в аккаунт.")
              .replace("{name}",app.display_text(&key.name))
        };
        let hint=tr("lng_settings_passkeys_delete_sure_about2","Не забудьте удалить его и из менеджера паролей.");
        confirm(root,"security-passkey-delete",tr("lng_settings_passkeys_delete_sure_title","Удалить ключ доступа"),
            &format!("{summary}\n\n{hint}"),"Удалить",true,self.action.is_some(),self.error.as_deref())
    }
    pub(super) fn removed(&mut self,id:&str){
        if !matches!(self.popup,Some(Popup::Delete(ref selected))if selected==id){return;}
        self.popup=None;
        if let Some(items)=&mut self.keys{
            items.retain(|k|k.id!=id);
            if items.is_empty(){self.goto(Page::Root);}
        }
    }
}

#[test]
fn delete_requires_matching_confirmation_and_last_item_returns_to_security(){
    let key=|id:&str|Passkey{id:id.into(),name:"provider".into(),date:3,software_emoji_id:None,last_usage_date:None};
    let mut s=State{keys:Some(vec![key("a"),key("b")]),page:Page::Keys,..Default::default()};
    s.removed("a");
    assert_eq!(s.keys.as_ref().unwrap().len(),2);
    s.popup=Some(Popup::Delete("a".into()));
    s.back();
    s.removed("a");
    assert_eq!(s.keys.as_ref().unwrap().len(),2);
    s.popup=Some(Popup::Delete("a".into()));
    s.removed("b");
    s.removed("a");
    assert_eq!(s.keys.as_ref().unwrap()[0].id,"b");
    assert!(s.page==Page::Keys);
    s.popup=Some(Popup::Delete("b".into()));
    s.removed("b");
    assert!(s.page==Page::Root);
}
