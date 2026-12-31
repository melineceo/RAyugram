use super::*;
use std::io::{BufReader,ErrorKind};

pub(crate) fn pick(photos:bool,multiple:bool)->Option<Vec<PathBuf>>{
    let mut dlg=rfd::FileDialog::new().set_title(if multiple{"Выбор файлов"}else{"Выбор файла"});
    let picture=&["jpg","jpeg","png","gif","webp","bmp","tif","tiff","heic","avif"];
    let video=&["mp4","m4v","mov","mkv","webm","avi","mpeg","mpg"];
    if photos{
        dlg=dlg.add_filter("Фото и видео",&[picture.as_slice(),video.as_slice()].concat());
    }
    dlg=dlg.add_filter("Все файлы",&["*"]).add_filter("Изображения",picture);
    if let Some(directory)=directories::UserDirs::new().and_then(|d|d.download_dir().map(Path::to_owned)){
        dlg=dlg.set_directory(directory);
    }
    if multiple{dlg.pick_files()}else{dlg.pick_file().map(|p|vec![p])}
}

pub(super) fn byte_limit(premium:bool)->u64{
    if premium{4000*1024*1024}else{2000*1024*1024}
}

pub(super) fn preview(image:&DynamicImage,side:u32)->Arc<ColorImage>{
    let scaled=image.thumbnail(side,side).into_rgba8();
    Arc::new(ColorImage::from_rgba_unmultiplied([scaled.width() as usize,scaled.height() as usize],scaled.as_raw()))
}

fn ratio_allowed(w:u32,h:u32)->bool{
    w.min(h)>0 && w.max(h)<=20*w.min(h)
}

fn mp4_info(item:&mut Item,side:u32) -> Option<()>{
    use mp4::{Mp4Reader,TrackType};
    let mut stream=BufReader::new(item.open().ok()?);
    let mut streamable=false;
    // Fast start requires the movie metadata before the encoded samples.
    while stream.stream_position().ok()? < item.bytes.min(2*1024*1024){
        let mut header=[0;8];
        stream.read_exact(&mut header).ok()?;
        if &header[4..]==b"moov"{streamable=true;break}
        if &header[4..]==b"mdat"{break}
        let size=u32::from_be_bytes(header[..4].try_into().ok()?);
        if size<8{break}
        stream.seek(std::io::SeekFrom::Current(size as i64-8)).ok()?;
    }
    stream.rewind().ok()?;
    let mut reader=Mp4Reader::read_header(stream,item.bytes).ok()?;
    let track=reader.tracks().values().find(|t|matches!(t.track_type(),Ok(TrackType::Video)))?;
    let (w,h)=(track.width() as u32,track.height() as u32);
    let seconds=track.duration().as_secs_f64();
    if !ratio_allowed(w,h)||!seconds.is_finite()||seconds<=0. {return None}
    item.kind=Kind::Video;
    item.audio=reader.tracks().values().any(|t|matches!(t.track_type(),Ok(TrackType::Audio)));
    item.streamable=streamable;
    item.width=w;
    item.height=h;
    item.seconds=seconds;
    item.preview=super::super::stories::frame::cover(&mut reader,side).ok().map(Arc::new);
    Some(())
}

fn mp3_duration(file:File)->Option<f64>{
    use symphonia::core::{io::MediaSourceStream,probe::Hint};
    let src=MediaSourceStream::new(Box::new(file),Default::default());
    let format=symphonia::default::get_probe()
        .format(Hint::new().with_extension("mp3"),src,&Default::default(),&Default::default()).ok()?.format;
    let info=&format.default_track()?.codec_params;
    let sec=info.n_frames? as f64 / info.sample_rate? as f64;
    (sec.is_finite()&&sec>0.).then_some(sec)
}

fn prepare_one(path:PathBuf,premium:bool,side:u32)->Result<Item,String>{
    let name=path.file_name().ok_or("Выберите файл.")?.to_string_lossy().into_owned();
    if !valid_name(&name){return Err(format!("Недопустимое имя файла «{name}»."))}
    let mut options=File::options();
    options.read(true);
    #[cfg(windows)]{
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    let mut source=options.open(&path).map_err(|e|if e.kind()==ErrorKind::NotFound{
        format!("Файл «{name}» не найден.")
    }else{format!("Не удалось открыть файл «{name}». {e}")})?;
    let metadata=source.metadata().map_err(|e|e.to_string())?;
    if !metadata.is_file(){return Err("Папку отправить нельзя.".into())}
    let bytes=metadata.len();
    if bytes==0{return Err(format!("Нельзя отправить пустой файл «{name}»."))}
    if bytes>byte_limit(premium){
        return Err(format!("Файл «{name}» превышает ограничение {} МБ.",byte_limit(premium)/(1024*1024)));
    }
    let mut header=[0;32];
    let len=source.read(&mut header).map_err(|e|e.to_string())?;
    let header=&header[..len];
    let mime=mime_guess::from_path(&path).first_or_octet_stream().essence_str().to_owned();
    let mut item=Item{source:Source::Local(Arc::new(source)),name,mime,bytes,kind:Kind::File,
        width:0,height:0,seconds:0.,audio:false,streamable:false,preview:None,
        spoiler:false,caption:Default::default()};
    if header.get(4..8)==Some(b"ftyp"){
        mp4_info(&mut item,side);
    }else if item.mime=="audio/mpeg"{
        if let Some(seconds)=mp3_duration(item.open()?){
            item.audio=true;
            item.seconds=seconds;
            item.kind=Kind::Music;
        }
    }else if item.name.to_ascii_lowercase().ends_with(".tgs")&&header.starts_with(&[31,139]){
        item.kind=Kind::Sticker;
        item.mime="application/x-tgsticker".into();
    }else if let Ok(format)=image::guess_format(header)
        && let Ok(decoded)=item.image(){
        let (w,h)=(decoded.width(),decoded.height());
        let is_webp=format==image::ImageFormat::WebP;
        let animated=matches!(format,image::ImageFormat::Gif)
          || is_webp&&image::codecs::webp::WebPDecoder::new(BufReader::new(item.open()?))
            .is_ok_and(|d|d.has_animation());
        item.kind=if animated{Kind::Animated}
            else if ratio_allowed(w,h){Kind::Photo}
            else{Kind::File};
        item.width=w;
        item.height=h;
        item.mime=format.to_mime_type().into();
        item.preview=Some(preview(&decoded,side));
    }
    Ok(item)
}

pub(crate) fn prepare(paths:Vec<PathBuf>,premium:bool)->Result<Vec<Item>,String>{
    // Limit thumbnail memory for bulk selection. Full bytes stay on disk.
    let side=if paths.len()>32{128}else{616};
    paths.into_iter().map(|p|prepare_one(p,premium,side)).collect()
}
