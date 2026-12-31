//! Unicode emoji artwork. These are the versioned public archives referenced by
//! chat_helpers/emoji_sets_manager.cpp, not user sticker or custom emoji packs.
use super::{Client,Media};
use anyhow::{Context,Result,ensure};
use std::{io::{Cursor,Read},path::{Path,PathBuf},sync::{Arc,mpsc::Sender},time::Duration};

#[derive(Clone, Copy)]
pub struct Set {pub name:&'static str, post:i32, pub size:usize}
pub const SETS:[Set;4]=[
    Set{name:"Mac",post:0,size:0},
    Set{name:"Android",post:2774,size:8_455_034},
    Set{name:"Twemoji",post:2775,size:5_713_503},
    Set{name:"JoyPixels",post:2776,size:7_347_332},
];

const VERSION:u32=7;
const CELL:usize=72;
const ROW:usize=32;
const BYTES:usize=CELL*CELL*4;

// Keep only individually compressed glyphs resident. Keeping all 8 uncompressed
// atlases in the font closure would cost almost 80 MiB, even with no chat open.
pub struct Cells(Vec<Box<[u8]>>);
impl Cells {
    pub fn decode(&self,index:u32)->Option<image::RgbaImage>{
        let compressed=self.0.get(index as usize)?;
        let mut out=vec![0;BYTES];
        let mut decoder=flate2::Decompress::new(false);
        let status=decoder.decompress(compressed,&mut out,flate2::FlushDecompress::Finish).ok()?;
        if status!=flate2::Status::StreamEnd || decoder.total_out()!=BYTES as u64 {return None}
        image::RgbaImage::from_raw(CELL as u32,CELL as u32,out)
    }

    fn append(&mut self,image:image::RgbaImage,rows:usize)->Result<()> {
        ensure!(image.dimensions()==((ROW*CELL) as u32,(rows*CELL) as u32),"sprite dimensions");
        let mut encoder=flate2::Compress::new(flate2::Compression::fast(),false);
        let mut pixels=vec![0;BYTES];
        for cell in 0..rows*ROW {
            let offset=((cell/ROW)*(CELL*ROW)+(cell%ROW))*CELL*4;
            for (line,dst) in pixels.chunks_exact_mut(CELL*4).enumerate(){
                let src=offset+line*ROW*CELL*4;
                dst.copy_from_slice(&image.as_raw()[src..src+CELL*4]);
            }
            let mut bytes=Vec::with_capacity(BYTES+128);
            encoder.reset();
            let status=encoder.compress_vec(&pixels,&mut bytes,flate2::FlushCompress::Finish)?;
            ensure!(status==flate2::Status::StreamEnd && encoder.total_in()==BYTES as u64,"sprite compression");
            self.0.push(bytes.into_boxed_slice());
        }
        Ok(())
    }
}

fn config(data:&[u8],id:u8)->Result<()>{
    // Telegram accepts C/C++ comments outside strings. Do not strip e.g. a
    // double slash in a credit URL or join digits across a comment.
    let mut stripped=data.to_vec();
    let mut i=0;
    let mut string=false;
    while i<data.len(){
        if string && data[i]==b'\\' {i+=2;continue;}
        if data[i]==b'"' {string=!string;}
        if !string && data[i..].starts_with(b"//"){
            let end=i+data[i..].iter().position(|c|matches!(*c,b'\n'|b'\r')).unwrap_or(data.len()-i);
            stripped[i..end].fill(b' ');
            i=end;
        } else if !string && data[i..].starts_with(b"/*"){
            let end=i+4+data[i+2..].windows(2).position(|w|w==b"*/").context("invalid comment")?;
            stripped[i..end].fill(b' ');
            i=end;
        }else{i+=1;}
    }
    let value:serde_json::Value=serde_json::from_slice(&stripped)?;
    ensure!(value["id"]==id && value["version"]==VERSION,"emoji set version");
    Ok(())
}

fn unpack(bytes:&[u8],id:u8,count:usize,active:&impl Fn()->bool)->Result<Cells>{
    let mut archive=zip::ZipArchive::new(Cursor::new(bytes))?;
    let sheets=count.div_ceil(ROW*16);
    ensure!(sheets==8 && archive.len()<=32,"unexpected archive contents");
    // No archive path is ever used on disk. Bound decompression and check
    // encoded dimensions before allocating pixels, even on a local cache hit.
    let mut part=|name:&str,limit:u64|->Result<Vec<u8>>{
        let file=archive.by_name(name)?;
        let len=file.size();
        ensure!(len>0 && len<=limit && file.is_file(),"invalid emoji entry");
        let mut data=Vec::with_capacity(len as usize);
        file.take(len+1).read_to_end(&mut data)?;
        ensure!(data.len()==len as usize,"truncated emoji data");
        Ok(data)
    };
    config(&part("config.json",65536)?,id)?;
    let mut cells=Cells(Vec::with_capacity(count));
    for index in 0..sheets{
        ensure!(active(),"cancelled");
        let data=part(&format!("emoji_{}.webp",index+1),12*1024*1024)?;
        let rows=(count-index*ROW*16).div_ceil(ROW).min(16);
        let reader=||image::ImageReader::with_format(Cursor::new(&data),image::ImageFormat::WebP);
        ensure!(reader().into_dimensions()?==((ROW*CELL)as u32,(rows*CELL)as u32),"invalid sprite size");
        cells.append(reader().decode()?.into_rgba8(),rows)?;
    }
    cells.0.truncate(count);
    Ok(cells)
}

pub fn path(directory:&Path,id:u8)->PathBuf{
    directory.join(format!("set{id}-v{VERSION}.zip"))
}

pub enum Progress{Bytes(usize),Ready(Arc<Cells>)}
pub struct Load{
    pub account:i64,pub generation:u64,pub id:u8,
    pub directory:PathBuf,pub count:usize,pub updates:Sender<Progress>,
}
impl Load{
    pub fn cached(&self)->Result<Arc<Cells>>{
        let len=SETS.get(self.id as usize).filter(|s|s.size!=0).context("invalid set")?.size;
        let file=std::fs::File::open(path(&self.directory,self.id))?;
        ensure!(file.metadata()?.len()==len as u64,"cache size");
        let mut bytes=Vec::with_capacity(len);
        file.take(len as u64+1).read_to_end(&mut bytes)?;
        ensure!(bytes.len()==len,"cache length");
        Ok(Arc::new(unpack(&bytes,self.id,self.count,&||self.updates.send(Progress::Bytes(len)).is_ok())?))
    }

