//! Bounded, multiplexed Telegram WEB proxy carrier. Only an explicitly
//! selected server can start a page. The page has no client or session API.
use super::Proxy;
use base64::{Engine,engine::general_purpose::{STANDARD,URL_SAFE_NO_PAD}};
use grammers_mtsender::NetStream;
use ring::rand::{SecureRandom,SystemRandom};
use std::{
    collections::{HashMap,VecDeque},
    io,sync::{Arc,Mutex},time::Duration,
};
use tokio::{
    io::{AsyncReadExt,AsyncWriteExt,DuplexStream},
    sync::{mpsc,oneshot},
    task::JoinSet,time::{Instant,sleep_until},
};
use url::Url;
use zeroize::Zeroizing;

const WINDOW:u32=4*1024*1024;
const MAX_FRAME:usize=1024*1024;
const PACKET:usize=64*1024;
const MAX_PENDING:usize=8*1024*1024;
const HEALTH:Duration=Duration::from_secs(10);
const PROBE:Duration=Duration::from_secs(3);
const HANDSHAKE:Duration=Duration::from_secs(45);
const OPEN:u8=1;
const DATA:u8=2;
const CLOSE:u8=3;
const GRANT:u8=4;
const PING:u8=5;
const PONG:u8=6;
const HELLO:u8=16;
const WELCOME:u8=17;

fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Ошибка протокола WEB-прокси")}
fn closed()->io::Error{io::Error::new(io::ErrorKind::ConnectionAborted,"WEB-прокси отключён")}

pub trait WebHost:Send+Sync{
    /// Start one hidden, isolated WebView, blocking permissions, secondary
    /// windows, downloads and navigation away from page.url().
    fn launch(&self,page:WebPage)->io::Result<()>;
}

pub struct WebPage{
    url:Zeroizing<String>,
    input:WebInput,
    scripts:mpsc::Receiver<String>,
}

#[derive(Clone)]
pub struct WebInput{
    expected:Arc<Url>,
    tx:mpsc::Sender<String>,
}

impl WebPage{
    pub fn url(&self)->&str{&self.url}
    pub fn input(&self)->WebInput{self.input.clone()}
    /// None while waiting, Some when the host should run a script.
    /// An error means the page should be destroyed.
    pub fn next_script(&mut self)->io::Result<Option<String>>{
        match self.scripts.try_recv(){
            Ok(s)=>Ok(Some(s)),
            Err(mpsc::error::TryRecvError::Empty)=>Ok(None),
            Err(_)=>Err(closed())
        }
    }
}

impl WebInput{
    pub fn allowed(&self,src:&str)->bool{
        let Ok(url)=Url::parse(src) else{return false};
        url.origin()==self.expected.origin()&&url.username().is_empty()&&url.password().is_none()
            && url.path()==self.expected.path() &&
            (url.query().is_none()&&url.fragment().is_none()
            || url.query()==self.expected.query() && (url.fragment().is_none()||url.fragment()==self.expected.fragment()))
    }
    pub fn post(&self,src:&str,text:&str)->bool{
        !text.is_empty()&&text.len()<=2*MAX_FRAME&&self.allowed(src)&&self.tx.try_send(text.to_owned()).is_ok()
    }
    pub fn closed(&self)->bool{self.tx.is_closed()}
}

pub(super) struct Bridge{
    url:Zeroizing<String>,
    host:Arc<dyn WebHost>,
    end:Arc<tokio::sync::Notify>,
    connections:Mutex<Option<mpsc::Sender<oneshot::Sender<DuplexStream>>>>,
}
impl Drop for Bridge{
    fn drop(&mut self){self.end.notify_one();}
}
impl Bridge{
    pub fn new(proxy:&Proxy,host:Arc<dyn WebHost>)->io::Result<Self>{
        Ok(Self{url:Zeroizing::new(proxy.web_bridge().ok_or_else(invalid)?),host,end:Arc::default(),connections:Mutex::new(None)})
    }
    fn start(&self)->io::Result<mpsc::Sender<oneshot::Sender<DuplexStream>>>{
        let mut entropy=[0;32];
        SystemRandom::new().fill(&mut entropy).map_err(|_|invalid())?;
        let nonce=URL_SAFE_NO_PAD.encode(entropy);
        let url=Zeroizing::new(format!("{}#android={nonce}",self.url.as_str()));
        let expected=Arc::new(Url::parse(&url).map_err(|_|invalid())?);
        let (tx,messages)=mpsc::channel(8);
        let (scripts,rx)=mpsc::channel(8);
        let (requests,new_streams)=mpsc::channel(32);
        self.host.launch(WebPage{url,input:WebInput{expected,tx},scripts:rx})?;
        let end=self.end.clone();
        tokio::spawn(async move{tokio::select!{
            _=end.notified()=>(),
            _=serve(nonce,new_streams,scripts,messages)=>()
        }});
        Ok(requests)
    }
    pub async fn open(&self)->io::Result<NetStream>{self.pipe().await.map(NetStream::wrap)}
    async fn pipe(&self)->io::Result<DuplexStream>{
        let requests={
            let mut lock=self.connections.lock().map_err(|_|closed())?;
            if lock.as_ref().is_none_or(mpsc::Sender::is_closed) {*lock=Some(self.start()?);}
            lock.as_ref().unwrap().clone()
        };
        let (tx,rx)=oneshot::channel();
        requests.send(tx).await.map_err(|_|closed())?;
        rx.await.map_err(|_|closed())
    }
}

