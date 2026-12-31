//! Geometry and export for the saved-GIF editor. Rendering uses the same
//! normalized crop as export. The grid and the editing proxy are never encoded.
use super::*;
use image::imageops;
use openh264::{Timestamp,encoder::{Encoder,EncoderConfig,BitRate,FrameRate,RateControlMode},formats::{RgbaSliceU8,YUVBuffer}};

#[derive(Clone,Copy,Debug,PartialEq)]
pub(crate) struct Edit{
    pub start:u64,
    pub end:u64,
    pub cover:u64,
    /// Coordinates in the oriented, possibly mirrored picture.
    pub crop:[f32;4],
    pub turns:u8,
    pub mirror:bool,
    pub quality:u32,
    pub gif:bool,
}
impl Edit{
    pub fn new(duration:u64)->Self{
        Self{start:0,end:duration,cover:0,crop:[0.,0.,1.,1.],turns:0,mirror:false,quality:0,gif:true}
    }
    pub fn rotate(&mut self){
        self.turns=(self.turns+if self.mirror{3}else{1})%4;
        let [x,y,r,b]=self.crop;
        self.crop=[1.-b,x,1.-y,r];
    }
    pub fn flip(&mut self){
        self.mirror=!self.mirror;
        let [x,y,r,b]=self.crop;
        self.crop=[1.-r,y,1.-x,b];
    }
    pub fn oriented(&self,w:u32,h:u32)->(u32,u32){
        if self.turns%2==1{(h,w)}else{(w,h)}
    }
    fn bounds(&self,w:u32,h:u32)->[u32;4]{
        let [x,y,r,b]=self.crop;
        let at=|f:f32,d:u32|(f*d as f32).round() as u32;
        let x=at(x,w).min(w.saturating_sub(1));let y=at(y,h).min(h.saturating_sub(1));
        [x,y,at(r,w).min(w).saturating_sub(x).max(1),at(b,h).min(h).saturating_sub(y).max(1)]
    }
    pub fn cropped(&self,w:u32,h:u32)->(u32,u32){
        let (w,h)=self.oriented(w,h);
        let [_,_,w,h]=self.bounds(w,h);
        (w,h)
    }
    pub fn levels(&self,w:u32,h:u32)->Vec<u32>{
        let (w,h)=self.cropped(w,h);
        [360,480,720,1080].into_iter().filter(|&q|q<w.min(h)).chain([0]).collect()
    }
    pub fn dimensions(&self,w:u32,h:u32)->(u32,u32){
        let (w,h)=self.cropped(w,h);
        let scale=if self.quality>0 && self.quality<w.min(h){self.quality as f32/w.min(h) as f32}else{1.};
        let even=|v:u32|((v as f32*scale).round()as u32 & !1).max(2);
        (even(w),even(h))
    }
    pub fn orient(&self,frame:&RgbaImage)->RgbaImage{
        let mut img=match self.turns%4{
            1=>imageops::rotate90(frame),2=>imageops::rotate180(frame),3=>imageops::rotate270(frame),
            _=>frame.clone(),
        };
        if self.mirror{imageops::flip_horizontal_in_place(&mut img);}
        img
    }
    pub fn render(&self,frame:&RgbaImage)->RgbaImage{
        let img=self.orient(frame);
        let [x,y,w,h]=self.bounds(img.width(),img.height());
        imageops::crop_imm(&img,x,y,w,h).to_image()
    }
    fn check(&self,usage:Usage)->Result<()>{
        let [x,y,r,b]=self.crop;
        ensure!(self.start<self.end && self.end<=(usage.seconds()+1)*1000 && x>=0.&&y>=0.&&r<=1.&&b<=1.&&x<r&&y<b,
            "Проверьте границы GIF");
        Ok(())
    }
}

