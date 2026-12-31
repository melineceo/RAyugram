use super::*;
use super::super::{Client,Event, EventSender, PeerRef,PeerId,SqliteSession,chat_and_message,entities,forum,rpc_error,story_peer};
use tl::functions::messages as f;

enum Content{File(File),Memory(Vec<u8>)}
struct Upload{
    content:Content,
    name:String,
    mime:String,
    sticker:bool,
    photo:bool,
}

fn scaled(mut image:DynamicImage,side:u32)->DynamicImage{
    if image.width().max(image.height())>side{
        image=image.resize(side,side,image::imageops::FilterType::Triangle);
    }
    image
}
fn jpeg(image:DynamicImage,quality:u8)->Result<Vec<u8>,String>{
    let mut out=Vec::new();
    let mut rgba=image.into_rgba8();
    for p in rgba.pixels_mut(){
        let alpha=p[3] as u16;
        if alpha!=255{
            for value in &mut p.0[..3]{
                *value=(255-((255-*value as u16)*alpha+127)/255) as u8;
            }
            p[3]=255;
        }
    }
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out,quality)
        .encode_image(&DynamicImage::ImageRgba8(rgba).into_rgb8()).map_err(|e|e.to_string())?;
    Ok(out)
}
fn encode(item:&Item,way:Way,sticker:bool)->Result<Upload,String>{
    if sticker{
        let image=scaled(item.image()?,512).into_rgba8();
        let mut data=Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut data)
            .encode(image.as_raw(),image.width(),image.height(),image::ExtendedColorType::Rgba8).map_err(|e|e.to_string())?;
        if data.len()>512*1024{return Err("Стикер не должен превышать 512 КБ.".into())}
        return Ok(Upload{content:Content::Memory(data),name:"sticker.webp".into(),mime:"image/webp".into(),sticker:true,photo:false});
    }
    if item.kind==Kind::Photo&&way.photos{
        let image=scaled(item.image()?,if way.large{LARGE_SIDE}else{STANDARD_SIDE});
        return Ok(Upload{content:Content::Memory(jpeg(image,95)?),name:"photo.jpg".into(),mime:"image/jpeg".into(),sticker:false,photo:true});
    }
    let content=match &item.source{
        Source::Local(_)=>Content::File(item.open()?),
        Source::SavedGif(_)=>return Err("Сохранённая GIF не требует загрузки".into()),
        Source::EditedGif(bytes,edit)=>Content::Memory(crate::telegram::stickers::video::edit::encode(
            bytes,*edit,(item.width,item.height)).map_err(|e|e.to_string())?),
        Source::Image(image)=>{
            use image::ImageEncoder;
            let mut data=Vec::new();
            image::codecs::png::PngEncoder::new(&mut data)
            .write_image(image.as_raw(),image.width(),image.height(),image::ExtendedColorType::Rgba8)
            .map_err(|e|e.to_string())?;
            Content::Memory(data)
        }
    };
    Ok(Upload{content,name:item.name.clone(),mime:item.mime.clone(),sticker:item.sticker()&&!way.photos,photo:false})
}

async fn upload(client:&Client,name:String,content:Content)->Result<e::InputFile,String>{
    let error=|e:std::io::Error|format!("Не удалось загрузить файл. {e}");
    let file=match content{
        Content::Memory(bytes)=>{
            let size=bytes.len();
            client.upload_stream(&mut std::io::Cursor::new(bytes),size,name).await.map_err(error)?
        }
        Content::File(f)=>{
            let size=f.metadata().map_err(error)?.len();
            client.upload_stream(&mut tokio::fs::File::from_std(f),size as usize,name).await.map_err(error)?
        }
    };
    Ok(file.raw)
}

