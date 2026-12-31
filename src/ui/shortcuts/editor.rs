//! Settings::Shortcuts groups keyboard bindings by command. Changes displace
//! other assignments immediately but remain reversible in the open section.
use super::*;
use crate::ui::{appearance, assets, chats, history_menu, settings_search, style, theme::color};
use egui::{Align2, FontId, Sense, Vec2};

pub(super) fn display(key: &str) -> String {
    let (prefix, last) = key.rsplit_once('+').map_or(("",key),|(_,last)| (&key[..key.len()-last.len()],last));
    let label = match last {
        "PageUp" => "PgUp", "PageDown" => "PgDown",
        "Escape" => "Esc", "Insert" => "Ins", "Delete" => "Del",
        "Enter" => "Return", "Space" => "Space",
        "Backslash" => "\\", "Slash" => "/", "OpenBracket" => "[", "CloseBracket" => "]",
        "Comma" => ",", "Period" => ".", "Minus" => "-", "Plus" => "+",
        "Equals" => "=", "Semicolon" => ";", "Quote" => "'", "Backtick" => "`",
        _ => last
    };
    format!("{prefix}{label}")
}

fn normalized(value:&str) -> String {
    value.to_lowercase().replace('ё',"е")
}

fn matches_words(query:&[&str], label:&str, keys:&[(String,bool)]) -> bool {
    if query.is_empty(){return true;}
    let mut text=label.to_owned();
    for (key,_) in keys {
        text.push(' ');
        text.push_str(&display(key));
    }
    let text=normalized(&text);
    query.iter().all(|word|settings_search::words(&text).any(|term|term.starts_with(*word)))
}

impl Editor {
    fn rows(&self, overrides:&Overrides,index:usize)->Vec<(String,bool)> {
        let mut result:Vec<_>=ENTRIES[index].keys(overrides).iter().map(|key|(key.clone(),false)).collect();
        if let Some(removed)=self.displaced.get(&index) {
            for (slot,key) in removed {
                result.insert((*slot).min(result.len()),(key.clone(),true));
            }
        }
        result
    }

    pub(super) fn assign(&mut self, overrides:&mut Overrides,index:usize,slot:usize,chosen:Option<String>){
        let rows=self.rows(overrides,index);
        let current=rows.get(slot);
        if current.is_some_and(|(key,off)|!off && Some(key)==chosen.as_ref()){return;}
        let mut all:Vec<_>=(0..ENTRIES.len()).map(|i|self.rows(overrides,i)).collect();
        let previous=current.filter(|(_,off)|!*off).map(|(key,_)|key.clone());
        if slot<all[index].len(){all[index].remove(slot);}
        if let Some(key)=&chosen {
            let target_slot=slot.min(all[index].len());
            all[index].insert(target_slot,(key.clone(),false));
            let mut at=0usize;
            all[index].retain(|(k,_)|{
                let keep=k!=key||at==slot;
                at+=1;
                keep
            });
        }
        for (i,entries) in all.iter_mut().enumerate(){
            if i==index {continue;}
            for (key,off) in entries.iter_mut(){
                if Some(&*key)==chosen.as_ref(){*off=true;}
                else if *off && Some(&*key)==previous.as_ref(){*off=false;}
            }
        }
        self.displaced.clear();
        for (i, rows) in all.into_iter().enumerate(){
            let mut active=vec![];
            for (slot,(key,off)) in rows.into_iter().enumerate() {
                if off {self.displaced.entry(i).or_default().push((slot,key));}
                else {active.push(key);}
            }
            set_keys(overrides,&ENTRIES[i],active);
        }
    }
}

pub(crate) fn pinned_search(ui:&mut egui::Ui,fresh:bool)->f32 {
    let id=state_id().with("input");
    let mut state=if fresh{Editor::default()}else{ui.data(|d|d.get_temp::<Editor>(state_id())).unwrap_or_default()};
    let result=settings_search::search_field(ui,&mut state.query,id);
    ui.data_mut(|d|d.insert_temp(state_id(),state));
    result
}

