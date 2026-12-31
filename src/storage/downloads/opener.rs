//! Desktop launch rules for completed downloads. The UI decides on the
//! warning, this module has no implicit action on receipt or on rendering.
use super::*;
use crate::config::DownloadPreferences;

// Extension sets from AyuGram Desktop's core/mime_type.cpp (Windows).
const IMAGE:&str="afdesign ai avif bmp dng gif heic icns ico jfif jpeg jpg jpg-large jxl nef png
png-large psd qoi raw sketch svg tga tif tiff webp";
const VIDEO:&str="3g2 3gp 3gpp aep avi flv h264 m4s m4v mkv mov mp4 mpeg mpg ogv srt tgs tgv vob webm
wmv";
const AUDIO:&str="aac ac3 aif amr caf cda cue flac m4a m4b mid midi mp3 ogg opus wav wma";
const DOCUMENT:&str="pdf doc docx ppt pptx pps ppsx xls xlsx txt rtf odt ods odp csv text log tl tex xspf
xml djvu diag ps ost kml pub epub mobi cbr cbz fb2 prc ris pem p7b m3u m3u8 wpd wpl
htm html xhtml key";
const ARCHIVE:&str="7z arj bz2 gz rar tar xz z zip zst";
const THEME_FILE:&str="tdesktop-theme tdesktop-palette tgios-theme attheme";
const OTHER_BENIGN:&str="c cc cpp cxx h m mm swift cs ts class java css ninja cmake patch diff plist gyp
gitignore strings asoundrc torrent csr json xaml md keylayout sql sln xib mk dmg img
iso vcd pdb eot ics ips ipa core mem pcap ovpn part pcapng dmp pkpass dat zxp crash
file bak gbr plain dlc fon fnt otf ttc ttf gpx db rss cur tdesktop-endpoints";
const EXECUTABLE:&str="ad ade adp ahk app application appref-ms asp aspx asx bas bat bin cab cdxml cer cfg
cgi chi chm cmd cnt com conf cpl crt csh der diagcab dll drv eml exe fon fxp gadget
grp hlp hpj hta htt inf ini ins inx isp isu its jar jnlp job js jse jsp key ksh lexe
library-ms lnk local lua mad maf mag mam manifest maq mar mas mat mau mav maw mcf mda
mdb mde mdt mdw mdz mht mhtml mjs mmc mof msc msg msh msh1 msh2 msh1xml msh2xml
mshxml msi msp mst ops osd paf pcd phar php php3 php4 php5 php7 phps php-s pht phtml
pif pl plg pm pod prf prg ps1 ps2 ps1xml ps2xml psc1 psc2 psd1 psm1 pssc pst py py3
pyc pyd pyi pyo pyw pyzw pyz rb reg rgs scf scr sct search-ms settingcontent-ms sh
shb shs slk sys swf t tmp u3p url vb vbe vbp vbs vbscript vdx vsmacros vsd vsdm vsdx
vss vssm vssx vst vstm vstx vsw vsx vtx website wlua ws wsc wsf wsh xbap xll xlsb
xlsm xnk xs";
const REVEALS_IP:&str="htm html svg m4v m3u m3u8 xhtml xml kml kmz xspf wpl";

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Warning {
    Executable, Unknown, Address,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Action {
    Reveal, Choose, Open,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct Intent {
    pub action:Action,
    pub extension:String,
    pub warning:Option<Warning>,
}

impl Intent {
    pub fn for_path(path:&Path,settings:&DownloadPreferences)->Self {
        let extension=path.extension().and_then(|s|s.to_str()).unwrap_or_default().to_ascii_lowercase();
        if extension.is_empty(){
            // An extensionless name must never be expanded to a sibling executable.
            return Self{action:Action::Choose,extension,warning:None};
        }
        let within=|list:&str|list.split_ascii_whitespace().any(|s|s==extension);
        let executable=within(EXECUTABLE);
        let ip=!executable && within(REVEALS_IP);
        let warning=if ip && !settings.skip_ip_warning {
            Some(Warning::Address)
        }else if settings.no_warning_extensions.contains(&extension){
            None
        }else if executable{
            Some(Warning::Executable)
        }else if ![IMAGE,VIDEO,AUDIO,DOCUMENT,ARCHIVE,THEME_FILE,OTHER_BENIGN].into_iter().any(within){
            Some(Warning::Unknown)
        }else{None};
        Self{extension,warning,action:Action::Open}
    }
    pub fn remember(&self,settings:&mut DownloadPreferences) {
        match self.warning{
            Some(Warning::Address)=>settings.skip_ip_warning=true,
            Some(Warning::Executable|Warning::Unknown) if !self.extension.is_empty()=>{
                settings.no_warning_extensions.insert(self.extension.clone());
            }
            _=>{}
        }
    }
}

impl Manager{
    // Run on a dedicated worker thread. Check the catalog again AFTER
    // any confirmation and take the file name only from that catalog.
    pub(crate) fn launch(&self,id:Id,action:Action)->io::Result<()>{
        let path=self.verified_path(id)?;
        if action==Action::Open && path.extension().is_none_or(|e|e.is_empty()){
            return Err(invalid());
        }
        #[cfg(windows)]
        {open_shell(&path,action)}
        #[cfg(not(windows))]
        {Err(io::ErrorKind::Unsupported.into())}
    }
}

#[cfg(windows)]
pub(crate) fn reveal_file(path:&Path)->io::Result<()> {
    open_shell(path,Action::Reveal)
}

#[cfg(windows)]
fn open_shell(path:&Path,action:Action)->io::Result<()>{
    use std::{os::windows::ffi::OsStrExt,ptr::{null,null_mut}};
    use windows_sys::Win32::{System::Com::*,UI::{Shell::*,WindowsAndMessaging::SW_SHOWNORMAL}};
    let name=path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if !path.is_absolute() || name[..name.len()-1].contains(&0) {return Err(invalid());}
    let hr=|code:i32|if code<0&&code!=0x800704c7u32 as i32{
        Err(io::Error::from_raw_os_error(code))
    }else{Ok(())};
    // SAFETY: each invocation runs on a fresh worker. The absolute file
    // path is a single NUL-terminated argument, never a command line.
    unsafe{
        let initialized=CoInitializeEx(null(),COINIT_APARTMENTTHREADED as u32);
        if initialized<0{return Err(io::Error::from_raw_os_error(initialized));}
        let choose=||SHOpenWithDialog(null_mut(),&OPENASINFO{
            pcszFile:name.as_ptr(),pcszClass:null(),oaifInFlags:OAIF_EXEC|OAIF_ALLOW_REGISTRATION,
        });
        let result=match action{
            Action::Choose=>hr(choose()),
            Action::Reveal=>{
                let mut item=null_mut();
                let status=SHParseDisplayName(name.as_ptr(),null_mut(),&mut item,0,null_mut());
                if status<0||item.is_null(){
                    Err(io::Error::from_raw_os_error(status))
                }else{
                    let result=SHOpenFolderAndSelectItems(item,0,null(),0);
                    CoTaskMemFree(item.cast());
                    hr(result)
                }
            }
            Action::Open=>{
                let code=ShellExecuteW(null_mut(),windows_sys::w!("open"),name.as_ptr(),null(),null(),SW_SHOWNORMAL) as isize;
                if code>32{Ok(())}else if code==31{hr(choose())}else{Err(io::Error::last_os_error())}
            }
        };
        CoUninitialize();
        result
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn extensionless_files_never_use_shell_associations(){
        for file in ["readme","file.",".env"]{
            let i=Intent::for_path(Path::new(file),&Default::default());
            assert_eq!(i.action,Action::Choose);
            assert!(i.warning.is_none());
        }
    }
    #[test]
    fn remember_affects_only_the_confirmed_type_and_survives_save(){
        let mut prefs=DownloadPreferences::default();
        let plan=|path:&str,p:&DownloadPreferences|Intent::for_path(Path::new(path),p);
        assert_eq!(plan("x.pdf",&prefs).warning,None);
        assert_eq!(plan("a.exe.png",&prefs).warning,None);
        assert_eq!(plan("a.png.EXE",&prefs).warning,Some(Warning::Executable));
        assert_eq!(plan("a.key",&prefs).warning,Some(Warning::Executable));
        let apk=plan("a.apk",&prefs);
        assert_eq!(apk.warning,Some(Warning::Unknown));
        apk.remember(&mut prefs);
        let ip=plan("a.SVG",&prefs);
        assert_eq!(ip.warning,Some(Warning::Address));
        ip.remember(&mut prefs);
        let restored=serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(plan("different.APK",&restored).warning,None);
        assert_eq!(plan("site.html",&restored).warning,None);
        assert_eq!(plan("a.exe",&restored).warning,Some(Warning::Executable));
        assert_eq!(plan("a.plugin",&restored).warning,Some(Warning::Unknown));
    }
}
