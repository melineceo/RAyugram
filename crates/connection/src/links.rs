use crate::{Proxy,Kind,Field,config::{base64_key,decode_secret}};
use base64::{Engine,engine::general_purpose::URL_SAFE_NO_PAD};
use url::Url;

fn escaped(text:&str)->String{
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>().replace('+',"%20")
}

impl Proxy{
    pub fn link(&self,qr:bool)->Option<String>{
        let scheme=match self.kind{Kind::Socks5=>"socks",Kind::Mtproto=>"proxy",Kind::Web=>"webproxy",Kind::Http=>return None};
        let prefix=if qr{"tg://"}else{"https://t.me/"};
        let address=if self.kind==Kind::Web{self.endpoint()}else{self.host().into()};
        let mut url=format!("{prefix}{scheme}?server={}",escaped(&address));
        if self.kind!=Kind::Web{url.push_str(&format!("&port={}",self.port()));}
        if self.kind==Kind::Socks5{
            if !self.username().is_empty(){url.push_str(&format!("&user={}",escaped(self.username())))}
            if !self.password().is_empty(){url.push_str(&format!("&pass={}",escaped(self.password())))}
        }else{
            let key=if self.kind==Kind::Web && !self.username().is_empty(){
                let bytes=decode_secret(self.password()).ok()?;
                URL_SAFE_NO_PAD.encode([&[0x70][..],&bytes].concat())
            }else{self.password().into()};
            url.push_str("&secret=");
            url.push_str(&key);
        }
        Some(url)
    }
    pub fn from_link(text:&str)->Result<Self,Field>{
        let text=text.trim();
        if text.len()>8192 || text.chars().any(char::is_control){return Err(Field::Host)}
        let input=if text.contains("://"){text.to_string()}else{format!("https://{text}")};
        let url=Url::parse(&input).map_err(|_|Field::Host)?;
        if !url.username().is_empty() || url.password().is_some() || url.port().is_some(){return Err(Field::Host)}
        let host=url.host_str().ok_or(Field::Host)?;
        let command=match url.scheme(){
            "tg" if matches!(url.path(),""|"/")=>host,
            "http"|"https" if matches!(host.strip_prefix("www.").unwrap_or(host),"t.me"|"telegram.me"|"telegram.dog")=>url.path().trim_matches('/'),
            _=>return Err(Field::Host)
        };
        let kind=match command.to_ascii_lowercase().as_str(){
            "proxy"=>Kind::Mtproto,"socks"=>Kind::Socks5,"webproxy"=>Kind::Web,_=>return Err(Field::Host)
        };
        let field=|name:&str|url.query_pairs().find(|(k,_)|k.eq_ignore_ascii_case(name)).map(|(_,v)|v.into_owned()).unwrap_or_default();
        let mut server=field("server");
        if kind==Kind::Web && server.is_empty(){server=field("host");}
        let port=field("port").parse::<u16>().unwrap_or_default();
        let password=if kind.uses_secret(){
            let value=field("secret").replace(['+',' '],"-").replace('/',"_");
            if kind==Kind::Web{
                let marked=base64_key(&value).filter(|v|v.len()>=17 && v[0]==0x70);
                if let Some(bytes)=marked{
                    bytes[1..].iter().map(|b|format!("{b:02x}")).collect()
                }else{
                    if server.trim_end_matches('/').trim_start_matches("https://").contains('/') {return Err(Field::Secret)}
                    value
                }
            }else{value}
        }else{field("pass")};
        Self::new(kind,&server,port,&field("user"),&password)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::{Mode,Preferences};
    const KEY:&str="000102030405060708090a0b0c0d0e0f";
    #[test]
    fn proxy_links_preserve_fields_and_do_not_leak_to_debug(){
        for proxy in [
            Proxy::new(Kind::Socks5,"[::1]",1080,"Имя & +","pre?a#=%").unwrap(),
            Proxy::new(Kind::Mtproto,"telegram.example",443,"",KEY).unwrap(),
            Proxy::new(Kind::Web,"https://Proxy.Example.COM/dobry-cola-super-app/",0,"",KEY).unwrap(),
            Proxy::new(Kind::Web,"proxy.example.com",443,"",&format!("dd{KEY}")).unwrap(),
        ]{
            for qr in [true,false]{
                let url=proxy.link(qr).unwrap();
                assert_eq!(Proxy::from_link(&url).unwrap(),proxy);
            }
            let debug=format!("{proxy:?}");
            assert!(!debug.contains(proxy.password()) && !debug.contains(proxy.host()));
        }
        assert!(Proxy::new(Kind::Http,"localhost",8080,"","").unwrap().link(false).is_none());
        let proxy=Proxy::from_link("telegram.dog/SOCKS?server=localhost&port=1080").unwrap();
        assert_eq!(proxy.kind,Kind::Socks5);
        for link in ["https://t.me.example/proxy","tg://socks/foo","https://u@t.me/socks","https://t.me:8443/socks"] {
            assert!(Proxy::from_link(&format!("{link}?server=localhost&port=1080")).is_err());
        }
    }
    #[test]
    fn bridge_matches_ayugram_vectors(){
        for (path,prefix,tag) in [
            ("","","MHLEY5PmW1GWqJkSrlmJpvJUiLhBH_QKy6yKg8a0JPk"),
            ("","dd","IpJrt3e7sKtzPyoXy6w-Zj6GGEvsvclN66JzQEfPYLA"),
            ("dobry-cola-super-app/","","hHz99Xs93EN1j91G9gpNepXwGNNt5YdAFkEVk_LlqdQ"),
            ("dobry-cola-super-app/","dd","TGUkZaevsavLbHvlNWipnRoYxgzZ51ioWvbxgGT3wHo"),
        ]{
            let p=Proxy::new(Kind::Web,&format!("proxy.EXAMPLE.COM/{path}"),0,"",&format!("{prefix}{KEY}")).unwrap();
            assert_eq!(p.web_bridge().unwrap(),format!("https://proxy.example.com/{path}?bridge={tag}"));
        }
    }
    #[test]
    fn validation_and_no_ambiguous_web_domains(){
        for host in ["localhost","127.0.0.1","127.1","0x7f.1","0177.0.0.1","[::1]","site.example:443","site..example","http://a.example","a.example/../","a.example/b//c","a.example/_c","a.example/x%2fy","a.example?url","a.example/a.b","a.example/A//"]{
            assert!(Proxy::new(Kind::Web,host,443,"",KEY).is_err(),"{host}")
        }
        assert!(Proxy::from_link(&format!("tg://webproxy?server=proxy.example/path&secret={KEY}")).is_err());
        assert_eq!(Proxy::new(Kind::Socks5," ",0,"",""),Err(Field::Host));
        assert_eq!(Proxy::new(Kind::Socks5,"x",0,"",""),Err(Field::Port));
        assert_eq!(Proxy::new(Kind::Http,"x",80,"","p"),Err(Field::Username));
        assert_eq!(Proxy::new(Kind::Mtproto,"x",443,"",""),Err(Field::Secret));
        assert!(Proxy::new(Kind::Mtproto,"x",443,"",&format!("00{KEY}")).is_err());
        let tls=format!("ee{KEY}6578616d706c652e6f7267");
        assert!(Proxy::new(Kind::Mtproto,"x",443,"",&tls).is_ok());
        assert!(Proxy::new(Kind::Web,"a.example",443,"",&tls).is_err());
    }
    #[test]
    fn list_selects_last_and_reindexes_on_delete_and_restore(){
        let mut p=Preferences::default();
        assert!(!p.change_mode(Mode::Custom));
        let first=Proxy::new(Kind::Mtproto,"one.example",443,"",KEY).unwrap();
        let second=Proxy::new(Kind::Mtproto,"two.example",443,"",KEY).unwrap();
        assert_eq!(p.add(first.clone()),0);
        assert_eq!(p.add(second.clone()),1);
        assert_eq!(p.add(first.clone()),0);
        assert!(p.change_mode(Mode::Custom)&&p.can_rotate());
        assert_eq!(p.active(),Some(&second));
        let original=p.clone();
        p.remove(0);
        assert!(original.same_connection(&p));
        assert_eq!(p.selected,Some(0));
        p.insert(0,first);
        assert_eq!(p,original);
        p.remove(1);
        assert_eq!(p.mode,Mode::System);
        assert!(p.selected().is_none());
    }
}
