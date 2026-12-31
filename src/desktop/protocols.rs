//! Core::Application::RegisterUrlScheme and lib_base/base/platform/win/
//! base_url_scheme_win.cpp. Only an explicit click in Settings calls this.
//! The two protocols share one transaction. Do not edit Windows' UserChoice.
use std::{io, path::Path, ptr::{null,null_mut}};
use windows_sys::Win32::{
    Foundation::{CloseHandle,HANDLE,INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateTransaction,RollbackTransaction},
    System::Registry::*,
};
#[cfg(not(test))]
use windows_sys::Win32::{Storage::FileSystem::CommitTransaction, UI::Shell::{SHChangeNotify,SHCNE_ASSOCCHANGED,SHCNF_IDLIST}};

const APP:&str="RAyugram";
pub(super) const ARG:&str="-url";

fn entries(exe:&Path,mut set:impl FnMut(&str,&str,&str)->io::Result<()>)->io::Result<()>{
    let exe=exe.to_str().filter(|s|exe.is_absolute()&&!s.contains(['"','\0'])&&s.to_ascii_lowercase().ends_with(".exe"))
        .ok_or(io::ErrorKind::InvalidInput)?;
    let icon=format!(r#""{exe}",0"#);
    // Use a distinct verb from the Explorer SendTo shortcut. A malformed
    // URL (including a pasted filename) can never be read as an attachment.
    let command=format!(r#""{exe}" {ARG} "%1""#);
    let capabilities=format!(r"Software\{APP}\Capabilities");
    set(&capabilities,"ApplicationName",APP)?;
    set(&capabilities,"ApplicationDescription",APP)?;
    for (scheme,description) in [("tg","URL:Telegram Link"),("tonsite","URL:TonSite Link")] {
        let id=format!("{APP}.{scheme}");
        set(&format!(r"{capabilities}\UrlAssociations"),scheme,&id)?;
        for name in [id.as_str(),scheme]{
            let path=format!(r"Software\Classes\{name}");
            set(&path,"",description)?;
            set(&path,"URL Protocol","")?;
            set(&format!(r"{path}\DefaultIcon"),"",&icon)?;
            set(&format!(r"{path}\shell\open\command"),"",&command)?;
        }
    }
    set(r"Software\RegisteredApplications",APP,&capabilities)
}

fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}

struct Transaction(HANDLE);
impl Drop for Transaction{
    fn drop(&mut self){
        // An uncommitted transaction rolls back when the last handle closes.
        unsafe{CloseHandle(self.0);}
    }
}
impl Transaction{
    fn new()->io::Result<Self>{
        let handle=unsafe{CreateTransaction(null_mut(),null_mut(),0,0,0,0,null())};
        if handle==INVALID_HANDLE_VALUE{return Err(io::Error::last_os_error())}
        Ok(Self(handle))
    }
    fn set(&self,path:&str,name:&str,value:&str)->io::Result<()>{
        let mut key=null_mut();
        let value=wide(value);
        let bytes=u32::try_from(value.len()*2).map_err(io::Error::other)?;
        // SAFETY: all strings are UTF-16 with a trailing NUL. No pointers
        // escape either synchronous call. HKEY is closed on both paths.
        unsafe{
            let status=RegCreateKeyTransactedW(HKEY_CURRENT_USER,wide(path).as_ptr(),0,null(),
                REG_OPTION_NON_VOLATILE,KEY_SET_VALUE,null(),&mut key,null_mut(),self.0,null());
            if status!=0{return Err(io::Error::from_raw_os_error(status as i32))}
            let status=RegSetValueExW(key,wide(name).as_ptr(),0,REG_SZ,value.as_ptr().cast(),bytes);
            RegCloseKey(key);
            if status!=0{return Err(io::Error::from_raw_os_error(status as i32))}
        }
        Ok(())
    }
    fn apply(&self,exe:&Path,write:impl FnMut(&str,&str,&str)->io::Result<()>)->io::Result<()>{
        let result=entries(exe,write);
        if result.is_err(){unsafe{RollbackTransaction(self.0);}}
        result
    }
}

#[cfg(not(test))]
pub(crate) fn register()->io::Result<()>{
    let executable=std::env::current_exe()?;
    let tx=Transaction::new()?;
    tx.apply(&executable,|k,n,v|tx.set(k,n,v))?;
    if unsafe{CommitTransaction(tx.0)}==0{return Err(io::Error::last_os_error())}
    unsafe{SHChangeNotify(SHCNE_ASSOCCHANGED as i32,SHCNF_IDLIST,null(),null());}
    Ok(())
}

#[cfg(test)]
pub(crate) fn register()->io::Result<()>{
    // No registry commits are compiled into a test build. Exercise the
    // native APIs under a fresh private root and always roll back.
    let root=format!(r"Software\RAyugramTest-{}",uuid::Uuid::new_v4());
    let tx=Transaction::new()?;
    tx.apply(&std::env::current_exe()?,|k,n,v|tx.set(&format!(r"{root}\{k}"),n,v))?;
    if unsafe{RollbackTransaction(tx.0)}==0{return Err(io::Error::last_os_error())}
    let mut key=null_mut();
    let status=unsafe{RegOpenKeyExW(HKEY_CURRENT_USER,wide(&root).as_ptr(),0,KEY_QUERY_VALUE,&mut key)};
    if status==0{unsafe{RegCloseKey(key);}}
    assert_eq!(status,windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND);
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn registration_tests_real_windows_calls_but_never_commits()->io::Result<()>{register()}
    #[test]
    fn protocol_handlers_only_point_at_this_executable_with_one_url()->io::Result<()>{
        let mut values=std::collections::BTreeMap::new();
        let exe=Path::new(r"C:\Папка программы\rayugram.exe");
        entries(exe,|k,n,v|{
            assert!(!k.contains("UserChoice"));
            assert!(!k.contains("AyuGram."));
            assert_eq!(values.insert((k.to_string(),n.to_string()),v.to_string()),None);
            Ok(())
        })?;
        for scheme in ["tg","tonsite"]{
            let prog=format!("RAyugram.{scheme}");
            assert_eq!(values[&(r"Software\RAyugram\Capabilities\UrlAssociations".into(),scheme.into())],prog);
            for name in [scheme,&prog] {
                let path=format!(r"Software\Classes\{name}");
                assert_eq!(values[&(path.clone(),"URL Protocol".into())],"");
                assert_eq!(values[&(format!(r"{path}\shell\open\command"),String::new())],
                    r#""C:\Папка программы\rayugram.exe" -url "%1""#);
            }
        }
        assert!(entries(Path::new("relative.exe"),|_,_,_|unreachable!()).is_err());
        assert!(entries(exe,|_,_,_|Err(io::ErrorKind::PermissionDenied.into())).is_err());
        Ok(())
    }
}
