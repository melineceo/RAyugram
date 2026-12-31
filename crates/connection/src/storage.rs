//! The proxy list, including endpoints, is a separate per-user protected blob.
//! Retain unopenable values on an unrelated settings save and refuse to silently
//! start a direct connection when a custom route cannot be read.
use super::Preferences;
use base64::{Engine,engine::general_purpose::STANDARD};
use serde::{Deserialize,Deserializer,Serialize,Serializer};
use std::{fmt,io,sync::Arc};
use zeroize::Zeroizing;

#[derive(Clone)]
pub struct Stored {
    data:Arc<str>,
    value: Option<Arc<Preferences>>,
}

impl Default for Stored{
    fn default()->Self{
        Self{data:Arc::from(""),value:Some(Arc::default())}
    }
}
impl fmt::Debug for Stored{
    fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{
        f.debug_struct("Stored").field("readable",&self.value.is_some()).finish_non_exhaustive()
    }
}

fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Не удалось прочитать настройки прокси")}
impl Stored{
    pub fn new(value:Preferences)->io::Result<Self>{
        if !value.valid(){return Err(invalid())}
        if value==Preferences::default(){return Ok(Self::default())}
        let plain=Zeroizing::new(serde_json::to_vec(&value).map_err(|_|invalid())?);
        let data=STANDARD.encode(crypt(&plain,true)?);
        Ok(Self{data:Arc::from(data),value:Some(Arc::new(value))})
    }
    pub fn preferences(&self)->io::Result<&Preferences>{self.value.as_deref().ok_or_else(invalid)}
    pub fn same_snapshot(&self,other:&Self)->bool{Arc::ptr_eq(&self.data,&other.data)||self.data==other.data}
    pub fn is_default(&self)->bool{self.data.is_empty()}
    fn decode(data:&str)->Option<Preferences>{
        let raw=STANDARD.decode(data).ok()?;
        let plain=crypt(&raw,false).ok()?;
        let cfg:Preferences=serde_json::from_slice(&plain).ok()?;
        cfg.valid().then_some(cfg)
    }
}
impl Serialize for Stored{
    fn serialize<S:Serializer>(&self,s:S)->Result<S::Ok,S::Error>{
        s.serialize_str(self.data.as_ref())
    }
}
impl<'de> Deserialize<'de> for Stored{
    fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error>{
        let data=String::deserialize(d)?;
        if data.is_empty(){return Ok(Self::default())}
        let value=Self::decode(&data).map(Arc::new);
        Ok(Self{data:data.into(),value})
    }
}

#[cfg(windows)]
fn crypt(bytes:&[u8],protect:bool)->io::Result<Zeroizing<Vec<u8>>>{
    use std::ptr::{null,null_mut};
    use windows_sys::Win32::{Foundation::LocalFree,Security::Cryptography::*};
    use zeroize::Zeroize;
    let src=CRYPT_INTEGER_BLOB{cbData:bytes.len().try_into().map_err(|_|invalid())?,pbData:bytes.as_ptr().cast_mut()};
    let mut dst=CRYPT_INTEGER_BLOB::default();
    // DPAPI reads src synchronously, allocates dst via LocalAlloc and is
    // explicitly forbidden from opening authentication UI on either path.
    unsafe{
        let ok=if protect{
            CryptProtectData(&src,null(),null(),null(),null(),CRYPTPROTECT_UI_FORBIDDEN,&mut dst)
        }else{
            CryptUnprotectData(&src,null_mut(),null(),null(),null(),CRYPTPROTECT_UI_FORBIDDEN,&mut dst)
        };
        if ok==0 || dst.pbData.is_null(){return Err(invalid())}
        let data=std::slice::from_raw_parts_mut(dst.pbData,dst.cbData as usize);
        let copy=Zeroizing::new(data.to_vec());
        data.zeroize();
        LocalFree(dst.pbData.cast());
        Ok(copy)
    }
}

#[cfg(not(windows))]
fn crypt(_:&[u8],_:bool)->io::Result<Zeroizing<Vec<u8>>>{
    Err(io::Error::new(io::ErrorKind::Unsupported,"Хранилище прокси Windows недоступно"))
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn unreadable_proxy_disables_implicit_direct_connection(){
        let broken=r#""damaged""#;
        let saved:Stored=serde_json::from_str(broken).unwrap();
        assert!(saved.preferences().is_err());
        assert_eq!(serde_json::to_string(&saved).unwrap(),broken);
    }

    #[cfg(windows)]
    #[test]
    fn protected_save_hides_server_and_credentials_and_recovers(){
        use crate::{Proxy,Kind};
        let mut cfg=Preferences::default();
        cfg.add(Proxy::new(Kind::Socks5,"test.invalid",1080,"example-user","example-pass").unwrap());
        cfg.select(0);
        let stored=Stored::new(cfg.clone()).unwrap();
        let data=serde_json::to_string(&stored).unwrap();
        for sensitive in ["test.invalid","example-user","example-pass"]{assert!(!data.contains(sensitive))}
        let loaded:Stored=serde_json::from_str(&data).unwrap();
        assert_eq!(loaded.preferences().unwrap(),&cfg);
        let mut damaged=STANDARD.decode(stored.data.as_ref()).unwrap();
        let n=damaged.len();
        damaged[n-4]^=0x55;
        assert!(Stored::decode(&STANDARD.encode(damaged)).is_none())
    }
}
