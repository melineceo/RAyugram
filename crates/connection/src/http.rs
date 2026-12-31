//! Telegram's HTTP transport: POST single MTProto envelopes to the DC's /api.
//! A private size prefix preserves boundaries across the local async stream.
use crate::{Proxy,wire::LIMIT};
use grammers_mtproto::{DequeBuffer,transport::{Error,Transport,UnpackedOffset}};
use grammers_mtsender::NetStream;
use reqwest::{Client, RequestBuilder, redirect::Policy};
use std::{io, net::SocketAddr, time::Duration};
use tokio::{io::{AsyncReadExt,AsyncWriteExt},sync::mpsc,task::JoinSet};

pub(crate) struct Frames;
impl Transport for Frames{
    fn pack(&mut self,buf:&mut DequeBuffer<u8>){buf.extend_front(&(buf.len() as u32).to_le_bytes());}
    fn unpack(&mut self,b:&mut [u8])->Result<UnpackedOffset,Error>{
        let size=u32::from_le_bytes(b.get(..4).ok_or(Error::MissingBytes)?.try_into().unwrap()) as usize;
        if !(4..=LIMIT).contains(&size) || !size.is_multiple_of(4){return Err(Error::BadLen{got:size as i32})}
        if b.len()<4+size{return Err(Error::MissingBytes)}
        if size==4{
            let status=i32::from_le_bytes(b[4..8].try_into().unwrap()).unsigned_abs();
            return Err(Error::BadStatus{status})
        }
        Ok(UnpackedOffset{data_range:4..4+size,next_offset:4+size})
    }
}

fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Некорректный ответ HTTP-прокси")}

pub(crate) fn stream(proxy:&Proxy,mut target:SocketAddr)->io::Result<NetStream>{
    target.set_port(80);
    let mut via=reqwest::Proxy::all(format!("http://{}",proxy.endpoint())).map_err(|_|invalid())?;
    if !proxy.username().is_empty(){via=via.basic_auth(proxy.username(),proxy.password());}
    let client=Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(35))
        .no_proxy().proxy(via)
        .build().map_err(|_|invalid())?;
    let endpoint=format!("http://{target}/api");
    let (socket,pipe)=tokio::io::duplex(128*1024);
    let (mut input,mut output)=tokio::io::split(pipe);
    // Keep read_exact out of the select loop. Another request can be
    // submitted while the HTTP long poll is still waiting for updates.
    let (tx,mut rx)=mpsc::channel::<Vec<u8>>(4);
    tokio::spawn(async move{
        let receive=async{
            while let Ok(size)=input.read_u32_le().await{
                if !(4..=LIMIT as u32).contains(&size){break}
                let mut body=vec![0;size as usize];
                if input.read_exact(&mut body).await.is_err() || tx.send(body).await.is_err(){break}
            }
        };
        let requests=async{
            let mut jobs=JoinSet::new();
            loop{
                tokio::select! {
                    request=rx.recv(), if jobs.len()<6=>{
                        let Some(body)=request else{break};
                        let request=client.post(&endpoint).header("Content-Type","application/x-www-form-urlencoded").body(body);
                        jobs.spawn(post(request));
                    }
                    data=jobs.join_next(), if !jobs.is_empty()=>{
                        let Some(Ok(Ok(reply)))=data else{break};
                        if output.write_u32_le(reply.len() as u32).await.is_err()||output.write_all(&reply).await.is_err(){break}
                    }
                }
            }
        };
        tokio::select!{_=receive=>(),_=requests=>()}
    });
    Ok(NetStream::wrap(socket))
}

async fn post(request:RequestBuilder)->io::Result<Vec<u8>>{
    let mut response=request.send().await.map_err(|_|invalid())?;
    let status=response.status();
    if !status.is_success(){
        return Ok((-(status.as_u16() as i32)).to_le_bytes().to_vec())
    }
    if response.content_length().is_some_and(|n|n>LIMIT as u64){return Err(invalid())}
    let mut payload=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|invalid())?{
        if chunk.len()>LIMIT-payload.len(){return Err(invalid())}
        payload.extend_from_slice(&chunk);
    }
    if payload.is_empty() || !payload.len().is_multiple_of(4){return Err(invalid())}
    Ok(payload)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn http_frames_ignore_partial_reads_and_consume_only_one_packet(){
        let mut data=[8,0,0,0,42,0,0,0,0,0,0,0,4,0,0,0,0x6c,0xfe,0xff,0xff];
        for n in 0..12{assert_eq!(Frames.unpack(&mut data[..n]),Err(Error::MissingBytes))}
        assert_eq!(Frames.unpack(&mut data).unwrap().data_range,4..12);
        assert_eq!(Frames.unpack(&mut data[12..]),Err(Error::BadStatus{status:404}));
    }
}