struct Uploaded{
    file:e::InputFile,
    thumb:Option<e::InputFile>,
    name:String,
    mime:String,
    sticker:bool,
    photo:bool,
}
fn media(item:&Item,way:Way,uploaded:Uploaded)->e::InputMedia{
    let Uploaded{file,thumb,name,mime,sticker,photo}=uploaded;
    let spoiler=item.spoiler && item.spoiler_allowed(way) && !sticker;
    if photo{
        return t::InputMediaUploadedPhoto{spoiler,file,stickers:None,ttl_seconds:None,live_photo:false,video:None}.into()
    }
    let mut attributes=vec![t::DocumentAttributeFilename{file_name:name}.into()];
    let force_file=if sticker{
        attributes.push(t::DocumentAttributeSticker{
            mask:false,alt:String::new(),stickerset:e::InputStickerSet::Empty,mask_coords:None,
        }.into());
        false
    }else if (item.kind==Kind::Video||matches!(item.source,Source::EditedGif(..)))&&way.photos{
        if item.kind==Kind::Animated{attributes.push(e::DocumentAttribute::Animated);}
        attributes.push(t::DocumentAttributeVideo{
            round_message:false,supports_streaming:item.streamable,nosound:!item.audio,
            duration:item.seconds,w:item.width as i32,h:item.height as i32,preload_prefix_size:None,
            video_start_ts:None,video_codec:None,
        }.into());
        false
    }else if item.kind==Kind::Music{
        attributes.push(t::DocumentAttributeAudio{
            voice:false,duration:item.seconds.ceil() as i32,title:None,performer:None,waveform:None,
        }.into());
        false
    }else if item.kind==Kind::Animated&&way.photos{
        attributes.push(e::DocumentAttribute::Animated);
        false
    }else{true};
    t::InputMediaUploadedDocument{
        nosound_video:item.kind==Kind::Video&&way.photos&&!item.audio,
        force_file,spoiler,file,thumb,mime_type:mime,attributes,stickers:None,video_cover:None,video_timestamp:None,ttl_seconds:None,
    }.into()
}

fn video_thumbnail(item:&Item)->Option<Vec<u8>>{
    if !matches!(item.kind,Kind::Video|Kind::Animated){return None}
    let preview=item.preview.as_deref()?;
    let rgb=image::RgbImage::from_fn(preview.width() as u32,preview.height() as u32,|x,y|{
        let c=preview[(x as usize,y as usize)];
        image::Rgb([c.r(),c.g(),c.b()])
    });
    let bytes=jpeg(scaled(DynamicImage::ImageRgb8(rgb),320),82).ok()?;
    (bytes.len()<200*1024).then_some(bytes)
}
fn saved_gif(item:&Item)->Option<e::InputMedia>{
    let Source::SavedGif(gif)=&item.source else{return None};
    let mut media:e::InputMedia=gif.doc.to_raw_input_media().into();
    if let e::InputMedia::Document(doc)=&mut media{doc.spoiler=item.spoiler;}
    Some(media)
}

pub(in crate::telegram) async fn stage(client:&Client,peer:PeerRef,item:&Item,way:Way,sticker:bool,album:bool,
    current:&(impl Fn()->bool+Sync))->Result<e::InputMedia,String>{
    if let Some(media)=saved_gif(item){
        guard(current)?;
        return Ok(media);
    }
    let selected=item.clone();
    let (encoded,thumb)=tokio::task::spawn_blocking(move||(encode(&selected,way,sticker),video_thumbnail(&selected)))
        .await.map_err(|err|err.to_string())?;
    let Upload{content,name,mime,sticker,photo}=encoded?;
    guard(current)?;
    let file=upload(client,name.clone(),content).await?;
    guard(current)?;
    let thumb=match thumb{
        None=>None,
        Some(bytes)=>Some(upload(client,"thumb.jpg".into(),Content::Memory(bytes)).await?),
    };
    let mut media=media(item,way,Uploaded{file,thumb,name,mime,sticker,photo});
    if album{
        guard(current)?;
        // sendMultiMedia only accepts existing media references.
        let raw=client.invoke(&f::UploadMedia{business_connection_id:None,peer:peer.into(),media}).await
            .map_err(|e|rpc_error(&e))?;
        media=grammers_client::media::Media::from_raw(raw).and_then(|m|m.to_raw_input_media())
            .ok_or("Telegram не подтвердил загрузку вложения.")?;
        let spoiler=item.spoiler&&item.spoiler_allowed(way);
        match &mut media{
            e::InputMedia::Photo(p)=>p.spoiler=spoiler,
            e::InputMedia::Document(d)=>d.spoiler=spoiler,
            _=>return Err("Не удалось добавить вложение в альбом.".into()),
        }
    }
    Ok(media)
}

