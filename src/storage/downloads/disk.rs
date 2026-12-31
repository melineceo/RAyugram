//! Only act on the same on-disk file that was published. The user may
//! move, edit, or replace it while a menu or confirmation is on screen.
use super::*;
use std::fs::File;
#[cfg(windows)]
use std::{os::windows::{fs::{OpenOptionsExt,MetadataExt},io::AsRawHandle,ffi::OsStrExt},
    io::Write};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::*;

#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub(super) struct Identity {
    pub(super) size:u64,
    volume:u64,
    id:[u8;16],
    created:u64,
    modified:u64,
}

fn changed()->io::Error{
    io::Error::new(io::ErrorKind::InvalidData,"Файл был перемещён или изменён.")
}

#[cfg(windows)]
fn identity(file:&File,info:&fs::Metadata)->io::Result<Identity>{
    let mut id=FILE_ID_INFO::default();
    // SAFETY: file remains open, and Windows receives a buffer matching FileIdInfo.
    let got=unsafe{GetFileInformationByHandleEx(file.as_raw_handle(),FileIdInfo,
        (&raw mut id).cast(),size_of::<FILE_ID_INFO>() as u32)};
    if got==0{
        // Not all removable drives implement the 128-bit FileIdInfo class.
        let mut basic=BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: basic is a valid writable BY_HANDLE_FILE_INFORMATION.
        if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut basic)}==0{
            return Err(io::Error::last_os_error());
        }
        id.VolumeSerialNumber=basic.dwVolumeSerialNumber as u64;
        id.FileId.Identifier[..4].copy_from_slice(&basic.nFileIndexLow.to_le_bytes());
        id.FileId.Identifier[4..8].copy_from_slice(&basic.nFileIndexHigh.to_le_bytes());
    }
    if id.FileId.Identifier==[0;16]{return Err(changed());}
    Ok(Identity{size:info.len(),volume:id.VolumeSerialNumber,id:id.FileId.Identifier,created:info.creation_time(),modified:info.last_write_time()})
}

#[cfg(unix)]
fn identity(_: &File,info:&fs::Metadata)->io::Result<Identity>{
    use std::os::unix::fs::MetadataExt;
    Ok(Identity{size:info.len(),volume:info.dev(),id:u128::from(info.ino()).to_le_bytes(),created:info.mtime() as u64,modified:info.mtime_nsec() as u64})
}

fn inspect(path:&Path,remove:bool)->io::Result<(File,Identity)>{
    if !path.is_absolute() || path.file_name().is_none(){return Err(changed());}
    #[cfg(windows)]
    if path.file_name().is_some_and(|n|n.encode_wide().any(|ch|ch==b':' as u16)){return Err(changed());}
    let mut options=File::options();
    #[cfg(windows)]
    {
        options.access_mode(FILE_READ_ATTRIBUTES|if remove{DELETE}else{0})
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(if remove{FILE_SHARE_READ}else{FILE_SHARE_READ|FILE_SHARE_DELETE|FILE_SHARE_WRITE});
    }
    #[cfg(not(windows))]
    {
        let _=remove;
        if protected::redirected(&fs::symlink_metadata(path)?){return Err(changed());}
        options.read(true);
    }
    let file=options.open(path)?;
    let info=file.metadata()?;
    if protected::redirected(&info)||!info.is_file()||info.len()==0{return Err(changed());}
    let id=identity(&file,&info)?;
    Ok((file,id))
}
pub(super) fn read(path:&Path)->io::Result<Identity>{
    inspect(path,false).map(|(_,id)|id)
}
pub(super) fn remove(path:&Path,expected:Identity)->io::Result<()>{
    let (file,id)=inspect(path,true)?;
    if expected!=id{return Err(changed());}
    #[cfg(windows)]
    {
        let disposition=FILE_DISPOSITION_INFO{DeleteFile:true};
        // SAFETY: mark the very handle we validated, with no second path lookup.
        let ok=unsafe{SetFileInformationByHandle(file.as_raw_handle(),FileDispositionInfo,
            (&raw const disposition).cast(),size_of::<FILE_DISPOSITION_INFO>() as u32)};
        if ok==0{return Err(io::Error::last_os_error());}
        Ok(())
    }
    #[cfg(not(windows))]
    {
        drop(file);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
pub(crate) fn mark_downloaded(path:&Path){
    use windows_sys::Win32::System::Registry::{RegGetValueW,HKEY_CURRENT_USER,RRF_RT_REG_DWORD};
    let mut policy=0u32;
    let mut length=size_of::<u32>() as u32;
    // SAFETY: both names are static UTF-16 strings. The DWORD destination
    // is four bytes, and the type is restricted to REG_DWORD.
    let status=unsafe{RegGetValueW(HKEY_CURRENT_USER,
        windows_sys::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\Attachments"),
        windows_sys::w!("SaveZoneInformation"),RRF_RT_REG_DWORD,
        std::ptr::null_mut(),(&raw mut policy).cast(),&mut length)};
    if status==0 && policy==1{return;}
    let mut zone=path.as_os_str().to_owned();
    zone.push(":Zone.Identifier");
    // FAT and some network file systems have no alternate data streams.
    if let Ok(mut stream)=File::options().create(true).write(true).truncate(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(zone){
        let _=stream.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}
#[cfg(not(windows))]
pub(crate) fn mark_downloaded(_: &Path){}
