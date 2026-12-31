//! platform/win/specific_win.cpp · ManageAppLink, psSendToMenu.
//! A link is owned by this installation only if both the target and
//! arguments match. Never resolve a broken link or follow a reparse point.
use std::{ffi::OsString,fs,io,os::windows::ffi::OsStringExt,path::PathBuf};
use windows::{core::{Interface,HSTRING},Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    System::Com::{CoCreateInstance,CoInitializeEx,CoTaskMemFree,CoUninitialize,IPersistFile,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED,STGM_READ},
    Storage::FileSystem::MoveFileW,
    UI::Shell::{FOLDERID_SendTo,FOLDERID_Startup,IShellLinkW,KF_FLAG_DEFAULT,SHGetKnownFolderPath,SLGP_RAWPATH,ShellLink}
}};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub(crate) enum Kind { Startup, SendTo, Notifications }

pub(crate) const APP_ID:&str="RAyugram.Desktop";
use windows::Win32::{System::Com::StructuredStorage::PROPVARIANT,Storage::EnhancedStorage::PKEY_AppUserModel_ID,UI::Shell::{FOLDERID_Programs,PropertiesSystem::IPropertyStore}};
impl Kind {
    pub(crate) fn arg(self)->&'static str{ match self{Self::Startup=>"-autostart",Self::SendTo=>"--",Self::Notifications=>""} }
    fn description(self)->&'static str{
        match self{
            Self::Notifications=>"RAyugram",
            Self::Startup=>"RAyugram autorun link.\nYou can disable autorun in RAyugram settings.",
            Self::SendTo=>"RAyugram send to link.\nYou can disable send to menu item in RAyugram settings.",
        }
    }
    fn folder(self)->io::Result<PathBuf>{
        let id=match self{Self::Startup=>FOLDERID_Startup,Self::SendTo=>FOLDERID_SendTo,Self::Notifications=>FOLDERID_Programs};
        // SAFETY: the shell allocates a NUL terminated string on success.
        unsafe{
            let name=SHGetKnownFolderPath(&id,KF_FLAG_DEFAULT,None)?;
            let path=PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path)
        }
    }
}

struct Apartment(bool);
impl Apartment{
    fn init()->io::Result<Self>{
        let hr=unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)};
        if hr==RPC_E_CHANGED_MODE{return Ok(Self(false))}
        hr.ok()?;
        Ok(Self(true))
    }
}
impl Drop for Apartment{
    fn drop(&mut self){if self.0{unsafe{CoUninitialize()}}}
}

