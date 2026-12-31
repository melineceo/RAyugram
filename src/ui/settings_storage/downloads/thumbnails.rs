use super::*;

#[derive(Default)]
pub(super) struct Cache {
    ready:BTreeMap<Key,(Option<egui::TextureHandle>,Instant)>,
    jobs:BTreeMap<Key,mpsc::Receiver<Option<egui::ColorImage>>>,
}

impl Cache{
    pub(super) fn poll(&mut self,ctx:&egui::Context,rows:&[Row],changed:bool){
        if changed { self.ready.retain(|k,_|rows.iter().any(|r|Key::of(r)==*k&&!r.active())); }
        self.jobs.retain(|&key,rx|{
            if rows.iter().all(|r|Key::of(r)!=key){return false;}
            let image=match rx.try_recv(){
                Ok(i)=>i,
                Err(mpsc::TryRecvError::Empty)=>return true,
                Err(_)=>None,
            };
            let handle=image.map(|image|ctx.load_texture("downloads-thumbnail",image,egui::TextureOptions::LINEAR));
            self.ready.insert(key,(handle,Instant::now()));
            false
        });
        while self.ready.len()>96{
            let Some(&key)=self.ready.iter().min_by_key(|(_,(_,at))|*at).map(|(key,_)|key) else{break;};
            self.ready.remove(&key);
        }
    }
    pub(super) fn get(&mut self,ui:&egui::Ui,app:&App,row:&Row)->Option<egui::TextureHandle>{
        let key=Key::of(row);
        if app.account.id==row.account && let Some(item)=app.message(row.origin.chat,row.origin.message)
            && let Some(media)=item.media.as_ref().filter(|m|m.id==row.origin.media){
            if media.spoiler||media.ttl_seconds.is_some(){return None;}
            if let Some(image)=app.media_content.get(&(row.origin.chat,row.origin.message))
                .and_then(|content|content.frames.first()){return Some(image.clone());}
        }
        if row.active()||row.total>16*1024*1024{return None;}
        if let Some((decoded,used))=self.ready.get_mut(&key){
            *used=Instant::now();
            return decoded.clone();
        }
        if self.jobs.contains_key(&key)||self.jobs.len()>=2{return None;}
        let ext=row.path.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(ext.as_str(),"png"|"jpg"|"jpeg"|"webp"|"gif"){return None;}
        let manager=manager(app,row.account)?.clone();
        let (tx,rx)=mpsc::channel();
        let ctx=ui.ctx().clone();
        self.jobs.insert(key,rx);
        std::thread::spawn(move||{
            let image=manager.verified_path(key.1).ok().and_then(|p|decode(&p));
            let _=tx.send(image);
            ctx.request_repaint();
        });
        None
    }
}

fn decode(path:&Path)->Option<egui::ColorImage>{
    use std::io::{Read,BufReader};
    let mut limits=image::Limits::default();
    limits.max_alloc=Some(64*1024*1024);
    limits.max_image_width=Some(8192);
    limits.max_image_height=Some(8192);
    let file=std::fs::File::open(path).ok()?;
    let mut data=Vec::new();
    BufReader::new(file).take(16*1024*1024).read_to_end(&mut data).ok()?;
    let mut image=image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    image.limits(limits);
    let image=image.decode().ok()?;
    let side=image.width().min(image.height());
    if side==0{return None;}
    let thumb=image.crop_imm((image.width()-side)/2,(image.height()-side)/2,side,side)
        .thumbnail_exact(140,140).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([140,140],&thumb))
}
