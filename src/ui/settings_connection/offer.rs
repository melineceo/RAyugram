//! ProxiesBoxController::ShowApplyConfirmation. Reading a link must neither
//! activate a route nor start a checker. Only the status link can request one.
use super::*;
use crate::ui::{assets,channel_tools::resource,chats,history_menu,settings_privacy::security::{Decision,form}};
use egui::Color32;

pub(crate) fn offer(app:&mut App,raw:&str){
    let (proxy,error)=match Proxy::from_link(raw){
        Ok(proxy)=>(Some(proxy),None),
        Err(field)=>(None,Some(match field{
            Field::Secret=>tr("lng_proxy_incorrect_secret","В ссылке указан неправильный ключ."),
            Field::Unsupported=>tr("lng_proxy_unsupported","Неподдерживаемый тип прокси или неверная ссылка."),
            _=>tr("lng_proxy_invalid","Некорректная ссылка на прокси."),
        }.replace("**",""))),
    };
    open(app);
    let panel=app.connection_ui.as_mut().unwrap();
    panel.offer=Some(Offer{proxy,warning:false,checks:None,error,notice:None});
    app.context.request_repaint();
}

#[derive(PartialEq,Default)]
enum Intent{#[default] Stay,Close,Check,ConfirmCheck,Share,Qr,Connect}
pub(super) struct Offer{
    proxy:Option<Proxy>,
    checks:Option<Checks>,
    warning:bool,
    error:Option<String>,
    notice:Option<(String,Instant)>,
}

impl Offer{
    fn decide(&mut self,app:&mut App,intent:Intent,ui:&egui::Ui)->bool{
        let Some(proxy)=&self.proxy else{return true};
        match intent{
            Intent::Close=>return true,
            Intent::Stay=>(),
            Intent::Connect=>{
                let mut settings=match app.settings.connection.preferences(){
                    Ok(p)=>p.clone(),
                    Err(e)=>{self.error=Some(e.to_string());return false;}
                };
                let i=settings.add(proxy.clone());
                settings.select(i);
                settings.promote(i);
                match app.store_connection(settings){
                    Ok(())=>return true,
                    Err(e)=>self.error=Some(e.to_string()),
                }
            }
            Intent::Check|Intent::ConfirmCheck if proxy.kind!=Kind::Web&&self.checks.is_none()=>{
                if intent==Intent::Check&&!app.settings.proxy_check_ip_warning_shown{
                    self.warning=true;
                    return false
                }
                if intent==Intent::ConfirmCheck{
                    if !self.warning{return false}
                    self.warning=false;
                    app.settings.proxy_check_ip_warning_shown=true;
                    app.settings_save_after=Some(Instant::now()+Duration::from_millis(500));
                }
                let mut only=Preferences::default();
                only.ipv6=app.settings.connection.preferences().is_ok_and(|p|p.ipv6);
                only.add(proxy.clone());
                match rayugram_connection::Stored::new(only){
                    Ok(settings)=>self.checks=Some(Checks::start(&app.context,&settings,app.network.monitor.endpoint,false)),
                    Err(e)=>self.error=Some(e.to_string()),
                }
            }
            Intent::Share if proxy.kind!=Kind::Web=>{
                self.notice=share(ui,proxy).map(|message|(message,Instant::now()));
            }
            Intent::Qr if proxy.kind!=Kind::Web=>{
                if let Some(link)=proxy.link(true)&&!crate::ui::peer_qr::proxy(app,&link){
                    self.error=Some("Не удалось создать QR-код.".to_owned());
                }
            }
            _=>()
        }
        false
    }
    pub(super) fn show(&mut self,root:&egui::Ui,app:&mut App)->bool{
        let Some(proxy)=&self.proxy else{return self.error.as_deref().is_none_or(|text|view::inform(root,text))};
        let status=self.checks.as_mut().and_then(|c|{c.poll();c.results.first().copied()});
        let popup=egui::Popup::is_any_open(root.ctx());
        let mut action=Intent::Stay;
        let w=364f32.min((root.max_rect().width()-20.).max(180.));
        let modal=join::dialog(root,"incoming-proxy").show(root.ctx(),|ui|{
            ui.set_width(w);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let header=ui.allocate_exact_size(vec2(w,48.),Sense::hover()).0;
            join::heading(ui,header,tr("lng_proxy_box_table_title","Прокси-сервер"));
            if form::close_button(ui,header){action=Intent::Close;}
            if proxy.kind!=Kind::Web && proxy.link(true).is_some(){
                let hit=view::dots(ui,Rect::from_min_size(header.right_top()-vec2(88.,0.),vec2(40.,48.)),true);
                egui::Popup::menu(&hit)
                    .anchor(hit.rect.translate(vec2(0.,-3.)))
                    .align(egui::RectAlign::BOTTOM_END)
                    .width(186.)
                    .style(history_menu::menu_style)
                    .frame(history_menu::history_popup_frame().inner_margin(egui::Margin::symmetric(0,6)))
                    .show(|ui|{
                        ui.set_width(186.);
                        ui.spacing_mut().item_spacing=Vec2::ZERO;
                        let share=assets::load_adaptive_mask(ui.ctx(),"menu/share",resource!("menu/share"));
                        let qr=assets::load_adaptive_mask(ui.ctx(),"menu/qr_code",resource!("menu/qr_code"));
                        if chats::menu_row(ui,Some(&share),tr("lng_proxy_edit_share","Поделиться"),color("windowFg")).clicked(){action=Intent::Share;ui.close();}
                        if chats::menu_row(ui,Some(&qr),tr("lng_group_invite_context_qr","Получить QR-код"),color("windowFg")).clicked(){action=Intent::Qr;ui.close();}
                    });
            }
            crate::ui::scroll::vertical(ui,"incoming-proxy-table",false)
                .max_height((root.max_rect().height()-139.).max(45.)).auto_shrink([false,true])
                .show(ui,|ui|{
                    ui.set_width(w);
                    ui.add_space(4.);
                    if table(ui,proxy,status){action=Intent::Check;}
                    ui.add_space(4.);
                });
            let footer=ui.allocate_exact_size(vec2(w,71.),Sense::hover()).0;
            let b=Rect::from_min_size(footer.min+vec2(22.,11.),vec2(w-44.,38.));
            let hit=ui.interact(b,ui.scope_id().with("connect"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(b,19.,color(if hit.is_pointer_button_down_on(){"activeButtonBgRipple"}else if hit.hovered(){"activeButtonBgOver"}else{"activeButtonBg"}));
            ui.painter().text(b.center(),Align2::CENTER_CENTER,tr("lng_proxy_box_table_button","Подключить прокси"),semibold(13.),color("activeButtonFg"));
            if hit.clicked()||(!popup&&!self.warning&&self.error.is_none()&&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter))){action=Intent::Connect;}
        });
        if let Some(error)=&self.error {
            if view::inform(root,error){self.error=None;}
            return false
        }
        if self.warning{
            match form::confirm(root,"proxy-ip",tr("lng_proxy_check_ip_warning_title","Предупреждение"),
                tr("lng_proxy_check_ip_warning","При проверке администратору прокси-сервера станет известен Ваш IP-адрес."),
                tr("lng_proxy_check_ip_proceed","Продолжить"),false,false,None){
                Decision::Cancel=>self.warning=false,
                Decision::Ok=>return self.decide(app,Intent::ConfirmCheck,root),
                Decision::Stay=>(),
            }
            return false
        }
        if let Some((text,at))=&self.notice&&at.elapsed()<Duration::from_millis(1500){
            view::notice(root,text);
            root.ctx().request_repaint_after(Duration::from_millis(100));
        }
        (!popup&&modal.should_close())||self.decide(app,action,root)
    }
}

fn table(ui:&mut egui::Ui,proxy:&Proxy,status:Option<Status>)->bool{
    let width=ui.available_width()-48.;
    let mut cells=vec![(tr("lng_proxy_box_server","Сервер"),if proxy.kind==Kind::Web{proxy.endpoint()}else{proxy.host().to_owned()},color("windowFg"),false)];
    if proxy.kind!=Kind::Web{cells.push((tr("lng_proxy_box_port","Порт"),proxy.port().to_string(),color("windowFg"),false));}
    if proxy.kind==Kind::Socks5{
        if !proxy.username().is_empty(){cells.push((tr("lng_proxy_box_username","Имя пользователя"),proxy.username().to_owned(),color("windowFg"),false));}
        if !proxy.password().is_empty(){cells.push((tr("lng_proxy_box_password","Пароль"),proxy.password().to_owned(),color("windowFg"),false));}
    }else{
        cells.push((tr("lng_proxy_box_secret","Ключ"),proxy.password().to_owned(),color("windowFg"),false));
    }
    if proxy.kind!=Kind::Web{
        let (text,fg)=match status{
            Some(Status::Pending)=>(tr("lng_proxy_box_table_checking","Проверка…").into(),"windowSubTextFg"),
            Some(Status::Available(time))=>(tr("lng_proxy_box_table_available","Доступен (пинг {ping} мс)").replace("{ping}",&time.as_millis().to_string()),"boxTextFgGood"),
            Some(_)=>(tr("lng_proxy_box_table_unavailable","Недоступен").into(),"boxTextFgError"),
            None=>(tr("lng_proxy_box_check_status","Проверить").into(),"windowActiveTextFg"),
        };
        cells.push((tr("lng_proxy_box_status","Статус"),text,color(fg),true));
    }
    let edge=egui::Stroke::new(1.,color("inputBorderFg"));
    let width_label=cells.iter().map(|(name,_,_,_)|ui.painter().layout_no_wrap(name.to_string(),semibold(12.),Color32::WHITE).size().x+26.)
        .fold(91.,f32::max).min(width*0.5);
    let start=ui.cursor().min+vec2(24.,0.);
    let mut check=false;
    for (i,(name,value,fg,is_status)) in cells.into_iter().enumerate(){
        let label=ui.painter().layout(name.into(),semibold(12.),color("windowFg"),width_label-26.);
        let font=if is_status{FontId::proportional(12.)}else{FontId::monospace(if value.len()>20{10.}else{12.})};
        let mut job=egui::text::LayoutJob::simple(value.clone(),font,fg,width-width_label-26.);
        job.wrap.break_anywhere=!is_status;
        job.wrap.max_rows=7;
        let text=ui.painter().layout_job(job);
        let height=(text.size().y+18.).max(label.size().y+20.);
        let row=ui.allocate_exact_size(vec2(width+48.,height),Sense::hover()).0.shrink2(vec2(24.,0.));
        let left=Rect::from_min_size(row.min,vec2(width_label,height));
        let mut corners=egui::CornerRadius::ZERO;
        if i==0{corners.nw=6;}else{ui.painter().hline(row.x_range(),row.top(),edge);}
        if is_status&&proxy.kind==Kind::Socks5{corners.sw=6;}
        ui.painter().rect_filled(left,corners,color("windowBgOver"));
        ui.painter().vline(left.right(),row.y_range(),edge);
        ui.painter().galley(left.min+vec2(13.,10.),label,color("windowFg"));
        let at=left.right_top()+vec2(13.,9.);
        if !is_status||status.is_none(){
            let hit=ui.interact(Rect::from_min_size(at,text.size()),ui.scope_id().with(("proxy-cell",i)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.clicked(){
                if is_status{check=true;}else{ui.ctx().copy_text(value);}
            }
            if is_status&&hit.hovered(){ui.painter().hline(hit.rect.x_range(),hit.rect.bottom(),(1.,fg));}
        }
        ui.painter().galley(at,text,fg);
    }
    if proxy.kind.uses_secret(){
        let warning=if proxy.kind==Kind::Web{
            tr("lng_proxy_web_warning","Пока Вы подключены, этот WEB-прокси запускает в фоновом режиме страницу его владельца. Используйте его, только если доверяете владельцу. В списке чатов может появиться спонсорский канал.")
        }else{
            tr("lng_proxy_sponsor_warning","При использовании этого прокси в списке чатов может появиться спонсорский канал. Это не даёт доступа к Вашей переписке в Telegram.")
        };
        let mut job=egui::text::LayoutJob::simple(warning.into(),FontId::proportional(11.),color("windowBoldFg"),width-26.);
        job.halign=egui::Align::Center;
        let text=ui.painter().layout_job(job);
        let row=ui.allocate_exact_size(vec2(width+48.,text.size().y+16.),Sense::hover()).0.shrink2(vec2(24.,0.));
        ui.painter().hline(row.x_range(),row.top(),edge);
        ui.painter().galley(row.center_top()+vec2(0.,8.),text,color("windowBoldFg"));
    }
    ui.painter().rect_stroke(Rect::from_min_max(start,egui::pos2(start.x+width,ui.cursor().top())),6.,edge,egui::StrokeKind::Inside);
    check
}

#[cfg(test)]
mod tests{
    use super::*;
    use egui::{Event,Modifiers,Key,PointerButton,Pos2};
    const EXAMPLE:&str="tg://socks?server=192.0.2.11&port=1080";
    fn frame(ctx:&egui::Context,app:&mut App,events:Vec<Event>)->Vec<(String,Pos2)>{
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(802.,632.))),events,..Default::default()},|root|{
            overlay(root,app);
            crate::ui::peer_qr::overlay(root,app);
        });
        out.textures_delta.clear();
        out.shapes.iter().filter_map(|s|match &s.shape{
            egui::Shape::Text(t)=>Some((t.galley.job.text.clone(),t.pos+vec2(3.,7.))),_=>None
        }).collect()
    }
    fn pos(ctx:&egui::Context,app:&mut App,label:&str)->Pos2{
        frame(ctx,app,vec![]);
        let rows=frame(ctx,app,vec![]);
        rows.iter().find(|r|r.0==label).unwrap_or_else(||panic!("missing {label} in {rows:?}")).1
    }
    fn click(ctx:&egui::Context,app:&mut App,p:Pos2,button:PointerButton){
        for pressed in [true,false]{
            frame(ctx,app,vec![Event::PointerMoved(p),Event::PointerButton{pos:p,button,pressed,modifiers:Modifiers::NONE}]);
        }
    }
    fn key(ctx:&egui::Context,app:&mut App,key:Key){
        for pressed in [true,false]{
            frame(ctx,app,vec![Event::Key{key,physical_key:None,pressed,repeat:false,modifiers:Modifiers::NONE}]);
        }
    }
    #[test]
    fn proxy_preview_never_checks_ip_or_changes_route_on_open_or_cancel(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        crate::ui::open_protocol(&mut app,EXAMPLE);
        pos(&ctx,&mut app,"192.0.2.11");
        let check=pos(&ctx,&mut app,"Проверить");
        click(&ctx,&mut app,check,PointerButton::Secondary);
        assert!(!app.connection_ui.as_ref().unwrap().offer.as_ref().unwrap().warning);
        click(&ctx,&mut app,check,PointerButton::Primary);
        pos(&ctx,&mut app,"Предупреждение");
        key(&ctx,&mut app,Key::Escape);
        let offer=app.connection_ui.as_ref().unwrap().offer.as_ref().unwrap();
        assert!(!offer.warning&&offer.checks.is_none());
        assert!(!app.settings.proxy_check_ip_warning_shown);
        assert!(app.settings.connection.is_default());
        key(&ctx,&mut app,Key::Escape);
        assert!(app.connection_ui.is_none());
        assert!(app.settings.connection.is_default());
    }
    #[test]
    fn only_connect_commits_and_repeated_links_do_not_duplicate_entries(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        assert!(app.session_path().is_none()&&app.worker.is_none());
        offer(&mut app,EXAMPLE);
        let connect=pos(&ctx,&mut app,"Подключить прокси");
        click(&ctx,&mut app,connect,PointerButton::Secondary);
        assert!(app.settings.connection.is_default());
        click(&ctx,&mut app,connect,PointerButton::Primary);
        assert!(app.connection_ui.is_none());
        assert_eq!(app.settings.connection.preferences().unwrap().active().unwrap().host(),"192.0.2.11");
        offer(&mut app,EXAMPLE);
        pos(&ctx,&mut app,"Подключить прокси");
        key(&ctx,&mut app,Key::Enter);
        assert!(app.connection_ui.is_none());
        assert_eq!(app.settings.connection.preferences().unwrap().list.len(),1);
    }
    #[test]
    fn web_proxy_hides_probe_and_invalid_link_does_not_offer_connect(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        offer(&mut app,"tg://webproxy?server=example.org&secret=00112233445566778899aabbccddeeff");
        pos(&ctx,&mut app,"Подключить прокси");
        let rows=frame(&ctx,&mut app,vec![]);
        assert!(rows.iter().all(|r|!matches!(r.0.as_str(),"Проверить"|"Порт"|"Статус")));
        key(&ctx,&mut app,Key::Escape);
        offer(&mut app,"tg://proxy?server=example.org&port=443&secret=X");
        pos(&ctx,&mut app,"ОК");
        let rows=frame(&ctx,&mut app,vec![]);
        assert!(rows.iter().all(|r|r.0!="Подключить прокси"));
        key(&ctx,&mut app,Key::Escape);
        assert!(app.connection_ui.is_none()&&app.settings.connection.is_default());
    }
    #[test]
    fn closing_qr_returns_to_the_uncommitted_proxy(){
        let ctx=egui::Context::default();
        let mut app=App::isolated(&ctx);
        app.screen=crate::app::Screen::Login;
        offer(&mut app,EXAMPLE);
        let p=pos(&ctx,&mut app,"Прокси-сервер")+vec2(269.,4.);
        click(&ctx,&mut app,p,PointerButton::Primary);
        let qr=pos(&ctx,&mut app,"Получить QR-код");
        click(&ctx,&mut app,qr,PointerButton::Primary);
        frame(&ctx,&mut app,vec![]);
        assert!(app.peer_qr.is_some()&&app.connection_ui.is_some());
        key(&ctx,&mut app,Key::Escape);
        assert!(app.peer_qr.is_none());
        pos(&ctx,&mut app,"Подключить прокси");
        assert!(app.settings.connection.is_default());
    }
}
