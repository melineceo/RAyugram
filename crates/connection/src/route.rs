//! A route is immutable for the complete lifetime of a sender. A new
//! selection starts a new pool, never a second direct connection on error.
use crate::{web::{Bridge,WebHost}, http, socket, system, tls, wire, config::decode_secret, Preferences, Proxy, Kind, Mode};
use grammers_mtproto::{mtp::Plain,transport::{Abridged,Full,Obfuscated,Transport}};
use grammers_mtsender::{Route, NetStream, Sender, ServerAddr};
use grammers_tl_types as tl;
use ring::rand::{SecureRandom,SystemRandom};
use std::{
    fmt,future::Future,io,net::{SocketAddr,SocketAddrV4,SocketAddrV6},
    pin::Pin,sync::Arc,time::{Duration,Instant},
};
use tokio::{net::TcpStream,time::{sleep,timeout}};
use zeroize::Zeroizing;

const CONNECT:Duration=Duration::from_secs(10);

fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidInput,"Неверные параметры прокси")}
fn unavailable()->io::Error{io::Error::new(io::ErrorKind::ConnectionRefused,"Прокси недоступен")}

struct Connector{
    proxy:Option<Proxy>,
    key:Option<Zeroizing<Vec<u8>>>,
    web:Option<Bridge>,
    system:bool,
    ipv6:bool,
}

impl fmt::Debug for Connector{
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
        f.debug_struct("Connector").field("proxy",&self.proxy).field("ipv6",&self.ipv6).field("system",&self.system).finish()
    }
}

impl Preferences{
    pub fn route(&self,host:Option<Arc<dyn WebHost>>)->io::Result<Option<Arc<dyn Route>>>{
        if !self.valid(){return Err(invalid())}
        if self.mode==Mode::Direct&&!self.ipv6{return Ok(None)}
        let proxy=self.active().cloned();
        let key=proxy.as_ref().filter(|p|p.kind.uses_secret()).map(|p|decode_secret(p.password())).transpose().map_err(|_|invalid())?;
        let web=if let Some(p)=proxy.as_ref().filter(|p|p.kind==Kind::Web){
            Some(Bridge::new(p,host.ok_or_else(unavailable)?)?)
        }else{None};
        Ok(Some(Arc::new(Connector{proxy,key,web,system:self.mode==Mode::System,ipv6:self.ipv6})))
    }
}

impl Connector {
    async fn connect(&self,addr:SocketAddr)->io::Result<NetStream>{
        if addr.port()==0||addr.ip().is_unspecified(){return Err(unavailable())}
        let system=if self.system{
            tokio::task::spawn_blocking(move||system::resolve(addr)).await.map_err(|_|unavailable())??
        }else{None};
        match self.proxy.as_ref().or(system.as_ref()){
            Some(p) => match p.kind {
                Kind::Socks5=>socket::socks5(p,addr).await.map(NetStream::tcp),
                Kind::Http if self.system=>socket::tunnel(p,addr).await.map(NetStream::tcp),
                Kind::Http=>http::stream(p,addr),
                Kind::Web=>self.web.as_ref().ok_or_else(unavailable)?.open().await,
                Kind::Mtproto=>{
                    let key=self.key.as_deref().ok_or_else(invalid)?;
                    let stream=socket::dial(p).await?;
                    if key.len()>17 {tls::wrap(stream,key).await} else {Ok(NetStream::tcp(stream))}
                }
            },
            None=>{
                let stream=TcpStream::connect(addr).await?;
                stream.set_nodelay(true)?;
                Ok(NetStream::tcp(stream))
            }
        }
    }

    async fn race(&self,ipv4:SocketAddrV4,ipv6:SocketAddrV6)->io::Result<NetStream>{
        // MTProxy and WEB use the DC id, not an IP. An HTTP endpoint is
        // contacted by the proxy itself only on the first POST.
        if !self.ipv6 || self.proxy.as_ref().is_some_and(|p|p.kind!=Kind::Socks5)
            || ipv6.port()==0 || ipv6.ip().is_unspecified() {
            return self.connect(ipv4.into()).await;
        }
        let first=self.connect(ipv6.into());
        tokio::pin!(first);
        tokio::select!{
            result=&mut first=>if let Ok(ok)=result{return Ok(ok)}else{return self.connect(ipv4.into()).await},
            _=sleep(Duration::from_millis(250))=>(),
        }
        let second=self.connect(ipv4.into());
        tokio::pin!(second);
        tokio::select!{
            result=&mut first=>match result{Ok(ok)=>Ok(ok),Err(_)=>second.await},
            result=&mut second=>match result{Ok(ok)=>Ok(ok),Err(_)=>first.await},
        }
    }
}

impl Route for Connector{
    fn open(&self,_dc:i32,ipv4:SocketAddrV4,ipv6:SocketAddrV6)
        ->Pin<Box<dyn Future<Output=io::Result<NetStream>>+Send+'_>>{
        let limit=if self.web.is_some(){Duration::from_secs(46)}else{CONNECT};
        Box::pin(async move{
            timeout(limit,self.race(ipv4,ipv6)).await.map_err(|_|io::ErrorKind::TimedOut)?
        })
    }
    fn transport(&self,dc:i32)->Box<dyn Transport+Send>{
        if let Some(key)=&self.key {Box::new(wire::MtProxy::new(dc,key))}
        else if self.http_wait(){Box::new(http::Frames)}
        else if self.proxy.is_some()||self.system{Box::new(Obfuscated::new(Abridged::new()))}
        else{Box::new(Full::new())}
    }
    fn http_wait(&self)->bool{self.proxy.as_ref().is_some_and(|p|p.kind==Kind::Http)}
    fn client_proxy(&self)->Option<tl::enums::InputClientProxy>{
        let p=self.proxy.as_ref().filter(|p|p.kind.uses_secret())?;
        Some(tl::types::InputClientProxy{address:p.host().to_owned(),port:i32::from(p.port())}.into())
    }
}