type Writer=mp4::Mp4Writer<Cursor<Vec<u8>>>;
struct Export{
    edit:Edit,
    writer:Writer,
    encoder:Encoder,
    total:u64,
    size:(u32,u32),
}
impl Export{
    fn new(edit:Edit,size:(u32,u32),usage:Usage)->Result<Self>{
        edit.check(usage)?;
        let (w,h)=size;
        ensure!((2..=4096).contains(&w)&&(2..=4096).contains(&h)&&w%2==0&&h%2==0,"Неверный размер GIF");
        let config=mp4::Mp4Config{major_brand:"isom".parse()?,minor_version:512,
            compatible_brands:vec!["isom".parse()?,"iso2".parse()?,"avc1".parse()?,"mp41".parse()?],timescale:1000};
        let writer=Writer::write_start(Cursor::new(Vec::new()),&config)?;
        let encoding=EncoderConfig::new().skip_frames(false)
            .rate_control_mode(RateControlMode::Bufferbased)
            .max_frame_rate(FrameRate::from_hz(30.))
            .bitrate(BitRate::from_bps(if usage==Usage::Profile{profile_bitrate(30.) as u32}else{(w*h*5).clamp(300_000,12_000_000)}));
        let encoder=Encoder::with_api_config(openh264::OpenH264API::from_source(),encoding)?;
        Ok(Self{edit,writer,encoder,total:0,size})
    }
    fn push(&mut self,start:u64,end:u64,frame:impl FnOnce()->Result<RgbaImage>)->Result<()>{
        let from=self.edit.start.max(start);
        let to=self.edit.end.min(end);
        if to<=from{return Ok(())}
        let (w,h)=self.size;
        let frame=self.edit.render(&frame()?);
        let frame=if frame.dimensions()==(w,h){frame}else{
            imageops::resize(&frame,w,h,imageops::FilterType::Triangle)
        };
        let yuv=YUVBuffer::from_rgba8_source(RgbaSliceU8::new(frame.as_raw(),(w as usize,h as usize)));
        let data=self.encoder.encode_at(&yuv,Timestamp::from_millis(self.total))?;
        let (mut sps,mut pps,mut payload,mut sync)=(Vec::new(),Vec::new(),Vec::new(),false);
        for i in 0..data.num_layers(){
            let layer=data.layer(i).context("Ошибка кодирования GIF")?;
            for j in 0..layer.nal_count(){
                let unit=layer.nal_unit(j).context("Нет данных H.264")?;
                let unit=unit.strip_prefix(&[0,0,0,1]).or_else(||unit.strip_prefix(&[0,0,1])).context("Ошибка NAL")?;
                let kind=unit.first().context("Нет данных NAL")?&31;
                match kind{
                    7=>sps=unit.to_vec(),8=>pps=unit.to_vec(),
                    _=>{sync|=kind==5;
                        payload.extend_from_slice(&u32::try_from(unit.len())?.to_be_bytes());
                        payload.extend_from_slice(unit);
                    }
                }
            }
        }
        if self.total==0{
            ensure!(sps.len()>=4&&!pps.is_empty()&&sync,"Нет начального кадра H.264");
            self.writer.add_track(&mp4::AvcConfig{width:w as u16,height:h as u16,seq_param_set:sps,pic_param_set:pps}.into())?;
        }
        ensure!(!payload.is_empty(),"Ошибка кодирования кадра");
        self.writer.write_sample(1,&mp4::Mp4Sample{start_time:self.total,duration:(to-from)as u32,
            rendering_offset:0,is_sync:sync,bytes:payload.into()})?;
        self.total+=to-from;
        Ok(())
    }
}

pub(crate) fn encode(bytes:&[u8],edit:Edit,size:(u32,u32))->Result<Vec<u8>>{
    let mut out=Export::new(edit,size,Usage::Sticker)?;
    if bytes.starts_with(b"GIF8"){
        use image::{AnimationDecoder,codecs::gif::GifDecoder,ImageDecoder};
        let decoder=GifDecoder::new(Cursor::new(bytes))?;
        let (w,h)=decoder.dimensions();
        ensure!(u64::from(w)*u64::from(h)<=8_000_000,"GIF слишком велик");
        let mut at=0;
        for (i,frame) in decoder.into_frames().enumerate(){
            ensure!(i<120,"Слишком много кадров GIF");
            let frame=frame?;
            let (n,d)=frame.delay().numer_denom_ms();
            let end=at+if n==0||d==0{100}else{u64::from(n/d).max(10)};
            out.push(at,end,||Ok(frame.into_buffer()))?;
            at=end;
        }
    }else{
        visit(bytes,Usage::Sticker,|_,_,_,a,b,frame|out.push(a.as_millis()as u64,b.as_millis()as u64,||scaled(frame,4096)))?;
    }
    ensure!(out.total.abs_diff(edit.end-edit.start)<=1&&out.total>0,"Не удалось собрать все кадры GIF");
    out.writer.write_end()?;
    Ok(out.writer.into_writer().into_inner())
}

#[path="edit/profile.rs"]
mod profile;
use profile::profile_bitrate;
pub(crate) use profile::{encode_profile,estimate,MAX_CLIP,MIN_CLIP};

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn crop_survives_rotate_and_flip_and_levels_use_the_short_side(){
        let mut edit=Edit::new(3800);
        assert_eq!(edit.levels(960,480),vec![360,0]);
        edit.quality=360;
        edit.rotate();
        assert_eq!(edit.dimensions(960,480),(360,720));
        edit.crop=[0.25,0.25,0.75,1.];
        edit.flip();edit.rotate();
        assert_eq!(edit.cropped(960,480),(720,240));
        assert_eq!(edit.levels(960,480),vec![0]);
        assert_eq!(edit.render(&RgbaImage::new(96,48)).dimensions(),(72,24));
        edit.end=edit.start;
        assert!(edit.check(Usage::Sticker).is_err());
    }
    #[test]
    fn edited_gif_roundtrips_trimmed_time_and_geometry_from_original(){
        let source=include_bytes!("../../ui/stories/test-h264.mp4");
        let proxy=decode(source,32).unwrap();
        let mut edit=Edit::new(proxy.duration.as_millis() as u64);
        edit.start=edit.end/6;
        edit.end-=edit.end/6;
        edit.crop=[0.,0.,0.75,1.];
        edit.rotate();edit.flip();
        let size=edit.dimensions(proxy.width,proxy.height);
        let bytes=encode(source,edit,size).unwrap();
        let saved=decode(&bytes,160).unwrap();
        assert_eq!((saved.width,saved.height),size);
        assert_eq!(saved.duration.as_millis() as u64,edit.end-edit.start);
        assert!(saved.frames.len()>1);
    }
}
