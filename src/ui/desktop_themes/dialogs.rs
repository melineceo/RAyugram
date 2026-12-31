use super::{App,Key,Theme,Package,Pending,Request,apply,request,editor,cards};
use crate::{ui::{appearance,theme::{self,ROLES,color,semibold,picker},channel_settings::modal_footer_button as footer_button,window},telegram::themes::{Publish,valid_slug}};
use eframe::egui::{self,Ui,Vec2,Rect,Align2,Color32,FontId,Sense,Id,vec2,pos2};
use std::sync::{Arc,mpsc};
use anyhow::Context;
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum FileAction {Create,Import,Export,Background}
enum FileResult{Package(Package),Image(Arc<image::RgbaImage>),Exported}
pub(super) struct FileTask(mpsc::Receiver<anyhow::Result<Option<FileResult>>>);
pub(super) enum Dialog {
    Create(Option<Theme>),
    Color(usize,Box<picker::Editor>),
    Preview(Theme,Package),
    Mobile(Theme),
    Delete(Theme),
    Discard,
    Save(Box<Form>),
}
pub(super) struct Form{
    original:Option<Key>,
    title:String,
    slug:String,
    package:Package,
    image:Option<egui::TextureHandle>,
    format:String,
    focus:bool,
    error:Option<&'static str>,
}
fn generated(accent:Color32,random:u128)->String {
    let name=theme::THEME_COLORS.iter().min_by_key(|(value,_)|{
        let [_,r,g,b]=value.to_be_bytes();
        let mean=(r as i32+accent.r() as i32)/2;
        let delta=|a:u8,b:u8|(a as i32-b as i32).pow(2);
        (((512+mean)*delta(r,accent.r()))>>8)+4*delta(g,accent.g())+(((767-mean)*delta(b,accent.b()))>>8)
    }).expect("theme name data").1;
    let seed=(random>>1) as usize;
    if random&1==0 {format!("{} {name}",theme::THEME_ADJECTIVES[seed%theme::THEME_ADJECTIVES.len()])}
    else{format!("{name} {}",theme::THEME_NOUNS[seed%theme::THEME_NOUNS.len()])}
}
fn slug()->String{
    let chars=b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    uuid::Uuid::new_v4().as_bytes().iter().map(|&v|chars[v as usize%chars.len()] as char).collect()
}
impl Form {
    fn refresh(&mut self,ctx:&egui::Context){
        self.image=self.package.wallpaper.as_ref().map(|img|{
            let buf=image::imageops::thumbnail(img.as_ref(),80,80);
            ctx.load_texture("theme-background",egui::ColorImage::from_rgba_unmultiplied([80,80],buf.as_raw()),egui::TextureOptions::LINEAR)
        });
        match self.package.background(){
            Ok(Some((path,bytes)))=>{
                let size=bytes.len();
                let format=if path.ends_with("png"){"PNG"}else{"JPEG"};
                let display=if size<1024{format!("{size} Б")}else{format!("{:.1} КБ",size as f32/1024.)};
                self.format=format!("Сохранено в {format}, {display}");
            }
            Ok(None)=>self.format.clear(),
            Err(e)=>self.format=e.to_string(),
        }
    }
    fn publish(&mut self)->anyhow::Result<Publish>{
        self.error=None;
        let title=self.title.trim().to_owned();
        let slug=self.slug.trim().to_owned();
        if title.is_empty(){self.error=Some("Название темы");anyhow::bail!("Укажите название темы");}
        if !valid_slug(&slug){self.error=Some("Ссылка");anyhow::bail!("Проверьте ссылку на тему");}
        Ok(Publish{original:self.original,title,slug,bytes:self.package.archive()?})
    }
}
pub(super) fn save(app:&mut App,original:Option<Theme>){
    let Some(e)=&app.themes.editor else{return};
    let mut form=Form{original:original.as_ref().map(|t|t.key),
        title:original.as_ref().map(|t|t.title.clone()).filter(|s|!s.is_empty())
            .unwrap_or_else(||generated(e.package.color("windowBgActive"),uuid::Uuid::new_v4().as_u128())),
        slug:original.map(|t|t.slug).filter(|s|!s.is_empty()).unwrap_or_else(slug),
        package:e.package.clone(),image:None,format:String::new(),focus:true,error:None};
    form.refresh(&app.context);
    app.themes.dialog=Some(Dialog::Save(Box::new(form)));
}

