//! Desktop palette files and bounded in-memory theme archives. No entry is
//! extracted to disk. Imported keys are looked up in the generated role list.
use super::{Embedded, RGBA, ROLES, role_index};
use crate::{storage::atomic::write_atomic, telegram::{themes::MAX_FILE, wallpapers::render}};
use anyhow::{Result, bail, ensure, Context};
use eframe::egui::Color32;
use image::RgbaImage;
use std::{collections::HashMap, io::{Cursor,Read,Write}, path::{Path,PathBuf}, sync::Arc};
use zip::{ZipArchive, ZipWriter,write::SimpleFileOptions};

pub const MAX_PALETTE:usize=1024*1024;
pub const MAX_BACKGROUND:usize=4*1024*1024;
#[derive(Debug,Clone,Default,PartialEq,Eq,serde::Serialize,serde::Deserialize)]
#[serde(default)]
pub struct Selection {
    pub file:String,
    pub title:String,
    pub cloud:i64,
    pub account:i64,
}
impl Selection {
    pub fn path(&self,settings:&Path)->Option<PathBuf>{
        let key=uuid::Uuid::parse_str(&self.file).ok()?;
        Some(settings.with_file_name(format!("theme-{key}.tdesktop-theme")))
    }
    pub fn store(&mut self,settings:&Path,package:&Package)->Result<()>{
        let mut next=self.clone();
        next.file=uuid::Uuid::new_v4().to_string();
        write_atomic(&next.path(settings).context("Не удалось выбрать файл темы")?,&package.archive()?)?;
        *self=next;
        Ok(())
    }
}
#[derive(Clone,Debug)]
pub struct Package {
    pub colors:Vec<Color32>,
    pub wallpaper:Option<Arc<RgbaImage>>,
    pub tiled:bool,
}
fn parse_rgba(value:&str)->Option<Color32>{
    let hex=value.strip_prefix('#')?;
    if !hex.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    let n=u32::from_str_radix(hex,16).ok()?;
    let [r,g,b,a]=match hex.len(){6=>((n<<8)|255).to_be_bytes(),8=>n.to_be_bytes(),_=>return None};
    Some(Color32::from_rgba_unmultiplied(r,g,b,a))
}
pub fn hex(c:Color32)->String {
    let [r,g,b,a]=c.to_srgba_unmultiplied();
    let mut out=format!("{r:02x}{g:02x}{b:02x}");
    if a!=255{out.push_str(&format!("{a:02x}"));}
    out
}
fn palette(bytes:&[u8])->Result<Vec<Color32>>{
    ensure!(bytes.len()<=MAX_PALETTE,"Слишком большой файл палитры.");
    let source=std::str::from_utf8(bytes)?.trim_start_matches('\u{feff}');
    let mut clean=String::with_capacity(source.len());
    let mut tail=source;
    while let Some(pos)=tail.find('/') {
        clean.push_str(&tail[..pos]);
        tail=&tail[pos..];
        if tail.starts_with("//") {tail=tail.split_once('\n').map_or("",|(_,after)|after);}
        else if let Some(rest)=tail.strip_prefix("/*"){tail=rest.split_once("*/").context("Незакрытый комментарий")?.1;}
        else{bail!("Некорректная палитра.")}
        clean.push(' ');
    }
    clean.push_str(tail);
    ensure!(clean.trim_end().ends_with(';'),"Некорректная палитра.");
    let mut defined=HashMap::new();
    for item in clean.split(';').map(str::trim).filter(|s|!s.is_empty()){
        let (key,value)=item.split_once(':').context("Некорректная палитра.")?;
        let (key,value)=(key.trim(),value.trim());
        ensure!(!key.is_empty() && key.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'),"Некорректное имя цвета.");
        // Older and newer desktop clients may use other names as aliases.
        if let Some(color)=parse_rgba(value).or_else(||defined.get(value).copied()){
            defined.insert(key,color);
        } else if value.starts_with('#') {bail!("Некорректный цвет в палитре.")}
    }
    let mut colors=vec![None;ROLES.len()];
    let mut recognized=false;
    for &(name,index,inherit,_) in ROLES {
        colors[index]=defined.get(name).copied().or_else(||inherit.and_then(|i|colors[i]));
        recognized |= colors[index].is_some();
    }
    ensure!(recognized,"В файле нет цветов для этой версии приложения.");
    Ok(colors.into_iter().zip(RGBA[0]).map(|(c,n)|c.unwrap_or_else(||{
        let [r,g,b,a]=n.to_be_bytes();Color32::from_rgba_unmultiplied(r,g,b,a)
    })).collect())
}
fn entry(zip:&mut ZipArchive<Cursor<&[u8]>>,names:&[&str],limit:usize)->Result<Option<(usize,Vec<u8>)>>{
    for (kind,&name) in names.iter().enumerate() {
        let Some(index)=zip.file_names().position(|n|n.eq_ignore_ascii_case(name)) else {continue};
        let file=zip.by_index(index)?;
        ensure!(file.is_file() && file.size()<=limit as u64,"Слишком большой файл в архиве темы.");
        let mut data=Vec::new();
        file.take(limit as u64+1).read_to_end(&mut data)?;
        ensure!(data.len()<=limit,"Слишком большой файл в архиве темы.");
        return Ok(Some((kind,data)))
    }
    Ok(None)
}
impl Package {
    pub fn current(wallpaper:Option<Arc<RgbaImage>>,tiled:bool)->Self{
        let mut colors=vec![Color32::TRANSPARENT;ROLES.len()];
        for &(name,index,..) in ROLES {colors[index]=super::color(name);}
        Self{colors,wallpaper,tiled}
    }
    pub fn color(&self,name:&str)->Color32{self.colors[role_index(name)]}
    pub fn is_dark(&self)->bool {
        let c=self.color("windowBg");
        (299*c.r() as u32 + 587*c.g() as u32 + 114*c.b() as u32)<128000
    }
    pub fn base(&self)->Embedded{if self.is_dark(){Embedded::Night}else{Embedded::Classic}}
    pub fn palette_text(&self)->String{
        use std::fmt::Write;
        let mut s=String::new();
        for &(name,i,_,desc) in ROLES{
            let _=writeln!(s,"{name}: #{}; // {desc}",hex(self.colors[i]));
        }
        s
    }
    pub fn from_file(path:&Path)->Result<Self>{
        let mut bytes=Vec::new();
        std::fs::File::open(path)?.take(MAX_FILE as u64+1).read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }
    pub fn parse(bytes:&[u8])->Result<Self>{
        ensure!(!bytes.is_empty() && bytes.len()<=MAX_FILE,"Недопустимый размер темы.");
        if !bytes.starts_with(b"PK") {return Ok(Self{colors:palette(bytes)?,wallpaper:None,tiled:false})}
        let mut zip=ZipArchive::new(Cursor::new(bytes))?;
        ensure!(zip.len()<=128,"Слишком много элементов в архиве темы.");
        let (_,text)=entry(&mut zip,&["colors.tdesktop-theme","colors.tdesktop-palette"],MAX_PALETTE)?
            .context("В архиве нет файла палитры.")?;
        let colors=palette(&text)?;
        let background=entry(&mut zip,&["background.jpg","background.png","tiled.jpg","tiled.png"],MAX_BACKGROUND)?;
        let tiled=background.as_ref().is_some_and(|p|p.0>=2);
        let wallpaper=background.map(|(_,data)|render::decode(&data,4096).map(Arc::new)).transpose()?;
        Ok(Self{colors,wallpaper,tiled})
    }
    pub fn background(&self)->Result<Option<(&'static str,Vec<u8>)>>{
        let Some(image)=self.wallpaper.as_deref() else{return Ok(None)};
        let mut data=Vec::new();
        let png=image.pixels().any(|p|p[3]!=255);
        if png { data=render::png(image)?; }
        else {
            let rgb=image::DynamicImage::ImageRgba8(image.clone()).into_rgb8();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data,90).encode_image(&rgb)?;
        }
        ensure!(data.len()<=MAX_BACKGROUND,"Размер фона темы превышает 4 МБ.");
        let filename=match (self.tiled,png) {
            (false,false)=>"background.jpg",(true,false)=>"tiled.jpg",
            (false,true)=>"background.png",(true,true)=>"tiled.png",
        };
        Ok(Some((filename,data)))
    }
    pub fn archive(&self)->Result<Vec<u8>>{
        let mut out=ZipWriter::new(Cursor::new(Vec::new()));
        let options=SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        out.start_file("colors.tdesktop-theme",options)?;
        out.write_all(self.palette_text().as_bytes())?;
        if let Some((name,bytes))=self.background()?{
            out.start_file(name,options)?;out.write_all(&bytes)?;
        }
        let data=out.finish()?.into_inner();
        ensure!(data.len()<=MAX_FILE,"Файл темы превышает 5 МБ.");
        Ok(data)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn desktop_theme_palette_aliases_alpha_and_bounds(){
        let data=Package::parse(b"// title\nwindowBg:#102030; extra:#ddddcc; windowFg:extra; /* inherited */msgOutBg:#ff000080;").unwrap();
        assert_eq!(hex(data.color("windowFgOver")),"ddddcc");
        assert_eq!(hex(data.color("msgOutBg")),"ff000080");
        assert!(data.is_dark());
        for bad in [b"".as_slice(),b"windowBg: #999;",b"/*",b"alien:#123456;",b"PKfake"]{assert!(Package::parse(bad).is_err());}
        assert!(Package::parse(&vec![1;MAX_PALETTE+1]).is_err());
        assert!(Selection{file:"../../session".into(),..Default::default()}.path(Path::new("settings")).is_none());
    }
    #[test]
    fn desktop_theme_roundtrip_and_reset(){
        let ctx=eframe::egui::Context::default();
        Embedded::Night.select(&ctx);
        let mut package=Package::current(Some(Arc::new(RgbaImage::from_pixel(8,16,image::Rgba([1,2,3,128])))),true);
        let normal=super::super::color("windowBg");
        package.colors[role_index("windowBg")]=Color32::BLACK;
        let data=Package::parse(&package.archive().unwrap()).unwrap();
        assert!(data.tiled);
        assert_eq!(data.wallpaper.as_ref().unwrap().dimensions(),(8,16));
        assert_eq!(data.colors,package.colors);
        data.base().select_custom(&ctx,&data.colors);
        assert_eq!(super::super::color("windowBg"),Color32::BLACK);
        Embedded::Night.select(&ctx);
        assert_eq!(super::super::color("windowBg"),normal);
    }
}
