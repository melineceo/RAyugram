//! Editor export for StickerUpload. The alpha picture travels as the WebM
//! BlockAdditional (ID 1), i.e. it is not a second playable video track.
use super::DecodedMedia;
use anyhow::{ensure,Context,Result};
use hwcodec::{I420Frame,Vp9Encoder,EncoderConfig,EncodedFrame};
use image::{RgbaImage,imageops::{self,FilterType}};
use std::sync::Arc;
use webm_iterable::{WebmWriter,matroska_spec::{Master::Full,MatroskaSpec as T}};

pub const MIN_MS:u64=200;
pub const MAX_MS:u64=3_000;
pub fn max_bytes(emoji:bool)->usize{if emoji{64*1024}else{256*1024}}
fn side(emoji:bool)->u32{if emoji{100}else{512}}

#[derive(Debug,Clone)]
pub struct Upload{
    pub bytes:Arc<[u8]>,pub w:u32,pub h:u32,pub ms:u64,pub emoji:bool,
}
impl Upload{
    pub fn validate(&self,emoji:bool)->Result<()>{
        let max=side(emoji);
        ensure!(self.emoji==emoji && self.w.max(self.h)==max && self.w.min(self.h)>0,"Неверный размер изображения");
        ensure!(if self.ms==0 {self.bytes.starts_with(b"RIFF")&&self.bytes.get(8..12)==Some(b"WEBP")&&self.bytes.len()<=512*1024}
                else{(MIN_MS..=MAX_MS).contains(&self.ms)&&self.bytes.starts_with(super::sticker_video::MAGIC)&&self.bytes.len()<=max_bytes(emoji)},
            "Неверный формат или размер стикера");
        Ok(())
    }
    pub fn mime(&self)->&'static str{if self.ms==0{"image/webp"}else{"video/webm"}}
}
pub fn still(image:&RgbaImage,emoji:bool)->Result<Upload>{
    use image::ImageEncoder;
    let (w,h)=fit(image,emoji)?;
    let mut image=imageops::resize(image,w,h,FilterType::Lanczos3);
    if image.width()>3 && image.height()>3{
        // Preserve transparency, including partially transparent edge pixels.
        let sharp=imageops::unsharpen(&image,0.7,6);
        for (dst,src) in image.pixels_mut().zip(sharp.pixels()){dst.0[..3].copy_from_slice(&src.0[..3]);}
    }
    let mut bytes=Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
        .write_image(&image,w,h,image::ExtendedColorType::Rgba8)?;
    let upload=Upload{bytes:bytes.into(),w,h,ms:0,emoji};
    upload.validate(emoji)?;
    Ok(upload)
}
fn fit(image:&RgbaImage,emoji:bool)->Result<(u32,u32)>{
    let (w,h)=image.dimensions();
    ensure!(w>0&&h>0,"Не удалось открыть изображение");
    let longest=w.max(h);
    let scale=|x:u32|((u64::from(x)*u64::from(side(emoji))+u64::from(longest)/2)/u64::from(longest)).max(1) as u32;
    Ok((scale(w),scale(h)))
}
#[derive(Debug,Clone,Copy)]
pub struct Clip{
    pub start:u64,pub end:u64,pub crop:[f32;3],pub rotate:u8,pub flip:bool,
}
impl Clip{
    pub fn new(media:&DecodedMedia)->Self{
        Self{start:0,end:(media.duration.as_millis()as u64).min(MAX_MS),crop:[0.5,0.5,1.0],rotate:0,flip:false}
    }
    pub fn apply(self,image:&RgbaImage)->RgbaImage{
        let (w,h)=image.dimensions();
        let side=(self.crop[2].clamp(0.,1.)*w.min(h)as f32).round()as u32;
        let s=side.max(1).min(w.min(h));
        let origin=|v:f32,total:u32|((v*total as f32-s as f32/2.).round() as u32).min(total-s);
        let mut image=imageops::crop_imm(image,origin(self.crop[0],w),origin(self.crop[1],h),s,s).to_image();
        if self.flip{imageops::flip_horizontal_in_place(&mut image);}
        match self.rotate%4{1=>imageops::rotate90(&image),2=>imageops::rotate180(&image),3=>imageops::rotate270(&image),_=>image}
    }
}
fn picture(image:&RgbaImage,alpha:bool)->Result<I420Frame>{
    // BT.601 studio range for colour, full range luma for the matte.
    let (w,h)=image.dimensions();
    let mut pixels=vec![128;I420Frame::buffer_len(w,h)];
    let n=(w*h)as usize;
    if alpha{
        for (out,pixel) in pixels.iter_mut().zip(image.pixels()){*out=pixel[3];}
    }else{
        for y in (0..h).step_by(2){
            for x in (0..w).step_by(2){
                let(mut u,mut v)=(0,0);
                for dy in 0..2{for dx in 0..2{
                    let [r,g,b,_]=image.get_pixel(x+dx,y+dy).0.map(i32::from);
                    pixels[((y+dy)*w+x+dx)as usize]=(((66*r+129*g+25*b+128)>>8)+16)as u8;
                    u+=-38*r-74*g+112*b;
                    v+=112*r-94*g-18*b;
                }}
                let index=(y/2*w/2+x/2)as usize;
                pixels[n+index]=(((u+512)>>10)+128)as u8;
                pixels[n+n/4+index]=(((v+512)>>10)+128)as u8;
            }
        }
    }
    Ok(I420Frame::new(w,h,pixels)?)
}
fn packet(encoder:&mut Vp9Encoder,frame:&RgbaImage,t:i64,alpha:bool)->Result<EncodedFrame>{
    let mut packets=encoder.encode(&picture(frame,alpha)?,t,t==0)?;
    ensure!(packets.len()==1,"Не удалось закодировать кадр");
    Ok(packets.remove(0))
}
fn encode(media:&DecodedMedia,clip:Clip,w:u32,h:u32,fps:u32,bitrate:u32)->Result<Vec<u8>>{
    let ms=clip.end-clip.start;
    let transparent=media.frames.iter().any(|f|f.pixels().any(|p|p[3]!=255));
    let create=|rate:u32|Vp9Encoder::new(EncoderConfig::new(w,h,fps,rate.max(8)).with_temporal_layers(1).with_threads(2));
    let mut alpha=transparent.then(||create(bitrate/4)).transpose()?;
    let mut colour=create(if transparent{bitrate*3/4}else{bitrate})?;
    let mut writer=WebmWriter::new(Vec::new());
    writer.write(&T::Ebml(Full(vec![T::EbmlVersion(1),T::EbmlReadVersion(1),T::EbmlMaxIdLength(4),T::EbmlMaxSizeLength(8),
        T::DocType("webm".into()),T::DocTypeVersion(4),T::DocTypeReadVersion(2)])))?;
    let mut video=vec![T::PixelWidth(w.into()),T::PixelHeight(h.into())];
    if transparent{video.push(T::AlphaMode(1));}
    let mut cluster=vec![T::Timestamp(0)];
    let frames=(ms*u64::from(fps)/1000).max(1);
    let mut previous=0i64;
    let mut latest=None;
    let mut scaled=RgbaImage::new(0,0);
    for i in 0..frames{
        let pts=(ms*i/frames)as i64;
        let target=clip.start+pts as u64;
        let idx=media.deadlines.partition_point(|t|t.as_millis()<=u128::from(target)).min(media.frames.len()-1);
        if latest!=Some(idx){
            scaled=imageops::resize(&clip.apply(&media.frames[idx]),w,h,FilterType::Triangle);
            latest=Some(idx);
        }
        let encoded=packet(&mut colour,&scaled,pts,false)?;
        let mut block=vec![0x81];
        block.extend_from_slice(&(pts as i16).to_be_bytes());
        block.push(0);
        block.extend_from_slice(&encoded.data);
        let mut fields=vec![T::Block(block),T::BlockDuration(ms*(i+1)/frames-pts as u64)];
        if !encoded.keyframe{fields.push(T::ReferenceBlock(previous-pts));}
        if let Some(codec)=&mut alpha{
            let data=packet(codec,&scaled,pts,true)?.data;
            fields.push(T::BlockAdditions(Full(vec![T::BlockMore(Full(vec![T::BlockAddID(1),T::BlockAdditional(data)]))])));
        }
        cluster.push(T::BlockGroup(Full(fields)));
        previous=pts;
    }
    writer.write(&T::Segment(Full(vec![
        T::Info(Full(vec![T::TimestampScale(1_000_000),T::Duration(ms as f64),T::MuxingApp("RAyugram".into()),T::WritingApp("RAyugram".into())])),
        T::Tracks(Full(vec![T::TrackEntry(Full(vec![T::TrackNumber(1),T::TrackUID(1),T::TrackType(1),T::FlagLacing(0),
            T::DefaultDuration(1_000_000*ms/frames),T::CodecID("V_VP9".into()),T::Video(Full(video))]))])),
        T::Cluster(Full(cluster))
    ])))?;
    Ok(writer.into_inner()?)
}