pub(super) fn file(app:&mut App,op:FileAction){
    if app.themes.file.is_some(){return;}
    let (send,receive)=mpsc::channel();
    let ctx=app.context.clone();
    let package=app.themes.editor.as_ref().map(|e|e.package.clone());
    app.themes.file=Some(FileTask(receive));
    std::thread::spawn(move||{
        let result=(||->anyhow::Result<_>{
            let dialog=rfd::FileDialog::new();
            match op{
                FileAction::Create|FileAction::Import=>{
                    let Some(path)=dialog.set_title("Импортировать тему")
                        .add_filter("Тема или палитра",&["tdesktop-theme","tdesktop-palette","palette"]).pick_file()else{return Ok(None)};
                    Ok(Some(FileResult::Package(Package::from_file(&path)?)))
                }
                FileAction::Export=>{
                    let Some(path)=dialog.set_title("Сохранить файл темы").set_file_name("theme.tdesktop-theme")
                        .add_filter("Тема",&["tdesktop-theme"]).save_file() else{return Ok(None)};
                    let bytes=package.context("Редактор закрыт")?.archive()?;
                    crate::storage::atomic::write_atomic(&path,&bytes)?;
                    Ok(Some(FileResult::Exported))
                }
                FileAction::Background=>{
                    let Some(path)=dialog.set_title("Выберите фоновое изображение")
                        .add_filter("Изображение",&["jpg","jpeg","png"]).pick_file() else{return Ok(None)};
                    Ok(Some(FileResult::Image(crate::telegram::wallpapers::render::imported(&path)?)))
                }
            }
        })();
        let _=send.send(result);ctx.request_repaint();
    });
}
fn poll(app:&mut App){
    let Some(job)=&app.themes.file else{return};
    let result=match job.0.try_recv(){
        Ok(r)=>r,
        Err(mpsc::TryRecvError::Empty)=>return,
        Err(mpsc::TryRecvError::Disconnected)=>Err(anyhow::anyhow!("Не удалось открыть файл.")),
    };
    app.themes.file=None;
    match result{
        Err(e)=>app.themes.message=Some(e.to_string()),
        Ok(None)=>{}
        Ok(Some(FileResult::Package(p)))=>{
            if matches!(app.themes.dialog,Some(Dialog::Create(_))){
                if let Some(Dialog::Create(original))=app.themes.dialog.take(){editor::begin(app,original,Some(p));}
            }else if app.themes.editor.is_some(){editor::import(app,p);}
        }
        Ok(Some(FileResult::Image(image)))=>{
            if let Some(Dialog::Save(form))=app.themes.dialog.as_mut(){form.package.wallpaper=Some(image);form.refresh(&app.context);}
        }
        Ok(Some(FileResult::Exported))=>app.themes.message=Some("Тема экспортирована.".to_owned()),
    }
}

