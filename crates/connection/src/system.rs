//! Resolve the Windows user's system proxy only when that mode is selected.
use super::{Kind,Proxy};
use std::{io,net::SocketAddr};

fn invalid()->io::Error {io::Error::new(io::ErrorKind::InvalidInput,"Не удалось определить системный прокси")}

fn excluded(mask:&str,addr:SocketAddr)->bool{
    let ip=addr.ip().to_string();
    mask.split([';', ' ', ',']).filter(|s|!s.is_empty()).any(|value|{
        let name=value.strip_prefix("https://").unwrap_or(value);
        let name=name.strip_suffix(&format!(":{}",addr.port())).unwrap_or(name);
        let name=name.trim_matches(['[',']']);
        if name.eq_ignore_ascii_case("<local>"){return addr.ip().is_loopback()}
        if let Some((before,after))=name.split_once('*') {
            ip.starts_with(before) && ip.ends_with(after)
        }else{name.eq_ignore_ascii_case(&ip)}
    })
}

fn parse(list:&str,bypass:&str,addr:SocketAddr)->io::Result<Option<Proxy>>{
    if excluded(bypass,addr)||list.trim().is_empty(){return Ok(None)}
    let items:Vec<_>=list.split([';',' ', ',']).filter(|s|!s.is_empty()).collect();
    let pair=["socks","https","http",""].iter().find_map(|protocol|{
        items.iter().find_map(|s|{
            let (scheme,server)=s.split_once('=').unwrap_or(("",s));
            scheme.eq_ignore_ascii_case(protocol).then_some((scheme,server))
        })
    });
    let (scheme,server)=pair.ok_or_else(invalid)?;
    let (scheme,server)=server.split_once("://").unwrap_or((scheme,server));
    let kind=match scheme.to_ascii_lowercase().as_str(){
        "socks"|"socks5"=>Kind::Socks5,
        "https"|"http"|""=>Kind::Http,
        _=>return Err(invalid())
    };
    let port=if kind==Kind::Socks5{1080}else{80};
    let (host,port)=if server.ends_with(']'){(server,port)}
        else if let Some((host,raw))=server.rsplit_once(':'){(host,raw.parse().map_err(|_|invalid())?)}
        else{(server,port)};
    Proxy::new(kind,host,port,"","").map(Some).map_err(|_|invalid())
}

#[cfg(windows)]
pub(super) fn resolve(addr:SocketAddr)->io::Result<Option<Proxy>>{
    use std::ptr::null;
    use windows_sys::Win32::{Foundation::GlobalFree,Networking::WinHttp::*};
    // The strings in both Windows proxy structures are allocated with GlobalAlloc.
    unsafe fn take(p:*mut u16)->String{
        if p.is_null(){return String::new()}
        unsafe{
            let mut size=0;
            while *p.add(size)!=0{size+=1}
            let value=String::from_utf16_lossy(std::slice::from_raw_parts(p,size));
            GlobalFree(p.cast());
            value
        }
    }
    let mut config=WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // Runs in spawn_blocking. Never give PAC servers automatic logon credentials.
    unsafe{
        if WinHttpGetIEProxyConfigForCurrentUser(&mut config)==0{
            let error=io::Error::last_os_error();
            if error.kind()==io::ErrorKind::NotFound{return Ok(None)}
            return Err(error)
        }
        let manual=take(config.lpszProxy);
        let bypass=take(config.lpszProxyBypass);
        let pac=take(config.lpszAutoConfigUrl);
        if config.fAutoDetect!=0 || !pac.is_empty(){
            let target:Vec<_>=format!("https://{addr}/\0").encode_utf16().collect();
            let script:Vec<_>=pac.encode_utf16().chain([0]).collect();
            let session=WinHttpOpen(null(),WINHTTP_ACCESS_TYPE_NO_PROXY,null(),null(),0);
            if session.is_null(){return Err(io::Error::last_os_error())}
            let mut options=WINHTTP_AUTOPROXY_OPTIONS::default();
            if !pac.is_empty(){
                options.dwFlags=WINHTTP_AUTOPROXY_CONFIG_URL;
                options.lpszAutoConfigUrl=script.as_ptr();
            }else{
                options.dwFlags=WINHTTP_AUTOPROXY_AUTO_DETECT;
                options.dwAutoDetectFlags=WINHTTP_AUTO_DETECT_TYPE_DHCP|WINHTTP_AUTO_DETECT_TYPE_DNS_A;
            }
            let mut answer=WINHTTP_PROXY_INFO::default();
            WinHttpSetTimeouts(session,3000,3000,3000,3000);
            let ok=WinHttpGetProxyForUrl(session,target.as_ptr(),&mut options,&mut answer);
            WinHttpCloseHandle(session);
            if ok!=0{
                let server=take(answer.lpszProxy);
                let except=take(answer.lpszProxyBypass);
                if answer.dwAccessType==WINHTTP_ACCESS_TYPE_NO_PROXY{return Ok(None)}
                if server.is_empty(){return Err(invalid())}
                return parse(&server,&except,addr);
            }
            if !pac.is_empty() && manual.is_empty(){return Err(invalid())}
        }
        parse(&manual,&bypass,addr)
    }
}

#[cfg(not(windows))]
pub(super) fn resolve(addr:SocketAddr)->io::Result<Option<Proxy>>{
    let server=std::env::var("ALL_PROXY").or_else(|_|std::env::var("HTTPS_PROXY")).unwrap_or_default();
    parse(&server,&std::env::var("NO_PROXY").unwrap_or_default(),addr)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn system_settings_select_socks_or_https_and_respect_exclusions(){
        let addr="192.0.2.3:443".parse().unwrap();
        assert_eq!(parse("http=a:8888;https=b:3128;socks=c:1080","<local>",addr).unwrap().unwrap().kind,Kind::Socks5);
        assert_eq!(parse("http=a:8888;https=b:3128","",addr).unwrap().unwrap().host(),"b");
        assert!(parse("a:8888","127.*; 192.0.2.*",addr).unwrap().is_none());
        assert!(parse("https=a:0","",addr).is_err());
    }
}
