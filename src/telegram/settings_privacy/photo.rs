//! Public profile photo. The regular profile photo is never the target here.
use grammers_client::{Client,media::Photo};
use grammers_tl_types::{types as t,enums as e,functions as f};
use std::{io::Cursor,sync::Arc};
use crate::telegram::{media,rpc_error};

pub enum Request {
    Load,
    Save{expected:Option<i64>, jpeg:Option<Arc<[u8]>>},
}

pub type Reply=Result<Option<(i64,Option<image::RgbaImage>)>,String>;

fn upload(file:e::InputFile)->f::photos::UploadProfilePhoto{
    f::photos::UploadProfilePhoto{
        fallback:true,bot:None,file:Some(file),video:None,video_start_ts:None,video_emoji_markup:None
    }
}

fn remove(photo:t::Photo)->f::photos::DeletePhotos{
    f::photos::DeletePhotos{
        id:vec![t::InputPhoto{id:photo.id,access_hash:photo.access_hash,file_reference:photo.file_reference}.into()]
    }
}

fn matches_target(expected:Option<i64>,now:Option<i64>)->Result<(),String>{
    if now==expected{Ok(())}else{Err("Публичное фото изменилось. Откройте настройки фотографии заново.".into())}
}

pub(in crate::telegram) async fn run(client:&Client,request:Request)->Reply{
    let e::users::UserFull::Full(result)=client.invoke(&f::users::GetFullUser{id:e::InputUser::UserSelf})
        .await.map_err(|e|rpc_error(&e))?;
    let e::UserFull::Full(user)=result.full_user;
    let current=match user.fallback_photo{
        Some(e::Photo::Photo(photo))=>Some(photo),
        _=>None,
    };
    match request{
        Request::Load=>{
            let Some(photo)=current else{return Ok(None)};
            let id=photo.id;
            let source=Photo::from_raw(photo.into());
            // Keep ownership information even if there is no cached thumbnail.
            let thumbnail=if let Ok(bytes)=media::download_with_limit(client,&source,16*1024*1024).await{
                tokio::task::spawn_blocking(move||crate::media::decode_avatar(&bytes)).await.ok().flatten()
            }else{None};
            Ok(Some((id,thumbnail)))
        }
        Request::Save{expected,jpeg}=>{
            matches_target(expected,current.as_ref().map(|photo|photo.id))?;
            if let Some(bytes)=jpeg{
                let size=bytes.len();
                let file=client.upload_stream(&mut Cursor::new(bytes),size,"public.jpg".into())
                    .await.map_err(|e|format!("Не удалось загрузить фотографию. {e}"))?;
                client.invoke(&upload(file.raw)).await.map_err(|e|rpc_error(&e))?;
            }else if let Some(photo)=current{
                let id=photo.id;
                if matches!(user.profile_photo, Some(e::Photo::Photo(main)) if main.id==id){
                    return Err("Не удалось отделить основную фотографию от публичной.".into());
                }
                let deleted=client.invoke(&remove(photo)).await.map_err(|e|rpc_error(&e))?;
                if !deleted.contains(&id){return Err("Не удалось удалить публичную фотографию.".into());}
            }
            Ok(None)
        }
    }
}

#[test]
fn public_upload_has_fallback_flag_and_rejects_stale_target(){
    let file=t::InputFile{id:41,parts:1,name:"public.jpg".into(),md5_checksum:String::new()};
    let request=upload(file.into());
    assert!(request.fallback&&request.bot.is_none()&&request.video.is_none()&&request.file.is_some());
    assert!(matches_target(None,None).is_ok());
    assert!(matches_target(None,Some(77)).is_err());
    assert!(matches_target(Some(76),Some(77)).is_err());
    assert!(matches_target(Some(77),None).is_err());
}