impl Proxy{
    /// Check a proxy without credentials or an authorization key from the
    /// user's session. Merely accepting a TCP connection is insufficient.
    pub async fn probe(&self,dc:i32,ipv4:SocketAddrV4,ipv6:SocketAddrV6,use_ipv6:bool)->io::Result<Duration>{
        // The WEB page may run only after explicit selection, never in a check.
        if self.kind==Kind::Web{return Err(io::ErrorKind::Unsupported.into())}
        let prefs=Preferences{list:vec![self.clone()],selected:Some(0),mode:Mode::Custom,ipv6:use_ipv6,..Default::default()};
        let route=prefs.route(None)?.ok_or_else(invalid)?;
        let start=Instant::now();
        let mut nonce=[0;16];
        SystemRandom::new().fill(&mut nonce).map_err(|_|unavailable())?;
        timeout(CONNECT,async move{
            let mut sender=Sender::connect(route.transport(dc),Plain::new(),ServerAddr::Routed{route,dc,ipv4,ipv6}).await?;
            let response=sender.invoke(&tl::functions::ReqPqMulti{nonce}).await.map_err(|_|unavailable())?;
            let tl::enums::ResPq::Pq(answer)=response;
            if answer.nonce!=nonce{return Err(unavailable())}
            Ok(start.elapsed())
        }).await.map_err(|_|io::ErrorKind::TimedOut)?
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use tl::Serializable;
    use tokio::{io::{AsyncReadExt,AsyncWriteExt},net::TcpListener};

    #[tokio::test]
    async fn check_uses_http_proxy_and_requires_telegram_nonce(){
        for valid in [true,false]{
            let listener=TcpListener::bind(("127.0.0.1",0)).await.unwrap();
            let proxy=Proxy::new(Kind::Http,"127.0.0.1",listener.local_addr().unwrap().port(),"a","b").unwrap();
            let fake=tokio::spawn(async move{
                let (mut server,_)=listener.accept().await.unwrap();
                let mut headers=Vec::new();
                while !headers.ends_with(b"\r\n\r\n"){
                    assert!(headers.len()<4096);
                    headers.push(server.read_u8().await.unwrap());
                }
                let text=String::from_utf8(headers).unwrap().to_ascii_lowercase();
                assert!(text.starts_with("post http://192.0.2.1/api http/1.1"),"{text}");
                assert!(text.contains("proxy-authorization: basic ytpi"));
                assert!(text.contains("content-length: 40"));
                let mut request=[0u8;40];
                server.read_exact(&mut request).await.unwrap();
                assert_eq!(request[..8],[0;8]);
                let mut nonce:[u8;16]=request[24..].try_into().unwrap();
                if !valid{nonce[0]^=0xff;}
                let reply=tl::enums::ResPq::Pq(tl::types::ResPq{nonce,server_nonce:[7;16],pq:vec![1,2],server_public_key_fingerprints:vec![321]}).to_bytes();
                let headers=format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",reply.len()+20);
                server.write_all(headers.as_bytes()).await.unwrap();
                server.write_u64_le(0).await.unwrap();
                server.write_i64_le(9).await.unwrap();
                server.write_u32_le(reply.len() as u32).await.unwrap();
                server.write_all(&reply).await.unwrap();
            });
            let checked=proxy.probe(2,"192.0.2.1:443".parse().unwrap(),"[::1]:443".parse().unwrap(),false).await;
            fake.await.unwrap();
            assert_eq!(checked.is_ok(),valid,"{checked:?}");
        }
    }

    #[tokio::test]
    async fn direct_ipv6_failure_falls_back_to_ipv4_but_a_proxy_failure_does_not(){
        let listener=TcpListener::bind(("127.0.0.1",0)).await.unwrap();
        let SocketAddr::V4(addr)=listener.local_addr().unwrap()else{unreachable!()};
        let ipv6="[::1]:0".parse().unwrap();
        let mut settings=Preferences{ipv6:true,..Default::default()};
        let route=settings.route(None).unwrap().unwrap();
        let client=route.open(1,addr,ipv6).await.unwrap();
        drop(listener.accept().await.unwrap());
        drop(client);
        let port=TcpListener::bind(("127.0.0.1",0)).await.unwrap().local_addr().unwrap().port();
        settings.add(Proxy::new(Kind::Mtproto,"127.0.0.1",port,"",&"ef".repeat(16)).unwrap());
        settings.select(0);
        let via=settings.route(None).unwrap().unwrap();
        assert!(via.client_proxy().is_some());
        assert!(via.open(1,addr,ipv6).await.is_err());
        assert!(timeout(Duration::from_millis(80),listener.accept()).await.is_err());
        settings.selected=None;
        assert!(settings.route(None).is_err());
    }
}
