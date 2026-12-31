//! StickerSetBox::createPickerPanel, StickerCreatorBox. Choosing media
//! here never populates the chat's outgoing-document slot.
use super::*;
use super::super::{emoji,EmojiSearch,EmojiChoice,grid,Tab};
use crate::{media::{DecodedMedia,sticker_encode::{self as encode,Clip,Upload}},ui::media_view::editor::{Editor,Outcome}};
use std::sync::{Arc,mpsc};
use image::RgbaImage;
mod video;

enum Step{
    Choose,
    Opening(mpsc::Receiver<Result<Option<RgbaImage>,String>>),
    Loading,Image(RgbaImage),
    Editor(Box<Editor>),
    Video(Arc<DecodedMedia>,Box<video::Editor>),
    Review(Source),Encoding(mpsc::Receiver<Result<Upload,String>>,Source),
    Uploading,
}
#[derive(Clone)]
enum Source{Still(Arc<RgbaImage>),Video(Arc<DecodedMedia>,Clip)}
pub(super) struct Picker{
    key:Key,emoji:bool,adapt:bool,tab:Tab,
    pub(in crate::ui::emoji_panel) search:EmojiSearch,
    step:Step,labels:Vec<u32>,expanded:bool,selected:Option<Shelf>,
    texture:Option<(usize,egui::TextureHandle)>,started:Instant,
}
impl Picker{
    pub(super) fn new(app:&mut App,key:Key,emoji:bool,create:bool,adapt:bool)->Option<Self>{
        let step=if create{
            let (tx,rx)=mpsc::channel();
            std::thread::spawn(move||{
                let path=rfd::FileDialog::new().set_title(tr("lng_stickers_create_choose_image","Выберите изображение"))
                    .add_filter(tr("lng_stickers_create_image_filter","Изображения"),&["jpg","jpeg","png","webp","gif"]).pick_file();
                let value=path.map(|path|{
                    std::fs::metadata(&path).ok().filter(|meta|meta.is_file()&&meta.len()<=32*1024*1024)
                        .and_then(|_|std::fs::read(path).ok()).and_then(|bytes|crate::media::decode_image(&bytes))
                        .ok_or_else(||tr("lng_stickers_create_open_failed","Не удалось открыть изображение.").to_owned())
                }).transpose();
                let _=tx.send(value);
            });
            Step::Opening(rx)
        }else{
            app.emoji_panel.request_catalog(app.worker.is_some());
            app.emoji_panel.media.request(Shelf::Installed);
            app.emoji_panel.media.request(Shelf::Recent);
            app.emoji_panel.media.request(Shelf::Favorites);
            Step::Choose
        };
        Some(Self{key,emoji,adapt,tab:if emoji&&!adapt{Tab::Emoji}else{Tab::Stickers},search:Default::default(),
            step,labels:Vec::new(),expanded:false,selected:None,texture:None,started:Instant::now()})
    }
    pub(super) fn media(&mut self,media:Arc<DecodedMedia>){
        if !matches!(self.step,Step::Loading){return;}
        if media.frames.len()==1{self.step=Step::Image(media.frames[0].clone());}
        else{self.step=Step::Video(media.clone(),Box::new(video::Editor::new(&media)));self.started=Instant::now();}
    }
    fn choose(&mut self,ui:&mut Ui,app:&mut App,mut r:Rect)->Option<Item>{
        let p=&mut app.emoji_panel;
        if !self.adapt{
            let left=if self.emoji{Tab::Emoji}else{Tab::Stickers};
            for (i,(tab,label)) in [(left,if self.emoji{tr("lng_emoji","Эмодзи")}else{tr("lng_stickers_installed_tab","Стикеры")}),(Tab::Gifs,"GIF")].into_iter().enumerate(){
                let row=Rect::from_min_size(r.min+vec2(i as f32*r.width()/2.,0.),vec2(r.width()/2.,43.));
                if button(ui,row,ui.scope_id().with(("type",i))).clicked(){self.tab=tab;}
                let active=tab==self.tab;
                text(ui,label,row.center(),Align2::CENTER_CENTER,semibold(13.),color(if active{"windowActiveTextFg"}else{"windowSubTextFg"}));
                if active{let w=ui.painter().layout_no_wrap(label.into(),semibold(13.),Color32::WHITE).size().x;
                    ui.painter().rect_filled(Rect::from_center_size(row.center_bottom()-vec2(0.,1.5),vec2(w+6.,3.)),1.,color("activeButtonBg"));}
            }
            r.min.y+=43.;
        }
        if self.tab==Tab::Gifs{
            p.request_catalog(app.worker.is_some());
            p.media.show(ui,Tab::Gifs,app.account.id,r,&p.words,&p.groups,app.worker.is_some(),false);
            if let Some(item)=p.media.gifs.picked_document(){
                if item.is_none(){notice(app,tr("lng_attach_failed","Не удалось прикрепить файл"));}
                return item;
            }
            return p.media.picked.take();
        }
        let emoji=self.tab==Tab::Emoji;
        let footer=Rect::from_min_size(r.left_bottom()-vec2(0.,36.),vec2(r.width(),36.));
        r.max.y=footer.top();
        if emoji{
            super::super::emoji_search(ui,&mut self.search,&p.words,&p.groups,&mut p.media,&mut r,true,false);
        }
        let sets=if emoji{p.packs.iter().map(|p|(Key::new(&p.set).shelf(),p.set.title.clone(),p.cover.clone())).collect::<Vec<_>>()}
            else{p.media.editor_sets().iter().filter(|s|s.key!=self.key.shelf()).map(|s|(s.key,s.title.clone(),None)).collect()};
        let mut bar=ui.new_child(egui::UiBuilder::new().max_rect(footer));bar.shrink_clip_rect(footer);
        egui::ScrollArea::horizontal().id_salt("add-pack-tabs").show(&mut bar,|ui|{
            let row=ui.allocate_exact_size(vec2(sets.len()as f32*32.+36.,36.),Sense::hover()).0;
            for i in 0..=sets.len(){
                let slot=Rect::from_center_size(row.left_center()+vec2(18.+32.*i as f32,0.),Vec2::splat(28.));
                if !ui.is_rect_visible(slot){continue;}
                let key=i.checked_sub(1).map(|j|sets[j].0);
                let hit=button(ui,slot,ui.scope_id().with(("pack",i)));
                if self.selected==key||hit.hovered(){ui.painter().rect_filled(slot,6.,color("windowBgOver"));}
                if hit.clicked(){self.selected=key;self.search=EmojiSearch::default();}
                if let Some(key)=key{
                    let doc=sets[i-1].2.clone().or_else(||p.media.items(key)?.first().cloned());
                    if let Some(doc)=doc{
                        p.media.paint_preview(ui,&doc,slot.shrink(2.),true,color("windowFg"));
                    }else{p.media.request_search_sets(std::iter::once(key));}
                }else{icon(ui,slot.center(),"picker-recent",resource!("emoji/emoji_recent"),color("windowSubTextFg"));}
            }
        });
        if self.search.active(){
            self.search.plain_results.clear();
            let choice=super::super::emoji_results(ui,&mut self.search,&p.packs,&mut p.media,r,None,true,&p.custom_recents,None);
            if let Some(EmojiChoice::Custom(item))=choice{return Some(item);}
            return None;
        }
        let mut body=ui.new_child(egui::UiBuilder::new().max_rect(r));
        body.shrink_clip_rect(r);
        body.spacing_mut().item_spacing=Vec2::ZERO;
        let items=match self.selected{
            Some(shelf)=>{p.media.request(shelf);p.media.items(shelf).map(<[Item]>::to_vec)}
            None if emoji=>Some(p.custom_recents.clone()),
            None=>Some(p.media.items(Shelf::Favorites).unwrap_or_default().iter().chain(p.media.items(Shelf::Recent).unwrap_or_default())
                .filter(|i|Reference::from_item(i)!=Some(Reference::Id(self.key))).cloned().collect())
        };
        let mut chosen=None;
        egui::ScrollArea::vertical().id_salt(("add-docs",self.selected,emoji)).max_height(r.height()).show(&mut body,|ui|{
            let Some(items)=items else{loading(ui,r);return};
            let cols=if emoji{9}else{5};
            let step=(r.width()-12.)/cols as f32;
            let all=row(ui,step*items.len().div_ceil(cols)as f32);
            for (i,item) in items.iter().enumerate(){
                let slot=Rect::from_min_size(all.min+vec2(6.+(i%cols)as f32*step,(i/cols)as f32*step),Vec2::splat(step));
                if !ui.is_rect_visible(slot){continue;}
                let hit=button(ui,slot,ui.scope_id().with(("add",i)));
                if hit.hovered(){ui.painter().rect_filled(slot,6.,color("windowBgOver"));}
                p.media.paint_preview(ui,item,slot.shrink(if emoji{6.}else{4.}),true,if item.uses_text_color(){color("windowFg")}else{Color32::WHITE});
                if hit.clicked(){chosen=Some(item.clone());}
            }
        });
        chosen
    }
}
fn preview(ui:&Ui,source:&Source,r:Rect,started:Instant,cache:&mut Option<(usize,egui::TextureHandle)>){
    let (index,image)=match source{
        Source::Still(pic)=>(0,pic.as_ref()),
        Source::Video(media,clip)=>{
            if media.frames.is_empty(){return;}
            let t=clip.start+started.elapsed().as_millis()as u64%clip.end.saturating_sub(clip.start).max(1);
            let i=media.deadlines.partition_point(|d|d.as_millis()<=u128::from(t)).min(media.frames.len()-1);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            (i,&media.frames[i])
        }
    };
    if cache.as_ref().is_none_or(|(last,_)|*last!=index){
        let image=match source{Source::Still(_)=>image.clone(),Source::Video(_,clip)=>clip.apply(image)};
        *cache=Some((index,assets::load_image(ui.ctx(),"pack-create",image)));
    }
    if let Some((_,texture))=cache{
        let s=texture.size_vec2();
        let d=(r.size()/s).min_elem();
        ui.painter().image(texture.id(),Rect::from_center_size(r.center(),s*d),Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),Color32::WHITE);
    }
}
fn review(ui:&mut Ui,app:&mut App,picker:&mut Picker,source:Source,free:bool)->bool{
    let (close,_)=view::heading(ui,if picker.emoji{tr("lng_emoji_create_image_title","Новый эмодзи")}else{tr("lng_stickers_create_image_title","Новый стикер")},false);
    let label=if picker.emoji{tr("lng_emoji_create_emoji_about","Выберите эмодзи, соответствующие вашему эмодзи")}
        else{tr("lng_stickers_create_emoji_about","Выберите эмодзи, соответствующие стикеру")};
    let hint=ui.painter().layout(label.into(),FontId::proportional(13.),color("windowSubTextFg"),ui.available_width()-44.);
    let r=row(ui,hint.size().y+6.);
    ui.painter().galley(r.min+vec2(22.,0.),hint,color("windowSubTextFg"));
    let strip=row(ui,44.).shrink2(vec2(16.,1.));
    let mut delete=None;
    for (i,index) in picker.labels.iter().copied().enumerate(){
        let r=Rect::from_center_size(strip.left_center()+vec2(20.+38.*i as f32,0.),Vec2::splat(32.));
        emoji::paint_emoji(ui.painter(),index,r.shrink(3.),Color32::WHITE);
        if button(ui,r,ui.scope_id().with(("label",i))).clicked(){delete=Some(i);}
    }
    if let Some(i)=delete{picker.labels.remove(i);}
    let plus=Rect::from_center_size(strip.right_center()-vec2(17.,0.),Vec2::splat(32.));
    icon(ui,plus.center(),"emoji",resource!("menu/emoji"),color("windowActiveTextFg"));
    if button(ui,plus,ui.scope_id().with("choose")).clicked(){picker.expanded=!picker.expanded;}
    let r=row(ui,256f32.min((ui.ctx().content_rect().height()-249.).max(90.)));
    if picker.expanded||picker.labels.is_empty(){
        let id=picker.key.id;
        if let Some(index)=grid::plain(ui,&mut app.emoji_panel,id,r,None){
            if let Some(i)=picker.labels.iter().position(|idx|*idx==index){picker.labels.remove(i);}
            else if picker.labels.len()<7{picker.labels.push(index);}
            if picker.labels.len()>=7{picker.expanded=false;}
        }
    }else{preview(ui,&source,r.shrink(6.),picker.started,&mut picker.texture);}
    let footer=row(ui,54.);
    let (ok,x)=modal_footer_button(ui,footer,footer.right()-10.,tr("lng_box_done","Готово"),free);
    let cancel=modal_footer_button(ui,footer,x,tr("lng_cancel","Отмена"),free).0;
    if ok{
        if picker.labels.is_empty(){notice(app,tr("lng_stickers_create_emoji_required","Выберите эмодзи."));return false;}
        let source_copy=source.clone();
        let emoji=picker.emoji;
        let (tx,rx)=mpsc::channel();
        std::thread::spawn(move||{
            let result=match source_copy{
                Source::Still(image)=>encode::still(&image,emoji),
                Source::Video(media,clip)=>encode::video(&media,clip,emoji),
            };
            let _=tx.send(result.map_err(|e|e.to_string()));
        });
        picker.step=Step::Encoding(rx,source);
    }
    cancel||close
}