    pub async fn download(self,client:Client,latest:Arc<std::sync::atomic::AtomicU64>)->Result<()>{
        let set=SETS.get(self.id as usize).filter(|s|s.post>0).context("unknown set")?;
        let current=||self.generation==latest.load(std::sync::atomic::Ordering::SeqCst);
        let bytes=tokio::time::timeout(Duration::from_secs(120),async{
            let peer=client.resolve_username("tdhbcfiles").await?.context("missing emoji archive peer")?;
            let peer=peer.to_ref().await.map_err(anyhow::Error::from_boxed)?.context("emoji archive inaccessible")?;
            let messages=client.get_messages_by_id(peer,&[set.post]).await?;
            let Some(Media::Document(doc))=messages.first().and_then(Option::as_ref).and_then(|m|m.media()) else{
                anyhow::bail!("missing emoji archive");
            };
            ensure!(doc.size()==Some(set.size),"wrong archive size");
            let mut chunks=client.iter_download(&doc);
            let mut bytes=Vec::with_capacity(set.size);
            while let Some(chunk)=chunks.next().await?{
                ensure!(current() && chunk.len()<=set.size-bytes.len() && !chunk.is_empty(),"invalid emoji download");
                bytes.extend_from_slice(&chunk);
                ensure!(self.updates.send(Progress::Bytes(bytes.len())).is_ok(),"cancelled");
            }
            ensure!(bytes.len()==set.size,"incomplete archive");
            Ok::<_,anyhow::Error>(bytes)
        }).await??;
        tokio::task::spawn_blocking(move||{
            let active=||self.generation==latest.load(std::sync::atomic::Ordering::SeqCst)
                && self.updates.send(Progress::Bytes(bytes.len())).is_ok();
            let cells=unpack(&bytes,self.id,self.count,&active)?;
            ensure!(active(),"cancelled");
            crate::storage::atomic::write_atomic(&path(&self.directory,self.id),&bytes)?;
            let _=self.updates.send(Progress::Ready(Arc::new(cells)));
            Ok(())
        }).await?
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn config_matching_is_strict_and_understands_comments(){
        assert!(config(br#"{// name
          "title":"https://example.org/\"/*", "id":1, /* valid */ "version":7}"#,1).is_ok());
        assert!(config(br#"{"version":6,"id":1}"#,1).is_err());
        assert!(config(br#"{"version":7,"id":3}"#,2).is_err());
        assert!(config(br#"{"version":7,"id":2} /*"#,2).is_err());
    }
    #[test]
    fn cells_survive_conversion_in_row_major_order(){
        use image::{GenericImageView,RgbaImage};
        let mut cells=Cells(Vec::new());
        let sheet=RgbaImage::from_fn(32*72,144,|x,y|image::Rgba([(x/72)as u8,(y/72)as u8,x as u8, y as u8]));
        cells.append(sheet.clone(),2).unwrap();
        for n in [0,7,31,32,63]{
            assert_eq!(cells.decode(n).unwrap(),sheet.view((n%32)*72,(n/32)*72,72,72).to_image());
        }
        assert!(cells.decode(64).is_none());
    }
    #[test]
    fn archive_is_bounded_before_image_decode_and_never_extracts_paths(){
        use std::io::Write;
        let mut archive=zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name,bytes) in [("../config.json",b"{}".as_slice()),("config.json",br#"{"version":7,"id":2}"#),("emoji_1.webp",include_bytes!("../../assets/emoji/set2_preview.webp"))]{
            archive.start_file(name,zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(bytes).unwrap();
        }
        let data=archive.finish().unwrap().into_inner();
        assert!(unpack(&data,2,3750,&||true).err().unwrap().to_string().contains("sprite size"));
    }
}