#[derive(PartialEq,Eq,Clone,Copy)]
enum Choice{Accept,Cancel,File}
fn modal(root:&Ui,tag:&'static str,width:f32,offset:Vec2,content:impl FnOnce(&mut Ui)->Option<Choice>)->Option<Choice>{
    let ctx=root.ctx();
    let id=Id::unique(tag);
    let dialog=egui::Modal::new(id).area(egui::Modal::default_area(id)
        .anchor(Align2::CENTER_CENTER,window::dialog_offset(ctx)+offset).fade_in(crate::ui::power::effective(ctx).interface))
        .frame(egui::Frame::new().fill(color("boxBg")).corner_radius(6.))
        .backdrop_color(color("layerBg"))
        .show(ctx,|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            ui.set_width(width.min((root.max_rect().width()-20.).max(160.)));
            content(ui)
        });
    if dialog.should_close(){Some(Choice::Cancel)}else{dialog.inner}
}
fn row(ui:&mut Ui,h:f32)->Rect{ui.allocate_exact_size(vec2(ui.available_width(),h),Sense::hover()).0}
fn title(ui:&mut Ui,text:&str){
    let r=row(ui,48.);
    let text=appearance::elided_text(ui,text,semibold(16.),color("boxTitleFg"),r.width()-48.).0;
    ui.painter().text(r.left_center()+vec2(24.,0.),Align2::LEFT_CENTER,text,semibold(16.),color("boxTitleFg"));
}
fn body(ui:&mut Ui,text:&str,size:f32,fg:Color32,min:f32){
    let galley=ui.painter().layout(text.into(),FontId::proportional(size),fg,(ui.available_width()-48.).max(12.));
    let r=row(ui,min.max(galley.size().y));
    ui.painter().galley(r.min+vec2(24.,0.),galley,fg);
}
fn buttons(ui:&mut Ui,label:&str,cancel:bool,enabled:bool)->Option<Choice>{
    let r=row(ui,54.);
    let (ok,x)=footer_button(ui,r,r.right()-10.,label,enabled);
    if cancel && footer_button(ui,r,x-6.,"Отмена",enabled).0 && enabled{return Some(Choice::Cancel)}
    (enabled && (ok || ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)))).then_some(Choice::Accept)
}
fn note(root:&Ui,text:&str,label:&str,cancel:bool,offset:Vec2)->Option<Choice>{
    modal(root,"theme-confirm",320.,offset,|ui|{
        ui.add_space(18.);body(ui,text,14.,color("boxTextFg"),26.);ui.add_space(8.);
        buttons(ui,label,cancel,true)
    })
}
fn link(ui:&mut Ui,r:Rect,text:&str)->bool{
    let hit=ui.interact(r,ui.scope_id().with(text),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let ink=color("windowActiveTextFg");
    let text=ui.painter().text(r.left_center(),Align2::LEFT_CENTER,text,FontId::proportional(14.),ink);
    if hit.hovered(){ui.painter().hline(text.x_range(),text.bottom()-2.,(1.,ink));}
    hit.clicked()
}
fn create(ui:&mut Ui,existing:Option<&Theme>)->Option<Choice>{
    title(ui,existing.map_or("Создать тему",|t|t.title.as_str()));
    let desc=if existing.is_some(){"По умолчанию версия темы для ПК будет создана"}else{"По умолчанию тема будет создана"};
    ui.add_space(6.);
    body(ui,&format!("{desc} на основе темы и фона, которые Вы используете. Вы также можете загрузить файл с готовой темой или нужными цветами."),13.,color("windowSubTextFg"),104.);
    let r=row(ui,42.).shrink2(vec2(22.,0.));
    if link(ui,r,"Импортировать готовую тему"){return Some(Choice::File);}
    buttons(ui,"Создать",true,true)
}
fn input(ui:&mut Ui,rect:Rect,label:&str,buf:&mut String,limit:usize,invalid:bool)->egui::Response{
    let id=ui.scope_id().with(label);
    let res=ui.put(rect,egui::TextEdit::singleline(buf).id(id).char_limit(limit).frame(egui::Frame::NONE)
        .margin(egui::Margin::symmetric(0,3)).font(FontId::proportional(14.)).desired_width(rect.width()));
    appearance::input_menu::show(&res,buf,limit);
    let fg=color(if invalid{"boxTextFgError"}else if res.has_focus(){"windowActiveTextFg"}else{"shadowFg"});
    ui.painter().hline(rect.x_range(),rect.bottom(),(if res.has_focus(){2.}else{1.},fg));
    res
}
fn form(ui:&mut Ui,f:&mut Form,busy:bool)->Option<Choice>{
    title(ui,"Сохранить тему");
    let mut choose=false;
    let height=(ui.ctx().content_rect().height()-150.).clamp(110.,370.);
    let data=crate::ui::scroll::vertical(ui,"save-theme-fields",false).max_height(height)
      .auto_shrink([false,false]).show(ui,|ui|{
        let r=row(ui,370.);
        let left=r.left()+24.;let w=r.width()-48.;let top=r.top();
        let mut ui=ui.new_child(egui::UiBuilder::new().max_rect(r));
        if busy{ui.disable();}
        ui.painter().text(pos2(left,top+15.),Align2::LEFT_CENTER,"Название темы",FontId::proportional(12.),color("windowActiveTextFg"));
        let title=input(&mut ui,Rect::from_min_size(pos2(left,top+24.),vec2(w,28.)),"Название темы",&mut f.title,128,f.error==Some("Название темы"));
        if std::mem::take(&mut f.focus){title.request_focus();crate::ui::passcode_lock::select_all(&ui,title.id,&f.title);}
        let prefix=ui.painter().text(pos2(left,top+83.),Align2::LEFT_CENTER,"t.me/addtheme/",FontId::proportional(14.),color("windowSubTextFg"));
        input(&mut ui,Rect::from_min_size(pos2(prefix.right(),top+69.),vec2(w-prefix.width(),28.)),"Ссылка",&mut f.slug,64,f.error==Some("Ссылка"));
        ui.painter().hline(prefix.x_range(),top+97.,(1.,color("shadowFg")));
        let info=ui.painter().layout("По этой ссылке можно установить Вашу тему. Когда Вы редактируете тему, она будет обновляться у всех, кто её использует.\n\nМинимальная длина ссылки — 5 символов. Можно использовать символы a-z, 0-9 и подчёркивание.".into(),FontId::proportional(13.),color("windowSubTextFg"),w);
        ui.painter().galley(pos2(left,top+116.),info,color("windowSubTextFg"));
        ui.painter().text(pos2(left,top+251.),Align2::LEFT_CENTER,"Фоновое изображение",semibold(14.),color("windowActiveTextFg"));
        let preview=Rect::from_min_size(pos2(left,top+280.),Vec2::splat(80.));
        ui.painter().rect_filled(preview,4.,color("windowBgOver"));
        if let Some(t)=&f.image{egui::Image::new(t).corner_radius(4.).paint_at(&ui,preview);}
        let x=left+94.;
        ui.painter().text(pos2(x,top+289.),Align2::LEFT_CENTER,&f.format,FontId::proportional(13.),color("windowSubTextFg"));
        choose=link(&mut ui,Rect::from_min_size(pos2(x,top+302.),vec2(w-94.,28.)),"Выбрать файл")
          ||ui.interact(preview,ui.scope_id().with("wallpaper"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        let r=Rect::from_min_size(pos2(x,top+333.),vec2(w-94.,32.));
        let resp=ui.interact(r,ui.scope_id().with("tile"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked(){f.package.tiled=!f.package.tiled;}
        crate::ui::controls::check_with_id(&ui,resp.id,Rect::from_center_size(r.left_center()+vec2(11.,0.),Vec2::splat(22.)),f.package.tiled,resp.hovered());
        ui.painter().text(r.left_center()+vec2(36.,0.),Align2::LEFT_CENTER,"Замостить фон",FontId::proportional(14.),color("windowFg"));
    });
    crate::ui::scroll::overlay(ui,&data,crate::ui::scroll::Kind::Dialogs);
    let choice=buttons(ui,"Сохранить",true,!busy);
    if choose{Some(Choice::File)}else{choice}
}
fn preview(ui:&mut Ui,t:&Theme,p:&Package)->Option<Choice>{
    title(ui,&t.title);
    let r=row(ui,240.);
    ui.painter().rect_filled(r,0.,p.color("windowBgOver"));
    if let Some(image)=p.wallpaper.as_deref(){
        let id=ui.scope_id().with(("preview",t.key.id));
        let tex=ui.data_mut(|m|m.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(||{
            let tex=crate::ui::assets::wallpaper_texture(ui.ctx(),"theme-preview",image,egui::TextureOptions::LINEAR);
            ui.data_mut(|m|m.insert_temp(id,tex.clone()));tex
        });
        egui::Image::new(&tex).paint_at(ui,r);
    }
    for (i,(title,bg,fg)) in [(&t.title,"msgInBg","historyTextInFg"),(&t.title,"msgOutBg","historyTextOutFg")].into_iter().enumerate(){
        let label=appearance::elided_text(ui,title,FontId::proportional(13.),p.color(fg),r.width()-94.);
        let w=label.1+26.;
        let row=Rect::from_min_size(pos2(if i==0{r.left()+16.}else{r.right()-16.-w},r.bottom()-100.+i as f32*44.),vec2(w,36.));
        ui.painter().rect_filled(row,14.,p.color(bg));
        ui.painter().text(row.center(),Align2::CENTER_CENTER,label.0,FontId::proportional(13.),p.color(fg));
    }
    buttons(ui,"Применить",true,true)
}
pub(crate) fn overlay(root:&Ui,app:&mut App){
    poll(app);
    let offset=if app.themes.editing(){vec2(-((root.max_rect().width()-390.).max(0.)/2.).min(190.),0.)}else{Vec2::ZERO};
    if let Some(e)=app.themes.message.as_deref(){
        if note(root,e,"ОК",false,offset).is_some(){app.themes.message=None;}
        return;
    }
    let Some(mut dialog)=app.themes.dialog.take() else{return};
    let busy=app.themes.busy(Pending::Publish);
    let choice=match &mut dialog{
        Dialog::Create(t)=>modal(root,"theme-create",320.,offset,|ui|create(ui,t.as_ref())),
        Dialog::Mobile(t)=>note(root,&t.title,"Применить",true,offset),
        Dialog::Discard=>note(root,"Закрыть редактор темы? Внесённые изменения не будут сохранены.","Закрыть",true,offset),
        Dialog::Delete(_)=>note(root,"Вы действительно хотите удалить эту тему?","Удалить",true,offset),
        Dialog::Preview(t,p)=>modal(root,"theme-preview",364.,offset,|ui|preview(ui,t,p)),
        Dialog::Save(f)=>modal(root,"theme-save",364.,offset,|ui|form(ui,f,busy)),
        Dialog::Color(row,picker)=>{
            let (name,index,_,_)=ROLES[*row];
            let result=picker.show(root.ctx(),Id::unique(("theme-color",index)),name,offset);
            if let Some(Some(color))=result && let Some(e)=app.themes.editor.as_mut() && e.package.colors[index]!=color {
                e.package.colors[index]=color;e.changed=true;
                editor::preview(app);
            }
            result.map(|_|Choice::Cancel)
        }
    };
    if busy||app.themes.file.is_some(){app.themes.dialog=Some(dialog);return;}
    match choice{
        None=>app.themes.dialog=Some(dialog),
        Some(Choice::Cancel)=>{}
        Some(Choice::File)=>{
            let op=if matches!(dialog,Dialog::Save(_)){FileAction::Background}else{FileAction::Create};
            app.themes.dialog=Some(dialog);
            file(app,op);
        }
        Some(Choice::Accept)=>match dialog{
            Dialog::Create(t)=>editor::begin(app,t,None),
            Dialog::Discard=>editor::close(app),
            Dialog::Delete(t)=>{
                if app.themes.editing() && app.themes.selection(&app.settings).cloud==t.key.id{editor::close(app);}
                if t.key.id==0{app.set_embedded_theme(app.settings.embedded_theme);}
                else{request(app,Pending::Remove,Request::Unsave(t.key));}
            }
            Dialog::Mobile(t)=>cards::request_mobile(app,&t),
            Dialog::Preview(t,p)=>if let Err(e)=apply(app,Some(&t),p,&t.title){app.themes.message=Some(e.to_string());},
            Dialog::Save(mut f)=>{
                match f.publish(){
                    Ok(data)=>{app.themes.publishing=Some(f.package.clone());request(app,Pending::Publish,Request::Publish(data));}
                    Err(e)=>if f.error.is_none(){app.themes.message=Some(e.to_string());}
                }
                app.themes.dialog=Some(Dialog::Save(f));
            }
            Dialog::Color(..)=>{}
        }
    }
}