enum Send{One(f::SendMedia),Album(f::SendMultiMedia)}
fn request(peer:PeerRef,batch:&Batch,mut staged:Vec<t::InputSingleMedia>)->Result<Send,String>{
    let target=batch.target;
    let mut reply_to=if let Some(direct)=&batch.direct_peer{
        Some(crate::telegram::saved::direct_reply(direct.clone(),target.reply))
    }else{forum::reply(target.topic.unwrap_or(forum::GENERAL),target.reply)};
    crate::telegram::reply::Details::apply(batch.details.as_ref(),target.chat,&mut reply_to)?;
    let silent=batch.silent;
    let schedule_date=batch.schedule;
    let invert_media=batch.invert;
    let peer=peer.into();
    if staged.len()==1{
        let part=staged.remove(0);
        Ok(Send::One(f::SendMedia{
            silent,background:false,clear_draft:!batch.target.queue,noforwards:false,update_stickersets_order:false,
            invert_media,allow_paid_floodskip:false,peer,reply_to,media:part.media,message:part.message,
            random_id:part.random_id,reply_markup:None,entities:part.entities,schedule_date,
            schedule_repeat_period:batch.repeat,send_as:target.send_as()?,quick_reply_shortcut:None,effect:None,
            allow_paid_stars:None,suggested_post:None,
        }))
    }else if (2..=ALBUM_LIMIT).contains(&staged.len())&&batch.repeat.is_none(){
        Ok(Send::Album(f::SendMultiMedia{
            silent,background:false,clear_draft:!batch.target.queue,noforwards:false,update_stickersets_order:false,
            invert_media,allow_paid_floodskip:false,peer,reply_to,multi_media:staged.into_iter().map(Into::into).collect(),
            schedule_date,send_as:target.send_as()?,quick_reply_shortcut:None,effect:None,allow_paid_stars:None,
        }))
    }else{Err("Проверьте параметры альбома.".into())}
}
fn guard(current:&impl Fn()->bool)->Result<(),String>{
    current().then_some(()).ok_or_else(||"Сеанс изменился.".into())
}

pub(in crate::telegram) async fn send(client:&Client,session:&SqliteSession,events:&EventSender,
    batch:&Batch,known:Option<PeerRef>,current:impl Fn()->bool+Sync)->Result<(),String>{
    guard(&current)?;
    batch.validate()?;
    let target=batch.target;
    let peer=if let Some(p)=known{p}
        else if target.chat==target.account{PeerRef{id:PeerId::self_user(),auth:Default::default()}}
        else{story_peer(session,None,target.chat).await.map_err(|_|"Чат ещё не синхронизирован.".to_owned())?};
    let mut delivered=0;
    let result=async{
        for part in parts(&batch.items,batch.way){
            let mut staged=Vec::with_capacity(part.range.len());
            for item in &batch.items[part.range]{
                guard(&current)?;
                let media=stage(client,peer,item,batch.way,batch.sticker,part.album!=Album::Single,&current).await?;
                staged.push(t::InputSingleMedia{
                    media,random_id:uuid::Uuid::new_v4().as_u64_pair().1 as i64,
                    message:item.caption.text.clone(),entities:entities::to_tl(&item.caption),
                });
            }
            let random:Vec<_>=staged.iter().map(|m|m.random_id).collect();
            guard(&current)?;
            target.check_date(batch.schedule,batch.repeat)?;
            let updates=match request(peer,batch,staged)?{
                Send::One(req)=>client.invoke(&req).await,
                Send::Album(req)=>client.invoke(&req).await,
            }.map_err(|e|rpc_error(&e))?;
            delivered+=random.len();
            if batch.schedule.is_none()&&current(){
                let ids=message_ids(updates,&random);
                if !ids.is_empty()&&let Ok(messages)=client.get_messages_by_id(peer,&ids).await{
                    for m in messages.into_iter().flatten(){
                        if current()&&let Some((chat,message))=chat_and_message(&m,None){
                            events.send(Event::NewMessage{chat,message,notification:None});
                        }
                    }
                }
            }
        }
        Ok(())
    }.await;
    result.map_err(|error:String|if delivered==0{error}else{
        format!("Отправлено файлов {delivered} из {}. {error}",batch.items.len())
    })
}

