use crate::Proxy;
use std::{io, net::SocketAddr};
use tokio::{io::{AsyncReadExt,AsyncWriteExt},net::TcpStream};
use zeroize::Zeroizing;

fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Некорректный ответ прокси")}
fn denied()->io::Error{io::Error::new(io::ErrorKind::PermissionDenied,"Прокси отклонил подключение")}

pub(crate) async fn dial(proxy:&Proxy)->io::Result<TcpStream>{
    let stream=TcpStream::connect((proxy.host(),proxy.port())).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

pub(crate) async fn socks5(proxy:&Proxy,target:SocketAddr)->io::Result<TcpStream>{
    let mut stream=dial(proxy).await?;
    let (user,pass)=(proxy.username().as_bytes(),proxy.password().as_bytes());
    // Offer exactly the configured authentication method.
    let method=if user.is_empty(){0}else{2};
    stream.write_all(&[5,1,method]).await?;
    if stream.read_u16().await?!=u16::from_be_bytes([5,method]){return Err(denied())}
    if method==2{
        let mut credentials=Zeroizing::new(Vec::with_capacity(user.len()+pass.len()+3));
        credentials.extend_from_slice(&[1,user.len() as u8]);
        credentials.extend_from_slice(user);
        credentials.push(pass.len() as u8);
        credentials.extend_from_slice(pass);
        stream.write_all(&credentials).await?;
        if stream.read_u16().await?!=0x0100{return Err(denied())}
    }
    let mut request=vec![5,1,0];
    match target{
        SocketAddr::V4(a)=>{request.push(1);request.extend_from_slice(&a.ip().octets())}
        SocketAddr::V6(a)=>{request.push(4);request.extend_from_slice(&a.ip().octets())}
    }
    request.extend_from_slice(&target.port().to_be_bytes());
    stream.write_all(&request).await?;
    let mut header=[0;4];
    stream.read_exact(&mut header).await?;
    if header[0]!=5 || header[2]!=0{return Err(invalid())}
    if header[1]!=0{return Err(denied())}
    let size=match header[3]{
        1=>4,
        3=>stream.read_u8().await? as usize,
        4=>16,
        _=>return Err(invalid()),
    };
    stream.read_exact(&mut [0;257][..size+2]).await?;
    Ok(stream)
}

// The Windows system proxy can be an HTTPS tunnel endpoint, distinct from
// the explicit Telegram HTTP transport that sends an envelope per POST.
pub(crate) async fn tunnel(proxy:&Proxy,target:SocketAddr)->io::Result<TcpStream>{
    let mut stream=dial(proxy).await?;
    let head=format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n");
    stream.write_all(head.as_bytes()).await?;
    let mut response=Vec::with_capacity(1024);
    while response.len()<16384{
        response.push(stream.read_u8().await?);
        if response.ends_with(b"\r\n\r\n"){
            let status=response.split(|c|*c==b' ').take(2).collect::<Vec<_>>();
            return if matches!(status.as_slice(),[b"HTTP/1.1"|b"HTTP/1.0",b"200"]){Ok(stream)}else{Err(denied())}
        }
    }
    Err(invalid())
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::Kind;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn socks_auth_ipv6_and_variable_reply_do_not_consume_the_next_packet(){
        let server=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let p=Proxy::new(Kind::Socks5,"127.0.0.1",server.local_addr().unwrap().port(),"u","pw").unwrap();
        let target:SocketAddr="[2001:db8::1]:443".parse().unwrap();
        let proxy=tokio::spawn(async move{
            let (mut peer,_)=server.accept().await.unwrap();
            let mut hello=[0;3];
            peer.read_exact(&mut hello).await.unwrap();
            assert_eq!(hello,[5,1,2]);
            peer.write_all(&[5,2]).await.unwrap();
            let mut data=[0;6];
            peer.read_exact(&mut data).await.unwrap();
            assert_eq!(&data,b"\x01\x01u\x02pw");
            peer.write_all(&[1,0]).await.unwrap();
            let mut connect=[0;22];
            peer.read_exact(&mut connect).await.unwrap();
            assert_eq!(connect[..4],[5,1,0,4]);
            assert_eq!(connect[20..],443_u16.to_be_bytes());
            peer.write_all(&[5,0,0,3,3,b'a',b'b',b'c',0,0,19]).await.unwrap()
        });
        let mut s=socks5(&p,target).await.unwrap();
        assert_eq!(s.read_u8().await.unwrap(),19);
        proxy.await.unwrap();
    }
    #[tokio::test]
    async fn socks_does_not_switch_to_direct_on_denied_auth(){
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy=Proxy::new(Kind::Socks5,"127.0.0.1",listener.local_addr().unwrap().port(),"","").unwrap();
        let job=tokio::spawn(async move{
            let(mut peer,_)=listener.accept().await.unwrap();
            assert_eq!(peer.read_u16().await.unwrap(),0x0501);
            assert_eq!(peer.read_u8().await.unwrap(),0);
            peer.write_all(&[5,0xff]).await.unwrap();
        });
        let err=socks5(&proxy,"192.0.2.1:443".parse().unwrap()).await.unwrap_err();
        assert_eq!(err.kind(),io::ErrorKind::PermissionDenied);
        job.await.unwrap();
    }
}
