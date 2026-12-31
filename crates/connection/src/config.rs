//! Data model corresponding to MTProto::ProxyData. Never print credentials in Debug.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::hmac;
use serde::{Deserialize,Serialize};
use std::{fmt,net::IpAddr};
use url::Host;
use zeroize::{Zeroize,Zeroizing};

pub const ROTATION_SECONDS: [u32;5] = [5,10,15,30,60];

#[derive(Copy,Clone,Debug,Default,PartialEq,Eq,Deserialize,Serialize)]
pub enum Mode {
    #[default] Direct,
    System,
    Custom,
}

#[derive(Copy,Clone,Debug,Default,PartialEq,Eq,Deserialize,Serialize)]
pub enum Kind {
    #[default] Mtproto,
    Socks5,
    Http,
    Web,
}
impl Kind {
    pub const ALL:[Self;4] = [Self::Mtproto,Self::Socks5,Self::Http,Self::Web];
    pub fn name(self)->&'static str{
        match self{Self::Mtproto=>"MTPROTO",Self::Socks5=>"SOCKS5",Self::Http=>"HTTP",Self::Web=>"WEB"}
    }
    pub fn uses_secret(self)->bool {matches!(self,Self::Mtproto|Self::Web)}
}

#[derive(Debug,Copy,Clone,PartialEq,Eq)]
pub enum Field{Host,Port,Username,Password,Secret,Unsupported}

#[derive(Clone,PartialEq,Eq,Deserialize,Serialize)]
pub struct Proxy {
    pub kind:Kind,
    host:String,
    port:u16,
    username:String,
    password:String,
}
impl fmt::Debug for Proxy {
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
        f.debug_struct("Proxy").field("kind",&self.kind).finish_non_exhaustive()
    }
}
impl Drop for Proxy {
    fn drop(&mut self){self.username.zeroize();self.password.zeroize();}
}

pub(crate) fn base64_key(key:&str)->Option<Vec<u8>>{
    let inner=key.trim_end_matches('=');
    if key.len()-inner.len()>2{return None}
    URL_SAFE_NO_PAD.decode(inner).ok()
}

pub(crate) fn decode_secret(key:&str)->Result<Zeroizing<Vec<u8>>,Field>{
    if key.len()<22 || key.len()>1024 {return Err(Field::Secret)}
    let bytes=Zeroizing::new(if key.len()>=32 && key.len().is_multiple_of(2) && key.bytes().all(|b|b.is_ascii_hexdigit()){
        (0..key.len()).step_by(2).map(|i|u8::from_str_radix(&key[i..i+2],16).unwrap()).collect()
    }else{
        base64_key(key).ok_or(Field::Secret)?
    });
    match &bytes[..] {
        [..] if bytes.len()==16 => (),
        [0xdd,..] if bytes.len()==17 => (),
        [0xee,_,..] if (21..=270).contains(&bytes.len()) && crate::tls::server_name(&bytes[17..]).is_some()=>(),
        _ if bytes.len()<16 => return Err(Field::Secret),
        _=>return Err(Field::Unsupported),
    }
    Ok(bytes)
}

fn web_host(raw:&str)->Result<String,Field>{
    let raw=raw.trim();
    if raw.is_empty() || raw.contains([':', '/', '?', '#', '@','%','\\']) || raw.ends_with('.') {
        return Err(Field::Host);
    }
    let Host::Domain(host) = Host::parse(raw).map_err(|_|Field::Host)? else { return Err(Field::Host) };
    if host.len()>253 || !host.contains('.') || host.split('.').any(|label|
        label.is_empty() || label.len()>63 || label.starts_with('-') || label.ends_with('-')
        || !label.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')){return Err(Field::Host)}
    Ok(host)
}
fn web_components(raw:&str)->Result<(String,String),Field>{
    let raw=raw.trim();
    let raw=if raw.get(..8).is_some_and(|s|s.eq_ignore_ascii_case("https://")){&raw[8..]}else{raw};
    let (host,path)=raw.split_once('/').unwrap_or((raw,""));
    let path=path.trim();
    let path=path.strip_prefix('/').unwrap_or(path);
    let path=path.strip_suffix('/').unwrap_or(path);
    if path.len()>128 || (!path.is_empty() && path.split('/').any(|s|
        !s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        || !s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_')))){
        return Err(Field::Host)
    }
    Ok((web_host(host)?,path.to_owned()))
}
fn socket_host(raw:&str)->Result<String,Field>{
    let name=raw.trim();
    let unbracketed=name.strip_prefix('[').and_then(|s|s.strip_suffix(']')).unwrap_or(name);
    if let Ok(ip)=unbracketed.parse::<IpAddr>(){return Ok(ip.to_string())}
    if name.is_empty() || name.len()>1024 ||
        name.contains(['@',':','/','\\','#','?','[',']','%']) || name.chars().any(|c|c.is_control()||c.is_whitespace()){
        return Err(Field::Host)
    }
    let host=Host::parse(name).map_err(|_|Field::Host)?.to_string();
    if host.len()>253 {return Err(Field::Host)}
    Ok(host)
}

impl Proxy {
    pub fn new(kind:Kind,host:&str,port:u16,user:&str,password:&str)->Result<Self,Field>{
        let (host,username,port)=if kind==Kind::Web {
            let(host,path)=web_components(host)?;
            (host,path,443)
        }else{
            let host=socket_host(host)?;
            if port==0 {return Err(Field::Port)}
            (host,if kind.uses_secret(){String::new()}else{user.to_owned()},port)
        };
        if kind.uses_secret(){
            let secret=decode_secret(password)?;
            if kind==Kind::Web && secret.len()>17{return Err(Field::Unsupported)}
        }else{
            if (!password.is_empty() && user.is_empty()) || (kind==Kind::Socks5 && user.len()>255)
                || (kind==Kind::Http && user.contains(':')) || user.len()>1024{
                return Err(Field::Username);
            }
            if (kind==Kind::Socks5 && password.len()>255)||password.len()>1024{return Err(Field::Password)}
        }
        Ok(Self{kind,host,username,port,password:password.to_owned()})
    }
    pub fn host(&self)->&str{&self.host}
    pub fn port(&self)->u16{self.port}
    pub fn username(&self)->&str{&self.username}
    pub fn password(&self)->&str{&self.password}
    pub fn valid(&self)->bool{
        let addr=if self.kind==Kind::Web{self.endpoint()}else{self.host.clone()};
        Self::new(self.kind,&addr,self.port,&self.username,&self.password).as_ref()==Ok(self)
    }
    pub fn endpoint(&self)->String{
        if self.kind==Kind::Web {
            if self.username.is_empty(){self.host.clone()}else{format!("{}/{}",self.host,self.username)}
        }else if self.host.contains(':'){format!("[{}]:{}",self.host,self.port)}
        else {format!("{}:{}",self.host,self.port)}
    }
    pub fn web_bridge(&self)->Option<String>{
        if self.kind!=Kind::Web || !self.valid(){return None}
        let key=decode_secret(&self.password).ok()?;
        let (context,path)=if self.username.is_empty(){
            (format!("tdesktop-web-proxy-bridge-v1\n{}",self.host),"/".to_owned())
        }else{
            (format!("tdesktop-web-proxy-bridge-v2\n{}\n{}",self.host,self.username),format!("/{}/",self.username))
        };
        let tag=hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256,&key),context.as_bytes());
        Some(format!("https://{}{path}?bridge={}", self.host, URL_SAFE_NO_PAD.encode(tag.as_ref())))
    }
}