fn message_ids(updates:e::Updates,random:&[i64])->Vec<i32>{
    let updates=match updates{
        e::Updates::Updates(data)=>data.updates,
        e::Updates::Combined(data)=>data.updates,
        e::Updates::UpdateShort(data)=>vec![data.update],
        e::Updates::UpdateShortSentMessage(data)=>return vec![data.id],
        _=>return vec![],
    };
    random.iter().filter_map(|&expected|updates.iter().find_map(|u|match u{
        e::Update::MessageId(r) if r.random_id==expected&&r.id>0=>Some(r.id),
        _=>None
    })).collect()
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::storage::downloads::tests::Temp;
    use std::fs;

    fn image(w:u32,h:u32)->Item{
        Item::from_image(RgbaImage::from_pixel(w,h,image::Rgba([10,50,220,128])))
    }
    fn batch()->Batch{
        Batch{details:None,target:Target{author:None,queue:false,account:7,generation:8,chat:77,topic:Some(29),direct:None,reply:Some(53)},direct_peer:None,
            items:vec![image(16,24)],way:Way::default(),sticker:false,invert:true,
            silent:true,schedule:Some(1234567890),repeat:None,premium:false,draft:"подпись".into()}
    }
    fn peer()->PeerRef{
        PeerRef{id:PeerId::self_user(),auth:Default::default()}
    }
    fn part(id:i64)->t::InputSingleMedia{
        t::InputSingleMedia{media:t::InputMediaPhoto{spoiler:true,live_photo:false,video:None,
            id:t::InputPhoto{id,access_hash:42,file_reference:vec![1,2,3]}.into(),ttl_seconds:None}.into(),
            message:format!("часть {id}"),random_id:id,entities:None}
    }

    #[test]
    fn saved_gif_retains_reference_and_spoiler_without_an_upload(){
        let mut item=Item::saved_gif(crate::telegram::stickers::test_item(89));
        item.spoiler=true;
        assert!(item.spoiler_allowed(Way::default()));
        assert!(matches!(saved_gif(&item),Some(e::InputMedia::Document(d)) if d.spoiler&&
            matches!(d.id,e::InputDocument::Document(ref id) if id.id==89)));
    }

    #[test]
    fn jpeg_limits_and_sticker_use_real_media(){
        let item=image(1430,128);
        assert!(item.high_quality());
        for large in [false,true]{
            let out=encode(&item,Way{large,..Default::default()},false).unwrap();
            let Content::Memory(buf)=out.content else{panic!()};
            assert_eq!(image::guess_format(&buf).unwrap(),image::ImageFormat::Jpeg);
            let rgb=image::load_from_memory(&buf).unwrap().to_rgb8();
            assert_eq!(rgb.width(),if large{1430}else{1280});
            assert!(rgb.get_pixel(0,0).0[0]>120,"alpha must flatten to white");
        }
        let out=encode(&item,Way::default(),true).unwrap();
        assert!(out.sticker);
        let Content::Memory(buf)=out.content else{panic!()};
        assert_eq!(image::guess_format(&buf).unwrap(),image::ImageFormat::WebP);
        assert_eq!(image::load_from_memory(&buf).unwrap().width(),512);
    }

    #[test]
    fn album_captions_group_boundaries_and_ungrouped_files(){
        let file=image(10,15);
        let mut items=vec![file.clone();12];
        let mut way=Way::default();
        let result=parts(&items,way);
        assert_eq!(result.len(),2);
        assert_eq!(result[0].range,0..10);
        assert_eq!(result[1].range,10..12);
        assert_eq!(caption_index(&items,way),Some(10));
        assert!(!invert_allowed(&items,way));
        way.photos=false;
        assert_eq!(caption_index(&items,way),Some(11));
        items[7].kind=Kind::Music;
        items[8].kind=Kind::Music;
        let result=parts(&items,way);
        assert_eq!(result.len(),3);
        assert_eq!(result[1].range,7..9);
        assert_eq!(result[1].album,Album::Music);
        way.group=false;
        assert_eq!(parts(&items,way).len(),12);
        items[11].kind=Kind::Sticker;
        assert_eq!(caption_index(&items,way),None);
    }

    #[test]
    fn selection_keeps_original_handle_rename_and_content(){
        let dir=Temp::new();
        let path=dir.0.join("report.txt");
        fs::write(&path,b"preview bytes").unwrap();
        let mut item=prepare(vec![path.clone()],false).unwrap().remove(0);
        assert_eq!(item.kind,Kind::File);
        assert!(!item.rename("..\\secret"));
        assert!(item.rename("title"));
        assert_eq!(item.name,"title.txt");
        let replaced=dir.0.join("renamed.txt");
        if fs::rename(&path,&replaced).is_ok(){
            fs::write(&path,b"replacement").unwrap();
        }
        let out=encode(&item,Way::default(),false).unwrap();
        assert_eq!(out.name,"title.txt");
        let Content::File(mut file)=out.content else{panic!()};
        let mut bytes=Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(&bytes,b"preview bytes");
        let empty=dir.0.join("empty");
        fs::write(&empty,b"").unwrap();
        assert!(prepare(vec![empty],false).is_err());
        assert!(prepare(vec![dir.0.clone()],false).is_err());
    }

    #[test]
    fn local_mp4_keeps_video_attributes_and_cover_instead_of_uploading_as_photo(){
        let path=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/ui/stories/test-h264.mp4");
        let mut video=prepare(vec![path],false).unwrap().remove(0);
        assert_eq!(video.kind,Kind::Video);
        assert!(video.seconds>0.&&video.preview.is_some());
        let thumb=video_thumbnail(&video).unwrap();
        assert_eq!(image::guess_format(&thumb).unwrap(),image::ImageFormat::Jpeg);
        video.spoiler=true;
        let upload=||Uploaded{
            file:t::InputFile{id:1,parts:1,name:"v.mp4".into(),md5_checksum:String::new()}.into(),
            thumb:None,name:video.name.clone(),mime:video.mime.clone(),sticker:false,photo:false,
        };
        let e::InputMedia::UploadedDocument(doc)=media(&video,Way::default(),upload())else{panic!()};
        assert!(doc.spoiler&&!doc.force_file);
        assert!(doc.attributes.iter().any(|v|matches!(v,e::DocumentAttribute::Video(v) if v.w>0&&v.h>0&&v.duration>0.)));
        let e::InputMedia::UploadedDocument(doc)=media(&video,Way{photos:false,..Default::default()},upload())else{panic!()};
        assert!(doc.force_file);
    }

    #[test]
    fn channel_messages_include_the_peer_even_on_album_replies(){
        let mut b=batch();
        b.target.direct=Some(86);
        assert!(b.validate().is_err());
        b.direct_peer=Some(t::InputPeerUser{user_id:86,access_hash:12}.into());
        assert!(b.validate().is_err());
        b.target.topic=None;
        b.target.reply=None;
        b.target.direct=Some(87);
        assert!(b.validate().is_err());
        b.target.direct=Some(86);
        b.validate().unwrap();
        let Send::One(req)=request(peer(),&b,vec![part(3)]).unwrap()else{panic!()};
        assert!(matches!(req.reply_to,Some(e::InputReplyTo::MonoForum(r))
            if matches!(&r.monoforum_peer_id,e::InputPeer::User(u) if u.user_id==86)));
        b.items.push(image(40,40));
        b.target.reply=Some(538);
        b.validate().unwrap();
        let Send::Album(req)=request(peer(),&b,vec![part(8),part(9)]).unwrap()else{panic!()};
        assert!(matches!(req.reply_to,Some(e::InputReplyTo::Message(r))
            if r.top_msg_id.is_none()&&r.reply_to_msg_id==538
            &&matches!(&r.monoforum_peer_id,Some(e::InputPeer::User(u)) if u.user_id==86)));
    }

    #[test]
    fn send_as_is_bound_to_the_room_for_single_files_and_albums(){
        use crate::telegram::channel_tools::send_as::{Author,Room};
        let mut b=batch();
        let dest=PeerRef{id:PeerId::channel_unchecked(11),auth:Default::default()};
        b.target.chat=dest.id.bot_api_dialog_id().unwrap();
        let room=Room{account:b.target.account,generation:b.target.generation,chat:b.target.chat};
        b.target.author=Some(Author::fixture(room,None));
        b.validate().unwrap();
        let Send::One(one)=request(dest,&b,vec![part(3)]).unwrap()else{panic!()};
        assert!(matches!(one.send_as,Some(e::InputPeer::PeerSelf)));
        b.target.author=Some(Author::fixture(room,Some(19)));
        b.items.push(image(15,12));
        b.validate().unwrap();
        let Send::Album(album)=request(dest,&b,vec![part(3),part(4)]).unwrap()else{panic!()};
        assert!(matches!(album.send_as,Some(e::InputPeer::Channel(channel)) if channel.channel_id==19));
        b.target.generation+=1;
        assert!(b.validate().is_err());
        assert!(request(dest,&b,vec![part(3),part(4)]).is_err());
    }

    #[test]
    fn tl_batch_matches_topic_schedule_and_never_sets_a_charge(){
        let mut b=batch();
        b.repeat=Some(86400);
        b.validate().unwrap();
        let Send::One(req)=request(peer(),&b,vec![part(3)]).unwrap()else{panic!()};
        assert_eq!(req.random_id,3);
        assert!(req.silent&&req.invert_media&&req.allow_paid_stars.is_none()&&!req.allow_paid_floodskip);
        assert_eq!(req.schedule_repeat_period,Some(86400));
        assert!(matches!(req.reply_to,Some(e::InputReplyTo::Message(r))if
            r.reply_to_msg_id==53&&r.top_msg_id==Some(29)));
        b.items.push(image(15,12));
        assert!(b.validate().is_err());
        b.repeat=None;
        b.validate().unwrap();
        let Send::Album(req)=request(peer(),&b,vec![part(1),part(2)]).unwrap()else{panic!()};
        assert!(req.silent&&req.invert_media&&req.allow_paid_stars.is_none()&&!req.allow_paid_floodskip);
        assert_eq!(req.schedule_date,b.schedule);
        assert_eq!(req.multi_media.len(),2);
        assert!(matches!(&req.multi_media[0],e::InputSingleMedia::Media(m) if m.random_id==1&&m.message=="часть 1"));
        assert!(matches!(req.reply_to,Some(e::InputReplyTo::Message(r)) if r.top_msg_id==Some(29)));
        b.items[0].caption.text="🙂".repeat(513);
        assert!(b.validate().is_err());
        b.premium=true;
        b.validate().unwrap();
        assert!(guard(&||false).is_err());
    }

    #[test]
    fn update_ids_are_matched_by_random_id_in_selection_order(){
        let updates=t::Updates{
            updates:vec![(2,40),(9,99),(1,39)].into_iter().map(|(random_id,id)|
                t::UpdateMessageId{random_id,id}.into()).collect(),
            users:vec![],chats:vec![],date:0,seq:0
        }.into();
        assert_eq!(message_ids(updates,&[1,2]),vec![39,40]);
    }
}