struct Shortcut{
    file:PathBuf,
    exe:PathBuf,
    kind:Kind,
}
impl Shortcut{
    fn open(kind:Kind,folder:PathBuf)->io::Result<Self>{
        Ok(Self{file:folder.join("RAyugram.lnk"),exe:std::env::current_exe()?,kind})
    }
    fn read(&self)->io::Result<bool>{
        let info=match fs::symlink_metadata(&self.file){
            Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(false),
            x=>x?,
        };
        if !info.is_file()||crate::storage::protected::redirected(&info)||info.len()>1024*1024{
            return Err(io::ErrorKind::AlreadyExists.into())
        }
        let _com=Apartment::init()?;
        let mut name=vec![0u16;32768];
        let mut args=[0u16;128];
        // SAFETY: no Resolve(), no UI or shell execution, owned buffers.
        unsafe{
            let link:IShellLinkW=CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)?;
            let file:IPersistFile=link.cast()?;
            file.Load(&HSTRING::from(self.file.as_path()),STGM_READ)?;
            link.GetPath(&mut name,std::ptr::null_mut(),SLGP_RAWPATH.0 as u32)?;
            link.GetArguments(&mut args)?;
            if self.kind==Kind::Notifications{
                let props:IPropertyStore=link.cast()?;
                let value=props.GetValue(&PKEY_AppUserModel_ID)?;
                if windows::core::BSTR::try_from(&value)?.to_string()!=APP_ID{
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
            }
        }
        let value=|buf:&[u16]|OsString::from_wide(buf.split(|&c|c==0).next().unwrap_or_default());
        let exe=PathBuf::from(value(&name));
        if !self.exe.as_os_str().eq_ignore_ascii_case(exe.as_os_str())||value(&args)!=self.kind.arg(){
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok(true)
    }
    fn change(&self,on:bool)->io::Result<()>{
        if self.read()?==on{return Ok(())}
        if !on{return fs::remove_file(&self.file)}
        let _com=Apartment::init()?;
        let dir=self.exe.parent().ok_or(io::ErrorKind::InvalidInput)?;
        // The final move fails if a different program installed a link in
        // the meantime. A partial shortcut is never visible in Startup.
        let tmp=std::env::temp_dir().join(format!("RAyugram-{}.lnk",uuid::Uuid::new_v4()));
        let create=|| -> io::Result<()>{
            // SAFETY: interface lifetime is contained in this COM apartment.
            unsafe{
                let link:IShellLinkW=CoCreateInstance(&ShellLink,None,CLSCTX_INPROC_SERVER)?;
                link.SetPath(&HSTRING::from(self.exe.as_path()))?;
                link.SetArguments(&HSTRING::from(self.kind.arg()))?;
                link.SetWorkingDirectory(&HSTRING::from(dir))?;
                link.SetDescription(&HSTRING::from(self.kind.description()))?;
                if self.kind==Kind::Notifications{
                    let props:IPropertyStore=link.cast()?;
                    props.SetValue(&PKEY_AppUserModel_ID,&PROPVARIANT::from(APP_ID))?;
                    props.Commit()?;
                }
                let file:IPersistFile=link.cast()?;
                file.Save(&HSTRING::from(tmp.as_path()),true)?;
            }
            let candidate=Self{file:tmp.clone(),exe:self.exe.clone(),kind:self.kind};
            if !candidate.read()?{return Err(io::ErrorKind::NotFound.into());}
            unsafe{MoveFileW(&HSTRING::from(tmp.as_path()),&HSTRING::from(self.file.as_path()))?;}
            Ok(())
        };
        let result=create();
        if result.is_err(){let _=fs::remove_file(&tmp);}
        result
    }
}

#[derive(Default)]
pub(crate) struct Links{
    pub(crate) checked:bool,
    pub(crate) passcode_error:bool,
    #[cfg(test)]
    pub(crate) root:Option<PathBuf>,
}
impl Links{
    fn shortcut(&self,kind:Kind)->io::Result<Shortcut>{
        #[cfg(test)]
        let folder=self.root.as_deref().ok_or(io::ErrorKind::PermissionDenied)?.join(match kind{Kind::Startup=>"auto",Kind::SendTo=>"send",Kind::Notifications=>"programs"});
        #[cfg(not(test))]
        let folder=kind.folder()?;
        Shortcut::open(kind,folder)
    }
    pub(crate) fn refresh(&mut self,p:&mut crate::config::DesktopPreferences){
        if self.checked{return}
        self.checked=true;
        p.autostart=self.shortcut(Kind::Startup).and_then(|s|s.read()).unwrap_or(false);
        p.send_to=self.shortcut(Kind::SendTo).and_then(|s|s.read()).unwrap_or(false);
        if !p.autostart{p.start_minimized=false;}
    }
    pub(crate) fn registered(&self)->io::Result<bool>{
        self.shortcut(Kind::Notifications)?.read()
    }
    pub(crate) fn change(&self,kind:Kind,enabled:bool)->io::Result<()>{
        self.shortcut(kind)?.change(enabled)
    }
}

#[cfg(test)]
#[test]
fn shortcuts_roundtrip_never_replace_or_remove_foreign_links()->io::Result<()>{
    // Query known folder names only. All writes, including deletion, use
    // an independent temporary directory.
    for kind in [Kind::Startup,Kind::SendTo,Kind::Notifications]{
        assert!(kind.folder()?.is_absolute());
        let folder=std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&folder)?;
        let mut link=Shortcut::open(kind,folder.clone())?;
        assert!(!link.read()?);
        link.change(true)?;
        assert!(link.read()?);
        let data=fs::read(&link.file)?;
        link.change(true)?;
        assert_eq!(fs::read(&link.file)?,data);
        let exe=std::mem::replace(&mut link.exe,folder.join("wrong.exe"));
        assert!(link.change(false).is_err());
        assert!(link.change(true).is_err());
        assert_eq!(fs::read(&link.file)?,data);
        link.exe=exe;
        link.change(false)?;
        assert!(!link.read()?);
        link.change(false)?;
        fs::write(&link.file,b"not a shell link")?;
        assert!(link.change(true).is_err());
        assert!(link.change(false).is_err());
        assert_eq!(fs::read(&link.file)?,b"not a shell link");
        fs::remove_file(&link.file)?;
        fs::remove_dir(folder)?;
    }
    Ok(())
}
