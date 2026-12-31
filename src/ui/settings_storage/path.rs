//! DownloadPathBox keeps a draft. Cancelling the native folder chooser must
//! preserve the radio selection, and Escape never commits a draft.
use super::*;
use crate::{config::DownloadFolder,ui::settings_connection::view::draw_radio};
use std::path::PathBuf;

pub(super) struct Draft {
    folder: DownloadFolder,
    chooser: Option<mpsc::Receiver<Option<PathBuf>>>,
}
impl Draft {
    fn edit(&mut self,context:&egui::Context,initial:&DownloadFolder){
        let (tx,rx)=mpsc::channel();
        let path=if let DownloadFolder::Custom(path)=initial {Some(path.clone())}else{None};
        let ctx=context.clone();
        let title=tr("lng_download_path_choose","Выберите путь для сохранения");
        self.chooser=Some(rx);
        std::thread::spawn(move||{
            let mut picker=rfd::FileDialog::new().set_title(title);
            if let Some(dir)=path.filter(|dir|dir.is_dir()){
                picker=picker.set_directory(dir);
            }
            let _=tx.send(picker.pick_folder());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(chooser)=&self.chooser else{return;};
        match chooser.try_recv() {
            Err(mpsc::TryRecvError::Empty)=>return,
            Ok(Some(path)) if path.is_absolute()=>self.folder=DownloadFolder::Custom(path),
            _=>(),
        }
        self.chooser=None;
    }
}

pub(super) fn row(ui:&mut egui::Ui,app:&mut App){
    let prefs=&app.settings.downloads;
    if prefs.ask{return;}
    let label=match &prefs.folder{
        DownloadFolder::Default if can_use_default()=>tr("lng_download_path_default","По умолчанию").to_owned(),
        DownloadFolder::Temporary|DownloadFolder::Default=>tr("lng_download_path_temp","Временная папка").to_owned(),
        DownloadFolder::Custom(path)=>format!("{}\\",path.to_string_lossy().trim_end_matches(['\\','/'])),
    };
    if appearance::source_settings_row(ui,icon!("menu/show_in_folder"),tr("lng_download_path","Путь для сохранения"),Some(&label),true).clicked() {
        let folder=match &prefs.folder {
            DownloadFolder::Default if !can_use_default()=>DownloadFolder::Temporary,
            f=>f.clone()
        };
        app.storage_ui.path=Some(Draft{folder,chooser:None});
    }
}

fn can_use_default()->bool {
    static DEFAULT:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *DEFAULT.get_or_init(||DownloadFolder::Default.directory().is_some())
}

fn body(ui:&mut egui::Ui,draft:&mut Draft,initial:&DownloadFolder,default:bool)->(bool,bool){
    let custom=matches!(&draft.folder,DownloadFolder::Custom(_));
    let height=224.-if default{0.}else{42.}+if custom{28.}else{0.};
    ui.spacing_mut().item_spacing=Vec2::ZERO;
    ui.set_width(364.);
    let (r,_)=ui.allocate_exact_size(vec2(364.,height),Sense::hover());
    join::heading(ui,r,tr("lng_download_path_header","Выберите путь для сохранения"));
    let labels=[
        tr("lng_download_path_default_radio","Папка Telegram в «Загрузках» системы"),
        tr("lng_download_path_temp_radio","Временная папка (создать на время сеанса)"),
        tr("lng_download_path_dir_radio","Постоянная папка (выбрать)"),
    ];
    let current=match &draft.folder{
        DownloadFolder::Default=>0,DownloadFolder::Temporary=>1,DownloadFolder::Custom(_)=>2,
    };
    let mut y=r.top()+67.;
    for (i,&label) in labels.iter().enumerate().skip(usize::from(!default)) {
        let center=pos2(r.left()+35.,y);
        let width=ui.painter().layout_no_wrap(label.to_owned(),FontId::proportional(13.),color("windowFg")).size().x;
        let hit=ui.interact(Rect::from_min_max(pos2(r.left()+24.,y-11.),pos2((r.left()+58.+width).min(r.right()),y+11.)),ui.scope_id().with(("download-path-radio",i)),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        hit.widget_info(||egui::WidgetInfo::selected(egui::Role::RadioButton,ui.is_enabled(),current==i,label));
        draw_radio(ui,&hit,center,current==i,ui.is_enabled());
        ui.painter().with_clip_rect(r).text(pos2(r.left()+58.,y),Align2::LEFT_CENTER,label,FontId::proportional(13.),color("windowFg"));
        if hit.clicked()&&current!=i {
            match i{
                0=>draft.folder=DownloadFolder::Default,
                1=>draft.folder=DownloadFolder::Temporary,
                _=>draft.edit(ui.ctx(),initial),
            }
        }
        y+=42.;
    }
    if let DownloadFolder::Custom(path)=&draft.folder {
        let font=FontId::proportional(13.);
        let label=crate::ui::chats::ellipsize(ui,&path.to_string_lossy(),font.clone(),r.width()-82.);
        let rect=ui.painter().text(pos2(r.left()+58.,y-12.),Align2::LEFT_CENTER,label,font,color("windowActiveTextFg"));
        let hit=ui.interact(rect,ui.scope_id().with("custom-path"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered(){ui.painter().hline(rect.x_range(),rect.bottom()-2.,(1.,color("windowActiveTextFg")));}
        if hit.clicked(){draft.edit(ui.ctx(),initial);}
    }
    join::footer(ui,r,tr("lng_connection_save","Сохранить"),draft.chooser.is_none())
}

pub(super) fn overlay(root:&egui::Ui, app:&mut App){
    let Some(draft)=&mut app.storage_ui.path else{return;};
    draft.poll();
    let modal=join::dialog(root,"advanced-download-path").show(root.ctx(),|ui|{
        if draft.chooser.is_some(){ui.disable();}
        body(ui,draft,&app.settings.downloads.folder,can_use_default())
    });
    let (save,cancel)=modal.inner;
    if draft.chooser.is_none() && (save||cancel||modal.should_close()){
        if save{
            app.settings.downloads.folder=draft.folder.clone();
            app.settings_save_after=Some(Instant::now());
        }
        app.storage_ui.path=None;
    }
}