pub(super) fn show(root:&Ui,app:&mut App,state:&mut State,top:bool,escape:bool){
    use mpsc::TryRecvError::*;
    let Some(mut p)=state.add.take()else{return};
    let free=top&&!state.busy();
    let mut close=free&&escape;
    let id=Id::unique(("pack-add",p.key.id));
    let ctx=root.ctx();
    let mut next=None;
    let mut done=None;
    let error=||tr("lng_stickers_create_open_failed","Не удалось открыть изображение.");
    if close && matches!(p.step,Step::Choose)&&p.search.active(){
        p.search=EmojiSearch::default();
        close=false;
    }
    if !close||matches!(p.step,Step::Editor(_)){
        match &mut p.step{
            Step::Image(image)=>{
                let frame=egui::ColorImage::from_rgba_unmultiplied([image.width()as usize,image.height()as usize],image.as_raw());
                next=Some(Step::Editor(Box::new(Editor::attachment(ctx,&frame))));
            }
            Step::Opening(rx)=>match rx.try_recv(){
                Ok(Ok(Some(image)))=>next=Some(Step::Image(image)),
                Ok(Ok(None))=>close=true,
                Ok(Err(reason))=>{notice(app,reason);close=true;}
                Err(Empty)=>ctx.request_repaint_after(Duration::from_millis(33)),
                Err(Disconnected)=>{notice(app,error());close=true;}
            }
            Step::Choose=>{
                let size=bounds(root,278.).min(vec2(345.,278.));
                let modal=overlay(id.with("choose")).show(ctx,|ui|{
                    ui.spacing_mut().item_spacing=Vec2::ZERO;
                    let (r,_)=ui.allocate_exact_size(size,Sense::hover());
                    p.choose(ui,app,r)
                });
                if free&&modal.backdrop_response.clicked(){close=true;}
                else if free && let Some(item)=modal.inner{
                    if (!p.adapt&&p.tab!=Tab::Gifs)||item.doc.mime_type()==Some("application/x-tgsticker"){
                        if state.request(app,Action::Modify(p.key,Edit::Add(item))){next=Some(Step::Uploading);}
                    }else if state.request(app,Action::Media(item)){
                        next=Some(Step::Loading);
                    }
                }
            }
            Step::Editor(editor)=>{
                let modal=overlay(id.with("editor")).frame(egui::Frame::NONE)
                    .backdrop_color(Color32::TRANSPARENT).show(ctx,|ui|{
                        let (r,_)=ui.allocate_exact_size(crate::ui::window::body_rect(root).size(),Sense::hover());
                        editor.show_with_escape(ui,r,&mut app.emoji_panel.media,free,close)
                    });
                close=matches!(modal.inner,Outcome::Cancel);
                if free&&let Outcome::Send{image,..}=modal.inner{
                    done=Some(Source::Still(Arc::new(image)));
                }
            }
            Step::Video(media,editor)=>{
                let modal=overlay(id.with("video")).frame(egui::Frame::NONE).show(ctx,|ui|{
                    let (r,_)=ui.allocate_exact_size(crate::ui::window::body_rect(root).size(),Sense::hover());
                    editor.show(ui,r,media)
                });
                match modal.inner{
                    Some(true) if free=>done=Some(Source::Video(media.clone(),editor.clip)),
                    Some(false)=>close=true,
                    _=>{}
                }
            }
            Step::Review(source)=>{
                let copy=source.clone();
                let modal=overlay(id.with("review")).show(ctx,|ui|{
                    ui.spacing_mut().item_spacing=Vec2::ZERO;
                    ui.set_width(bounds(root,600.).x);
                    review(ui,app,&mut p,copy,free)
                });
                if free&&(modal.inner||modal.backdrop_response.clicked()){close=true;}
            }
            Step::Encoding(rx,src)=>match rx.try_recv(){
                Ok(Ok(file))=>{
                    let alt=p.labels.iter().filter_map(|i|emoji::text(*i)).collect::<String>();
                    if state.request(app,Action::Modify(p.key,Edit::Upload(file,alt))){next=Some(Step::Uploading);}
                    else{next=Some(Step::Review(src.clone()));}
                }
                Ok(Err(reason))=>{notice(app,reason);next=Some(Step::Review(src.clone()));}
                Err(Empty)=>ctx.request_repaint_after(Duration::from_millis(33)),
                Err(Disconnected)=>{notice(app,error());next=Some(Step::Review(src.clone()));}
            }
            Step::Loading|Step::Uploading=>{}
        }
    }
    if let Some(src)=done{
        p.texture=None;
        p.started=Instant::now();
        next=Some(Step::Review(src));
    }
    if let Some(step)=next{
        p.step=step;
        ctx.request_repaint();
    }
    if close{
        state.pending.retain(|_,a|!matches!(a,Action::Media(_)));
        app.emoji_panel.media.cancel_inline_gifs();
        return
    }
    if matches!(p.step,Step::Opening(_)|Step::Loading|Step::Uploading|Step::Encoding(..)){
        overlay(id.with("pending")).show(ctx,|ui|{ui.set_width(92.);let r=row(ui,70.);
            ui.put(Rect::from_center_size(r.center(),Vec2::splat(32.)),egui::Spinner::new().color(color("windowActiveTextFg")));
        });
    }
    state.add=Some(p);
}
