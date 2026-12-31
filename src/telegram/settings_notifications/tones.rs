//! Telegram/SourceFiles/{api/api_ringtones,boxes/ringtones_box}.cpp.
use super::super::{channel_settings,media};
use anyhow::{Result,Context,ensure};
use grammers_client::Client;
use grammers_tl_types::{enums as e,functions::account as rpc,types as t};
use std::{path::PathBuf,sync::Arc};

pub(crate) enum Request {
    Play(i64),
    Upload(PathBuf),
    Remove(i64),
}
#[derive(Clone,Debug)]
pub(crate) enum Reply {
    Audio(i64,Result<Arc<[i16]>,String>),
    Changed(Result<(Option<i64>,Vec<(i64,String)>),String>),
}

pub(crate) async fn run(client:&Client,request:Request)->Reply {
    match request {
        Request::Play(id)=>Reply::Audio(id,download(client,id).await.map_err(|error|error.to_string())),
        request=>Reply::Changed(change(client,request).await.map_err(|error|error.to_string())),
    }
}

pub(crate) fn title(doc:&t::Document)->String {
    let filename=doc.attributes.iter().find_map(|attr|match attr{
        e::DocumentAttribute::Filename(a) if !a.file_name.is_empty()=>Some(a.file_name.as_str()),_=>None
    });
    if let Some(filename)=filename
        && !filename.starts_with('.') {
        return filename.rsplit_once('.').filter(|(_,ext)|!ext.is_empty()).map_or(filename,|v|v.0).into()
    }
    let kind=doc.attributes.iter().find_map(|attr|match attr{
        e::DocumentAttribute::Audio(audio)=>Some(if audio.voice{"Голосовое сообщение "}else{"Аудиофайл "}),_=>None
    }).unwrap_or("");
    let Some(date)=super::super::clock::local_time(i64::from(doc.date))else{return kind.trim_end().to_owned()};
    format!("{kind}{} в {}",crate::model::full_day(date,i32::MIN),date.format("%-H:%M"))
}

async fn saved(client:&Client,id:i64)->Result<t::Document>{
    let rows=client.invoke(&rpc::GetSavedRingtones{hash:0}).await?;
    if let e::account::SavedRingtones::Ringtones(list)=rows{
        for raw in list.ringtones{
            if let e::Document::Document(doc)=raw&&doc.id==id{return Ok(doc)}
        }
    }
    anyhow::bail!("Этот звук больше недоступен.")
}

async fn download(client:&Client,id:i64)->Result<Arc<[i16]>>{
    const CAP:usize=2*1024*1024;
    let doc=saved(client,id).await?;
    let size=usize::try_from(doc.size)?;
    ensure!(size>0&&size<=CAP,"Неверный размер звукового файла.");
    let document=media::from_raw_document(doc.into());
    let mut bytes=Vec::with_capacity(size);
    let mut parts=client.iter_download(&document);
    while let Some(chunk)=parts.next().await?{
        ensure!(bytes.len()+chunk.len()<=size,"Неверный размер звукового файла.");
        bytes.extend_from_slice(&chunk);
    }
    ensure!(bytes.len()==size,"Не удалось получить весь файл.");
    tokio::task::spawn_blocking(move||crate::media::chime::ringtone(&bytes)).await?
}

pub(in crate::telegram) fn documents(docs:Vec<e::Document>)->Vec<(i64,String)>{
    docs.into_iter().filter_map(|d|match d{e::Document::Document(doc)=>Some((doc.id,title(&doc))),_=>None}).collect()
}

pub(in crate::telegram) async fn upload(client:&Client,path:PathBuf)->Result<i64>{
    use std::io::Read;
    let config=channel_settings::config_numbers(client).await;
    let max=config.get("ringtone_size_max").copied().unwrap_or(100*1024).clamp(1,2*1024*1024) as usize;
    let seconds=config.get("ringtone_duration_max").copied().unwrap_or(5).clamp(1,30) as usize;
    let (name,bytes,mime)=tokio::task::spawn_blocking(move||{
        let file=std::fs::File::open(&path)?;
        ensure!(file.metadata()?.is_file(),"Выберите звуковой файл.");
        let mut bytes=Vec::new();
        file.take((max+1) as u64).read_to_end(&mut bytes)?;
        let mime=validate(&bytes,max,seconds)?;
        let name=path.file_name().and_then(|s|s.to_str()).context("Невозможно получить имя файла.")?.to_owned();
        Ok::<_,anyhow::Error>((name,bytes,mime))
    }).await??;
    // Upload only the bytes validated above, even if the path is replaced.
    let mut input=&bytes[..];
    let file=client.upload_stream(&mut input,bytes.len(),name.clone()).await?;
    let e::Document::Document(doc)=client.invoke(&rpc::UploadRingtone{
        file:file.raw,file_name:name,mime_type:mime.into()
    }).await? else {anyhow::bail!("Telegram не вернул загруженный звук.")};
    Ok(doc.id)
}

fn validate(bytes:&[u8],max:usize,seconds:usize)->Result<&'static str>{
    ensure!(bytes.len()<=max,"Размер звука не должен превышать {} КБ.",max/1024);
    let pcm=crate::media::chime::ringtone(bytes).context("Не удалось прочитать звуковой файл.")?;
    ensure!(pcm.len()<=seconds*crate::media::voice::RATE,"Длительность звука не должна превышать {seconds} с.");
    Ok(if bytes.starts_with(b"OggS"){"audio/ogg"}else{"audio/mpeg"})
}

async fn change(client:&Client,request:Request)->Result<(Option<i64>,Vec<(i64,String)>)>{
    let picked=match request{
        Request::Upload(path)=>Some(upload(client,path).await?),
        Request::Remove(id)=>{
            let doc=saved(client,id).await?;
            client.invoke(&rpc::SaveRingtone{
                id:t::InputDocument{id:doc.id,access_hash:doc.access_hash,file_reference:doc.file_reference}.into(),unsave:true,
            }).await?;
            None
        }
        Request::Play(_)=>unreachable!(),
    };
    Ok((picked,super::super::channel_tools::saved_tones(client).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_valid_bounded_recordings_reach_the_uploader(){
        let sound=include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/sounds/msg_incoming.mp3");
        assert_eq!(validate(sound,sound.len(),5).unwrap(),"audio/mpeg");
        assert!(validate(sound,sound.len()-1,5).is_err());
        assert!(validate(sound,sound.len(),0).is_err());
        assert!(validate(b"not an mp3",1024,5).is_err());
    }
}
