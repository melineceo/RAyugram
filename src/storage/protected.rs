//! User-bound storage for recreatable media and the downloads index. Binding
//! each blob to the intended entry prevents swapping filenames between slots.
use std::{fs, io, path::Path};
use zeroize::Zeroizing;

#[cfg(windows)]
fn crypt(src:&[u8], scope:&[u8], protect:bool) -> io::Result<Zeroizing<Vec<u8>>> {
    use windows_sys::Win32::{Foundation::LocalFree,Security::Cryptography::*};
    use std::ptr::{null,null_mut};
    use zeroize::Zeroize;
    let input = |value:&[u8]| -> io::Result<_> {
        Ok(CRYPT_INTEGER_BLOB{cbData:u32::try_from(value.len()).map_err(io::Error::other)?,pbData:value.as_ptr().cast_mut()})
    };
    let (data, binding) = (input(src)?,input(scope)?);
    let mut output=CRYPT_INTEGER_BLOB::default();
    // SAFETY: The inputs remain alive through this synchronous call.
    // The returned blob belongs to the caller and must be freed with LocalFree.
    unsafe {
        let success = if protect {
            CryptProtectData(&data,null(),&binding,null(),null(),CRYPTPROTECT_UI_FORBIDDEN,&mut output)
        } else {
            CryptUnprotectData(&data,null_mut(),&binding,null(),null(),CRYPTPROTECT_UI_FORBIDDEN,&mut output)
        };
        if success==0 || output.pbData.is_null(){ return Err(io::Error::last_os_error()) }
        let data=std::slice::from_raw_parts_mut(output.pbData,output.cbData as usize);
        let result=Zeroizing::new(data.to_vec());
        data.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}
#[cfg(not(windows))]
fn crypt(_: &[u8], _: &[u8], _: bool)->io::Result<Zeroizing<Vec<u8>>>{
    Err(io::Error::new(io::ErrorKind::Unsupported,"Хранилище Windows недоступно"))
}
pub(crate) fn seal(scope:&[u8],data:&[u8])->io::Result<Zeroizing<Vec<u8>>>{crypt(data,scope,true)}
pub(crate) fn open(scope:&[u8],data:&[u8])->io::Result<Zeroizing<Vec<u8>>>{crypt(data,scope,false)}

pub(crate) fn redirected(info:&fs::Metadata)->bool{
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    info.is_symlink()
}

// Cache scans must never descend through directory symlinks or junctions.
pub(crate) fn directory(path:&Path)->io::Result<bool>{
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() && !redirected(&m)=>Ok(true),
        Ok(_)=>Err(io::Error::new(io::ErrorKind::InvalidData,"Некорректная папка кэша")),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(e),
    }
}

pub(crate) fn small_file(path:&Path,limit:u64)->io::Result<Vec<u8>>{
    use io::Read;
    let info=fs::symlink_metadata(path)?;
    if !info.is_file() || redirected(&info) || info.len()>limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data=Vec::with_capacity(info.len() as usize);
    fs::File::open(path)?.take(limit+1).read_to_end(&mut data)?;
    if data.len() as u64>limit {return Err(io::ErrorKind::InvalidData.into());}
    Ok(data)
}