pub fn video(media:&DecodedMedia,clip:Clip,emoji:bool)->Result<Upload>{
    let ms=clip.end.saturating_sub(clip.start);
    ensure!((MIN_MS..=MAX_MS).contains(&ms) && u128::from(clip.end)<=media.duration.as_millis(),"Проверьте длину фрагмента");
    let first=media.frames.first().context("Не удалось открыть видео")?;
    let (w,h)=fit(&clip.apply(first),emoji)?;
    let (w,h)=((w&!1).max(2),(h&!1).max(2));
    let max=max_bytes(emoji);
    let mut kbps=(max as u64*7/ms)as u32;
    for fps in [30,24,18,12]{
        let bytes=encode(media,clip,w,h,fps,kbps)?;
        if bytes.len()<=max{
            let upload=Upload{bytes:bytes.into(),w,h,ms,emoji};
            upload.validate(emoji)?;
            return Ok(upload)
        }
        kbps=(kbps as usize*max*8/bytes.len()/10).max(8)as u32;
    }
    anyhow::bail!("Размер видео слишком большой")
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn alpha_video_exports_silent_vp9_and_decodes_in_sticker_player(){
        let input=include_bytes!("../../tests/fixtures/sticker-alpha.webm");
        let media=super::super::sticker_video::decode(input,100).unwrap();
        let mut clip=Clip::new(&media);
        clip.end=clip.end.min(800);
        let out=video(&media,clip,true).unwrap();
        assert_eq!((out.w,out.h),(100,100));
        assert!(out.bytes.len()<=64*1024);
        let decoded=super::super::sticker_video::decode(&out.bytes,100).unwrap();
        assert!(decoded.frames.len()>1);
        assert!(decoded.frames.iter().any(|frame|frame.pixels().any(|p|p[3]<30)));
        assert!(decoded.frames.iter().any(|frame|frame.pixels().any(|p|p[3]>220)));
        assert!(decoded.duration.abs_diff(std::time::Duration::from_millis(clip.end))<std::time::Duration::from_millis(5));
        clip.end=clip.start+50;
        assert!(video(&media,clip,true).is_err());
    }
    #[test]
    fn webp_preserves_transparency_and_target_size(){
        let input=RgbaImage::from_pixel(400,300,image::Rgba([5,50,205,81]));
        for (emoji,size) in [(true,(100,75)),(false,(512,384))]{
            let out=still(&input,emoji).unwrap();
            assert_eq!(out.mime(),"image/webp");
            let normalized=image::load_from_memory(&out.bytes).unwrap().to_rgba8();
            assert_eq!(normalized.dimensions(),size);
            assert_eq!(normalized.get_pixel(0,0)[3],81);
            assert!(out.validate(!emoji).is_err());
        }
    }
}