#[derive(Clone,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(default)]
pub struct Preferences {
    pub mode:Mode,
    pub ipv6:bool,
    pub list:Vec<Proxy>,
    pub selected:Option<usize>,
    pub rotate:bool,
    pub rotate_after:u32,
    pub preferred:Vec<usize>,
}

impl Default for Preferences {
    fn default()->Self{
        Self{mode:Mode::Direct,ipv6:false,list:Vec::new(),selected:None,rotate:false,rotate_after:10,preferred:Vec::new()}
    }
}

impl Preferences {
    pub fn selected(&self)->Option<&Proxy>{self.list.get(self.selected?)}
    pub fn active(&self)->Option<&Proxy>{if self.mode==Mode::Custom{self.selected()}else{None}}
    pub fn can_rotate(&self)->bool{self.active().is_some() && self.list.len()>1}
    pub fn valid(&self)->bool{
        self.list.iter().all(Proxy::valid) && self.selected.is_none_or(|i|i<self.list.len())
            && (self.mode!=Mode::Custom || self.selected.is_some())
            && self.preferred.iter().all(|&i|i<self.list.len())
            && ROTATION_SECONDS.contains(&self.rotate_after)
    }
    pub fn alternatives(&self)->Vec<usize>{
        let mut used=vec![false;self.list.len()];
        self.preferred.iter().copied().chain(0..self.list.len())
            .filter(|&i|self.selected!=Some(i)&&self.list.get(i).is_some_and(|p|p.kind!=Kind::Web)&&!std::mem::replace(&mut used[i],true))
            .collect()
    }
    pub fn promote(&mut self,index:usize){
        if index>=self.list.len(){return}
        self.preferred.retain(|&i|i!=index);
        self.preferred.insert(0,index);
    }
    pub fn same_connection(&self,other:&Self)->bool{
        self.mode==other.mode && self.active()==other.active() && self.ipv6==other.ipv6
    }
    pub fn change_mode(&mut self,mode:Mode)->bool{
        if mode==Mode::Custom && self.selected().is_none(){
            if self.list.is_empty(){return false}
            self.selected=Some(self.list.len()-1);
        }
        self.mode=mode;
        true
    }
    pub fn select(&mut self,i:usize)->bool{
        if i>=self.list.len(){return false}
        self.selected=Some(i);
        self.mode=Mode::Custom;
        true
    }
    pub fn add(&mut self,proxy:Proxy)->usize{
        if let Some(i)=self.list.iter().position(|p|p==&proxy){return i}
        self.list.push(proxy);
        self.list.len()-1
    }
    pub fn remove(&mut self,index:usize)->Option<Proxy>{
        if index>=self.list.len(){return None}
        if let Some(i)=self.selected{
            if i==index{
                self.selected=None;
                if self.mode==Mode::Custom{self.mode=Mode::System;}
            }else if i>index{self.selected=Some(i-1);}
        }
        self.preferred.retain_mut(|i|{
            if *i==index{return false}
            if *i>index{*i-=1;}
            true
        });
        Some(self.list.remove(index))
    }
    pub fn insert(&mut self,index:usize,proxy:Proxy){
        let index=index.min(self.list.len());
        if let Some(i)=&mut self.selected && *i>=index{*i+=1;}
        for i in &mut self.preferred{if *i>=index{*i+=1;}}
        self.list.insert(index,proxy);
    }
}