fn frame(kind:u8,id:u32,payload:&[u8])->Vec<u8>{
    let mut out=Vec::with_capacity(payload.len()+8);
    out.push(kind);
    out.extend_from_slice(&id.to_be_bytes()[1..]);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn frames(buf:&[u8])->io::Result<Vec<(u8,u32,&[u8])>>{
    let mut result=Vec::new();
    let mut rest=buf;
    while !rest.is_empty(){
        if result.len()>=4096||rest.len()<8{return Err(invalid())}
        let id=u32::from_be_bytes([0,rest[1],rest[2],rest[3]]);
        let len=u32::from_be_bytes(rest[4..8].try_into().unwrap()) as usize;
        if len>MAX_FRAME||8+len>rest.len(){return Err(invalid())}
        result.push((rest[0],id,&rest[8..8+len]));
        rest=&rest[8+len..];
    }
    if result.is_empty(){return Err(invalid())}
    Ok(result)
}

struct Queue{
    scripts:mpsc::Sender<String>,
    sequence:u64,
    pending:VecDeque<Vec<u8>>,
    total:usize,
    waiting:Option<Instant>,
}
impl Queue{
    fn push(&mut self,kind:u8,id:u32,data:&[u8])->io::Result<()>{
        if data.len()+8+self.total>MAX_PENDING||self.pending.len()>=1024{return Err(invalid())}
        let payload=frame(kind,id,data);
        self.total+=payload.len();
        self.pending.push_back(payload);
        self.advance()
    }
    fn advance(&mut self)->io::Result<()>{
        if self.waiting.is_none()&&let Some(front)=self.pending.front(){
            self.sequence+=1;
            self.scripts.try_send(format!("window.TelegramWebProxy?.receive({},'{}')",self.sequence,STANDARD.encode(front))).map_err(|_|closed())?;
            self.waiting=Some(Instant::now()+HEALTH);
        }
        Ok(())
    }
    fn ack(&mut self,sequence:u64)->io::Result<()>{
        if self.waiting.take().is_none()||sequence!=self.sequence{return Err(invalid())}
        self.total-=self.pending.pop_front().ok_or_else(invalid)?.len();
        self.advance()
    }
}

enum Event{
    Write(u32,Vec<u8>),
    Read(u32,u32),
    Close(u32),
}

struct Channel{
    input:mpsc::Sender<Vec<u8>>,
    allow:Arc<tokio::sync::Semaphore>,
    receive:u32,
    send:u32,
    _tasks:JoinSet<()>,
}

impl Channel{
    fn start(pipe:DuplexStream,id:u32,events:mpsc::Sender<Event>)->Self{
        let (mut reader,mut writer)=tokio::io::split(pipe);
        let (tx,mut rx)=mpsc::channel::<Vec<u8>>(256);
        let mut tasks=JoinSet::new();
        let allow=Arc::new(tokio::sync::Semaphore::new(WINDOW as usize));
        let send=events.clone();
        let window=allow.clone();
        tasks.spawn(async move{
            let mut buf=vec![0;PACKET];
            loop{
                let Ok(size)=reader.read(&mut buf).await else{break};
                if size==0{break}
                let mut offset=0;
                while offset<size{
                    let Ok(one)=window.acquire().await else{return};
                    one.forget();
                    let more=(size-offset-1).min(window.available_permits());
                    if more>0{window.acquire_many(more as u32).await.unwrap().forget();}
                    let n=more+1;
                    if send.send(Event::Write(id,buf[offset..offset+n].to_vec())).await.is_err(){return}
                    offset+=n;
                }
            }
            let _=send.send(Event::Close(id)).await;
        });
        tasks.spawn(async move{
            while let Some(bytes)=rx.recv().await{
                if writer.write_all(&bytes).await.is_err(){break}
                if events.send(Event::Read(id,bytes.len() as u32)).await.is_err(){return}
            }
            let _=events.send(Event::Close(id)).await;
        });
        Self{input:tx,allow,receive:WINDOW,send:WINDOW,_tasks:tasks}
    }
    fn receive(&mut self,data:&[u8])->io::Result<()>{
        if data.is_empty()||data.len()>self.receive as usize{return Err(invalid())}
        self.receive-=data.len() as u32;
        self.input.try_send(data.to_vec()).map_err(|_|closed())
    }
    fn grant(&mut self,bytes:&[u8])->io::Result<()>{
        let n=u32::from_be_bytes(bytes.try_into().map_err(|_|invalid())?);
        if n==0{return Err(invalid())}
        let after=self.send.saturating_add(n).min(tokio::sync::Semaphore::MAX_PERMITS.min(u32::MAX as usize) as u32);
        self.allow.add_permits((after-self.send) as usize);
        self.send=after;
        Ok(())
    }
}

async fn serve(
    nonce:String,
    mut requests:mpsc::Receiver<oneshot::Sender<DuplexStream>>,
    scripts:mpsc::Sender<String>,
    mut messages:mpsc::Receiver<String>,
)->io::Result<()>{
    let mut queue=Queue{scripts,sequence:0,total:0,pending:VecDeque::new(),waiting:None};
    let (events,mut local)=mpsc::channel::<Event>(64);
    let mut streams=HashMap::<u32,Channel>::new();
    let mut started=false;
    let mut ready=false;
    let mut next=1;
    let now=Instant::now();
    let mut check=now+PROBE;
    let mut alive=now+HEALTH;
    let mut init=now+HEALTH;
    loop{
        let mut expires=alive.min(queue.waiting.unwrap_or(alive));
        if !ready{expires=expires.min(init)}
        tokio::select!{
            _=sleep_until(expires)=>return Err(io::ErrorKind::TimedOut.into()),
            _=sleep_until(check)=>{
                check=Instant::now()+PROBE;
                queue.scripts.try_send("window.TelegramWebProxy?.heartbeat()".into()).map_err(|_|closed())?;
            },
            request=requests.recv(),if ready=>{
                let Some(reply)=request else{return Ok(())};
                if reply.is_closed(){continue}
                if next>0x00ff_ffff||streams.len()>=64{return Err(invalid())}
                let (local,pipe)=tokio::io::duplex(128*1024);
                if reply.send(local).is_err(){continue}
                streams.insert(next,Channel::start(pipe,next,events.clone()));
                queue.push(OPEN,next,&[])?;
                next+=1;
            },
            event=local.recv(),if queue.total+PACKET+8<=MAX_PENDING&&queue.pending.len()<1000=>{
                match event.ok_or_else(closed)?{
                    Event::Write(id,bytes)=>if let Some(channel)=streams.get_mut(&id){
                        channel.send=channel.send.checked_sub(bytes.len() as u32).ok_or_else(invalid)?;
                        queue.push(DATA,id,&bytes)?;
                    },
                    Event::Read(id,amount)=>if let Some(channel)=streams.get_mut(&id){
                        channel.receive+=amount;
                        queue.push(GRANT,id,&amount.to_be_bytes())?;
                    },
                    Event::Close(id)=>if streams.remove(&id).is_some(){queue.push(CLOSE,id,&[])?},
                }
            },
            message=messages.recv()=>{
                let message=message.ok_or_else(closed)?;
                let (prefix,text)=message.split_at_checked(1).ok_or_else(invalid)?;
                alive=Instant::now()+HEALTH;
                match prefix{
                    "h" if text.is_empty()=>(),
                    "a"=>queue.ack(text.parse().map_err(|_|invalid())?)?,
                    "c"=>{
                        let value:serde_json::Value=serde_json::from_str(text).map_err(|_|invalid())?;
                        match value["t"].as_str().ok_or_else(invalid)?{
                            "tproxy-android-init" if !started=>{
                                if value["v"]!=1||value["nonce"]!=nonce{return Err(invalid())}
                                started=true;
                                queue.push(HELLO,0,&[1])?;
                            }
                            "status"=>match value["state"].as_str(){
                                Some("connecting"|"reconnecting") if !ready=>init=alive.min(now+HANDSHAKE),
                                Some("failed")=>return Err(closed()),
                                _=>()
                            },
                            "close"=>return Err(closed()),
                            _=>()
                        }
                    }
                    "b" if started=>{
                        let decoded=STANDARD.decode(text).map_err(|_|invalid())?;
                        let packets=frames(&decoded)?;
                        if !ready{
                            if packets.as_slice()!=[(WELCOME,0,&[][..])]{return Err(invalid())}
                            ready=true;
                            continue
                        }
                        for (kind,id,bytes) in packets{
                            if id==0{
                                if kind!=PING||bytes.len()>64{return Err(invalid())}
                                queue.push(PONG,0,bytes)?;
                            }else if id>=next{return Err(invalid())}
                            else if let Some(channel)=streams.get_mut(&id){
                                match kind{
                                    GRANT=>channel.grant(bytes)?,
                                    DATA=>channel.receive(bytes)?,
                                    CLOSE if bytes.is_empty()=>{streams.remove(&id);},
                                    _=>return Err(invalid()),
                                }
                            }
                        }
                    }
                    _=>return Err(invalid()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::Kind;

    struct Host(mpsc::Sender<WebPage>);
    impl WebHost for Host{
        fn launch(&self,page:WebPage)->io::Result<()>{self.0.try_send(page).map_err(|_|closed())}
    }

    fn setup()->(Arc<Bridge>,mpsc::Receiver<WebPage>){
        let proxy=Proxy::new(Kind::Web,"example.org/servers/x",0,"",&"1d".repeat(16)).unwrap();
        let (sender,rx)=mpsc::channel(1);
        (Arc::new(Bridge::new(&proxy,Arc::new(Host(sender))).unwrap()),rx)
    }
    fn init(page:&WebPage){
        let nonce=page.url().split_once("#android=").unwrap().1;
        let msg=serde_json::json!({"t":"tproxy-android-init","v":1,"nonce":nonce});
        assert!(page.input.post(page.url(),&format!("c{msg}")));
    }
    fn send(page:&WebPage,buf:&[u8]){
        assert!(page.input.post(page.url(),&format!("b{}",STANDARD.encode(buf))));
    }
    async fn expect(page:&mut WebPage,seq:u64,kind:u8,id:u32,body:&[u8]){
        let script=tokio::time::timeout(Duration::from_secs(2),page.scripts.recv()).await.unwrap().unwrap();
        let expected=STANDARD.encode(frame(kind,id,body));
        assert_eq!(script,format!("window.TelegramWebProxy?.receive({seq},'{expected}')"));
        assert!(page.input.post(page.url(),&format!("a{seq}")));
    }

    #[tokio::test]
    async fn multiplex_requests_heartbeat_and_shutdown(){
        let (bridge,mut pages)=setup();
        let b=bridge.clone();
        let first=tokio::spawn(async move{b.pipe().await});
        let mut page=pages.recv().await.unwrap();
        assert!(page.url().starts_with("https://example.org/servers/x/?bridge="));
        for src in ["http://example.org/servers/x/","https://example.org.evil/servers/x/",
            "https://x@example.org/servers/x/","https://example.org/servers/x/?bridge=invalid",
            "https://example.org/servers/x#android=other","https://example.org/servers/x/#android=bad",
            "https://example.org:444/servers/x/"]{assert!(!page.input.post(src,"h"))}
        assert!(page.input.post("https://example.org/servers/x/","h"));
        init(&page);
        expect(&mut page,1,HELLO,0,&[1]).await;
        send(&page,&frame(WELCOME,0,&[]));
        expect(&mut page,2,OPEN,1,&[]).await;
        let mut first=first.await.unwrap().unwrap();
        let mut second=bridge.pipe().await.unwrap();
        expect(&mut page,3,OPEN,2,&[]).await;
        assert!(pages.try_recv().is_err());
        first.write_all(b"test").await.unwrap();
        expect(&mut page,4,DATA,1,b"test").await;
        send(&page,&[frame(GRANT,1,&4u32.to_be_bytes()),frame(PING,0,b"ping"),frame(DATA,2,b"reply")].concat());
        expect(&mut page,5,PONG,0,b"ping").await;
        let mut response=[0;5];
        second.read_exact(&mut response).await.unwrap();
        assert_eq!(&response,b"reply");
        expect(&mut page,6,GRANT,2,&5u32.to_be_bytes()).await;
        drop(first);
        expect(&mut page,7,CLOSE,1,&[]).await;
        send(&page,&frame(CLOSE,2,&[]));
        assert_eq!(second.read(&mut response).await.unwrap(),0);
        drop(bridge);
        page.input.tx.closed().await;
    }
    #[tokio::test]
    async fn invalid_nonce_frame_or_ack_closes_without_opening_a_channel(){
        for message in [r#"c{"t":"tproxy-android-init","v":1,"nonce":"wrong"}"#,"a5","bAA==","🙂","f"]{
            let (bridge,mut pages)=setup();
            let first=tokio::spawn(async move{bridge.pipe().await});
            let page=pages.recv().await.unwrap();
            assert!(page.input.post(page.url(),message));
            assert!(first.await.unwrap().is_err());
            assert!(page.input.closed());
        }
    }

    #[test]
    fn strict_record_lengths_and_id(){
        let bytes=frame(DATA,0xfeedbf,b"test");
        for n in 0..bytes.len(){assert!(frames(&bytes[..n]).is_err())}
        assert_eq!(frames(&bytes).unwrap(),vec![(DATA,0xfeedbf,&b"test"[..])]);
        let mut bad=bytes;
        bad[4]=128;
        assert!(frames(&bad).is_err());
    }
}
