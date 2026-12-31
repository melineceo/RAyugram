//! The "ee" Telegram proxy transport. The first record is a ClientHello
//! template supplied by rustls. The proxy authenticates the exchange with a
//! pre-shared key, not X.509. This is never used for HTTPS connections.
use grammers_mtsender::NetStream;
use ring::hmac;
use rustls::{ClientConfig,ClientConnection,RootCertStore,pki_types::ServerName};
use std::{io,time::{SystemTime,UNIX_EPOCH}};
use tokio::{io::{AsyncReadExt,AsyncWriteExt},net::TcpStream};

const SWITCH:&[u8]=&[20,3,3,0,1,1];
const RECORD:&[u8]=&[23,3,3];
const PART:usize=2878;
const HELLO:usize=65536;
fn invalid()->io::Error{
    io::Error::new(io::ErrorKind::InvalidData,"Некорректный ответ MTProto-прокси")
}

pub(super) fn server_name(domain:&[u8])->Option<ServerName<'static>>{
    let name=ServerName::try_from(std::str::from_utf8(domain).ok()?.to_owned()).ok()?;
    matches!(name,ServerName::DnsName(_)).then_some(name)
}

fn hello(key:&hmac::Key,name:ServerName<'static>,seconds:u32)->io::Result<Vec<u8>>{
    let mut cfg=ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
        .with_safe_default_protocol_versions().map_err(|_|invalid())?
        .with_root_certificates(RootCertStore::empty()).with_no_client_auth();
    cfg.alpn_protocols=vec![b"h2".to_vec(),b"http/1.1".to_vec()];
    let mut client=ClientConnection::new(cfg.into(),name).map_err(|_|invalid())?;
    let mut buf=Vec::new();
    client.write_tls(&mut buf)?;
    if buf.len()<48||buf.len()>2048||buf[0]!=22||buf[5]!=1 || 5+u16::from_be_bytes([buf[3],buf[4]]) as usize!=buf.len(){
        return Err(invalid())
    }
    // Pad the extensions vector, keeping all enclosing length fields valid.
    if buf.len()<513{
        let at=44+buf[43] as usize;
        let at=at+2+u16::from_be_bytes(buf.get(at..at+2).ok_or_else(invalid)?.try_into().unwrap()) as usize;
        let at=at+1+*buf.get(at).ok_or_else(invalid)? as usize;
        if at+2>buf.len()||at+2+u16::from_be_bytes([buf[at],buf[at+1]]) as usize!=buf.len(){return Err(invalid())}
        let padding=(513-buf.len()) as u16;
        buf.extend_from_slice(&[0,21]);
        buf.extend_from_slice(&padding.to_be_bytes());
        buf.resize(517,0);
        for pos in [3,7,at] {
            let len=(buf.len()-pos-2) as u16;
            buf[pos..pos+2].copy_from_slice(&len.to_be_bytes());
        }
    }
    buf[11..43].fill(0);
    let tag=hmac::sign(key,&buf);
    buf[11..43].copy_from_slice(tag.as_ref());
    for (out,ts) in buf[39..43].iter_mut().zip(seconds.to_le_bytes()){*out^=ts;}
    Ok(buf)
}

async fn authenticate(stream:&mut TcpStream,secret:&[u8])->io::Result<()>{
    let key=hmac::Key::new(hmac::HMAC_SHA256,secret.get(1..17).ok_or_else(invalid)?);
    let name=server_name(&secret[17..]).ok_or_else(invalid)?;
    let seconds=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|invalid())?.as_secs() as u32;
    let client=hello(&key,name,seconds)?;
    stream.write_all(&client).await?;
    let mut reply=client[11..43].to_vec();
    for (header,min) in [(&[22,3,3][..],38),(&[20,3,3,0,1,1,23,3,3][..],0)]{
        let base=reply.len();
        let offset=base+header.len();
        reply.resize(offset+2,0);
        stream.read_exact(&mut reply[base..]).await?;
        if &reply[base..offset]!=header{return Err(invalid())}
        let len=u16::from_be_bytes([reply[offset],reply[offset+1]]) as usize;
        if len<min||reply.len()+len>32+HELLO{return Err(invalid())}
        reply.resize(offset+2+len,0);
        stream.read_exact(&mut reply[offset+2..]).await?;
    }
    let tag:[u8;32]=reply[43..75].try_into().unwrap();
    reply[43..75].fill(0);
    hmac::verify(&key,&reply,&tag).map_err(|_|invalid())
}