fn add_another(response:&egui::Response)->bool {
    let ctx=&response.ctx;
    let id=response.id.with("shortcut-add");
    let Some(at)=history_menu::context_anchor(response,id) else {return false;};
    let bounds=ctx.content_rect();
    let width=161_f32.min(bounds.width());
    let x=if at.x+width+5.<=bounds.right(){at.x+5.}else{at.x-width-5.};
    let pos=egui::pos2(x.max(bounds.left()),at.y.min(bounds.bottom()-44.).max(bounds.top()));
    let mut add=false;
    egui::Popup::context_menu(response).id(id).at_position(pos)
        .align_alternatives(&[]).frame(history_menu::history_popup_frame()).style(history_menu::menu_style)
        .show(|ui|{
            ui.set_width(width);
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let icon=assets::load_adaptive_mask(ui.ctx(),"shortcuts-add",crate::ui::channel_tools::resource!("menu/topics"));
            let button=chats::menu_row_with_padding(ui,Some(&icon),"Добавить ещё",color("windowFg"),13.);
            if button.clicked()||button.secondary_clicked(){add=true;ui.close();}
        });
    add
}

fn special_label(ui:&egui::Ui,rect:egui::Rect,pending:bool,key:&str){
    let font=if pending{style::italic_font(14.)}else{FontId::proportional(14.)};
    let ink=color(if pending{"boxTextFgGood"}else{"attentionButtonFg"});
    let right=ui.painter().text(rect.right_center()+egui::vec2(-23.,1.),Align2::RIGHT_CENTER,
        if pending{"Ввод…"}else{key},font,ink);
    if !pending { ui.painter().hline(right.x_range(),right.center().y,egui::Stroke::new(1.,ink)); }
}

pub(crate) fn editor(ui:&mut egui::Ui,app:&mut RAyugramApp){
    let mut state=ui.data(|d|d.get_temp::<Editor>(state_id())).unwrap_or_default();
    let search=normalized(&state.query);
    let words=settings_search::words(&search).collect::<Vec<_>>();
    let mut found=false;
    let reset=crate::ui::language::key_text("lng_shortcuts_reset","Сбросить настройки");
    if !app.settings.shortcuts.is_empty() && matches_words(&words,&reset,&[]) {
        found=true;
        appearance::divider_bar(ui);
        ui.add_space(6.);
        if appearance::no_icon_settings_row(ui,&reset,None,true).clicked(){
            app.settings.shortcuts.clear();
            state.recording=None;
            state.displaced.clear();
            save(app);
        }
        ui.add_space(6.);
        appearance::divider_bar(ui);
    }
    ui.add_space(6.);
    let menu=egui::Popup::is_any_open(ui.ctx());
    let mut start=None;
    for (i,entry) in ENTRIES.iter().enumerate(){
        let keys=state.rows(&app.settings.shortcuts,i);
        if !matches_words(&words,&entry.label,&keys){continue;}
        if words.is_empty()&&entry.action.begins_section(){appearance::section_divider(ui);}
        found=true;
        let count=keys.len()+usize::from(keys.is_empty()||state.recording==Some((i,keys.len())));
        for slot in 0..count{
            let pending=state.recording==Some((i,slot));
            let (key,removed)=keys.get(slot).map_or((String::new(),false),|(key,removed)|(display(key),*removed));
            let special=pending||removed;
            let response=appearance::no_icon_settings_row(ui,&entry.label,(!special).then_some(key.as_str()),true);
            if special{special_label(ui,response.rect,pending,&key);}
            if response.clicked()&&!menu {start=Some((i,slot));}
            if add_another(&response){start=Some((i,keys.len()));}
        }
    }
    if let Some(recording)=start{
        state.recording=Some(recording);
        ui.memory_mut(|m|m.surrender_focus(state_id().with("input")));
        ui.ctx().request_repaint();
    }
    if !found {
        let (row,_)=ui.allocate_exact_size(egui::vec2(ui.available_width(),82.),Sense::hover());
        ui.painter().text(row.center(),Align2::CENTER_CENTER,"Нет результатов",FontId::proportional(13.),color("windowSubTextFg"));
    }
    ui.data_mut(|d|d.insert_temp(state_id(),state));
}

#[cfg(test)]
#[test]
fn shortcut_context_menu_accepts_both_buttons_once() {
    for button in [egui::PointerButton::Primary,egui::PointerButton::Secondary] {
        let ctx=egui::Context::default();
        let _app=RAyugramApp::isolated(&ctx);
        let mut count=0;
        history_menu::exercise_context_menu(&ctx,"Добавить ещё",button,|r|{
            if add_another(r) { count+=1; }
        });
        assert_eq!(count,1);
    }
}