pub(super) async fn wrap(mut stream:TcpStream,secret:&[u8])->io::Result<NetStream>{
    authenticate(&mut stream,secret).await?;
    let (local,pipe)=tokio::io::duplex(128*1024);
    let (mut rx,mut tx)=stream.into_split();
    let (mut input,mut output)=tokio::io::split(pipe);
    tokio::spawn(async move{
        let write=async {
            let mut part=[0u8;PART];
            let mut first=true;
            loop{
                let size=input.read(&mut part).await?;
                if size==0{return Ok::<_,io::Error>(())}
                if first{tx.write_all(SWITCH).await?;first=false;}
                tx.write_all(RECORD).await?;
                tx.write_u16(size as u16).await?;
                tx.write_all(&part[..size]).await?;
            }
        };
        let read=async {
            let mut header=[0u8;3];
            let mut packet=Vec::new();
            loop{
                rx.read_exact(&mut header).await?;
                if header!=RECORD{return Err::<(),_>(invalid())}
                let size=rx.read_u16().await? as usize;
                packet.resize(size,0);
                rx.read_exact(&mut packet).await?;
                output.write_all(&packet).await?;
            }
        };
        tokio::select!{_=write=>(),_=read=>()}
    });
    Ok(NetStream::wrap(local))
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn hello_includes_server_name_and_signed_timestamp(){
        let key=hmac::Key::new(hmac::HMAC_SHA256,&[3;16]);
        let mut packet=hello(&key,server_name(b"example.org").unwrap(),0x12345678).unwrap();
        assert!(packet.len()>=513 && packet.windows(11).any(|s|s==b"example.org"));
        assert_eq!(u16::from_be_bytes([packet[3],packet[4]]) as usize,packet.len()-5);
        let mut mac=packet[11..43].to_vec();
        for (byte,part) in mac[28..].iter_mut().zip(0x12345678u32.to_le_bytes()){*byte^=part;}
        packet[11..43].fill(0);
        hmac::verify(&key,&packet,&mac).unwrap();
        assert!(server_name(b"evil.test/bad").is_none());
    }
    #[tokio::test]
    async fn server_digest_before_application_data(){
        for bad in [true,false] {
            let listener=tokio::net::TcpListener::bind(("127.0.0.1",0)).await.unwrap();
            let port=listener.local_addr().unwrap();
            let remote=tokio::spawn(async move{
                let (mut stream,_)=listener.accept().await.unwrap();
                let mut header=[0u8;5];
                stream.read_exact(&mut header).await.unwrap();
                let mut client=vec![0;u16::from_be_bytes([header[3],header[4]]) as usize];
                stream.read_exact(&mut client).await.unwrap();
                let mut reply=vec![22,3,3,0,50];
                reply.resize(55,0);
                reply.extend_from_slice(&[20,3,3,0,1,1,23,3,3,0,1,42]);
                let key=hmac::Key::new(hmac::HMAC_SHA256,&[3;16]);
                let tag=hmac::sign(&key,&[&client[6..38],&reply].concat());
                reply[11..43].copy_from_slice(tag.as_ref());
                if bad{reply[11]^=1;}
                stream.write_all(&reply[..16]).await.unwrap();
                stream.write_all(&reply[16..]).await.unwrap();
                if !bad{stream.write_all(b"still here").await.unwrap();}
            });
            let mut stream=TcpStream::connect(port).await.unwrap();
            let mut secret=vec![3;17];
            secret[0]=0xee;
            secret.extend_from_slice(b"example.org");
            let result=authenticate(&mut stream,&secret).await;
            assert_eq!(result.is_err(),bad);
            if !bad{
                let mut tail=String::new();
                stream.read_to_string(&mut tail).await.unwrap();
                assert_eq!(tail,"still here");
            }
            remote.await.unwrap();
        }
    }
}
