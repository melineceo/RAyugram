//! Shell copies the HICON passed to Shell_NotifyIconW. The temporary bitmaps
//! and the icon made from them are always ours, including on a failed add.
mod taskbar;
pub(super) use taskbar::TaskbarIcon;
use crate::ui::app_icons::TrayImage;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*,
    System::Registry::{RegGetValueW,HKEY_CURRENT_USER,RRF_RT_REG_DWORD},
    UI::{Shell::*,WindowsAndMessaging::*},
};

pub(super) fn dark_taskbar()->Option<bool>{
    let mut light=0u32;
    let mut bytes=4;
    let status=unsafe{RegGetValueW(HKEY_CURRENT_USER,
        windows_sys::w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        windows_sys::w!("SystemUsesLightTheme"),RRF_RT_REG_DWORD,
        null_mut(), (&raw mut light).cast(), &mut bytes)};
    (status==ERROR_SUCCESS).then_some(light==0)
}

pub(super) fn side()->u32{
    unsafe{GetSystemMetrics(SM_CXSMICON).max(16) as u32}
}

struct Native(HICON);
impl Drop for Native {
    fn drop(&mut self){unsafe{DestroyIcon(self.0);}}
}

fn create(image: TrayImage) -> Option<Native> {
    from_pixels(image.pixels())
}

fn from_pixels(pixels: resvg::tiny_skia::Pixmap) -> Option<Native> {
    let side=pixels.width() as i32;
    let mut bits=null_mut();
    let info=BITMAPINFO {
        bmiHeader:BITMAPINFOHEADER {
            biSize:size_of::<BITMAPINFOHEADER>() as u32,
            biWidth:side,biHeight:-side,biPlanes:1,biBitCount:32,biCompression:BI_RGB,
            ..Default::default()
        },..Default::default()
    };
    // A top-down BI_RGB DIB has BGRA byte order. tiny-skia has already
    // multiplied the color channels by alpha.
    unsafe{
        let color=CreateDIBSection(null_mut(),&info,DIB_RGB_COLORS,&mut bits,null_mut(),0);
        if color.is_null(){return None;}
        if bits.is_null(){DeleteObject(color);return None;}
        let out=std::slice::from_raw_parts_mut(bits.cast::<u8>(),pixels.data().len());
        for (dst,src) in out.chunks_exact_mut(4).zip(pixels.pixels()){
            dst.copy_from_slice(&[src.blue(),src.green(),src.red(),src.alpha()]);
        }
        let mask_bytes=vec![0u8;((side as usize).div_ceil(16)*2)*side as usize];
        let mask=CreateBitmap(side,side,1,1,mask_bytes.as_ptr().cast());
        if mask.is_null(){DeleteObject(color);return None;}
        let h=CreateIconIndirect(&ICONINFO {fIcon:1,hbmColor:color,hbmMask:mask,..Default::default()});
        DeleteObject(mask);
        DeleteObject(color);
        if h.is_null(){None}else{Some(Native(h))}
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd, uID:super::ICON,
        uFlags:NIF_ICON|NIF_TIP|NIF_MESSAGE,
        uCallbackMessage:super::CALLBACK,
        ..Default::default()
    };
    for (out, c) in d.szTip.iter_mut().zip("RAyugram".encode_utf16()) {
        *out = c;
    }
    d
}

pub(super) fn remove(hwnd: HWND) {
    unsafe {Shell_NotifyIconW(NIM_DELETE,&data(hwnd));}
}

pub(super) fn set(hwnd: HWND,image:TrayImage,added:bool)->bool {
    let Some(icon)=create(image) else{return false};
    let mut d=data(hwnd);
    d.hIcon=icon.0;
    unsafe {
        let op=if added {NIM_MODIFY} else {NIM_ADD};
        Shell_NotifyIconW(op,&d)!=0 ||
        Shell_NotifyIconW(if added {NIM_ADD}else{NIM_MODIFY}, &d)!=0
    }
}

/// Follow winit's set_skip_taskbar implementation for the already created
/// root HWND. Changing ViewportBuilder::taskbar alone only affects creation.
pub(super) fn taskbar(hwnd: HWND,visible:bool)->bool {
    use windows::Win32::{System::Com::*, UI::Shell::{ITaskbarList,TaskbarList}};
    let hwnd=windows::Win32::Foundation::HWND(hwnd);
    unsafe {
        let ok=CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_ok();
        let result=CoCreateInstance::<_,ITaskbarList>(&TaskbarList,None,CLSCTX_INPROC_SERVER)
            .and_then(|list|{
                list.HrInit()?;
                if visible {list.AddTab(hwnd)} else {list.DeleteTab(hwnd)}
            });
        if ok{CoUninitialize();}
        result.is_ok()
    }
}

#[test]
fn create_and_release_tray_bitmaps_at_multiple_scales(){
    for side in [16,20,24,32,48]{
        for dark in [Some(false),Some(true),None]{
            let image=TrayImage::new("default",side,dark,321,false);
            let icon=create(image).unwrap();
            let mut info=ICONINFO::default();
            unsafe{
                assert_ne!(GetIconInfo(icon.0,&mut info),0);
                let mut bm=BITMAP::default();
                let length=GetObjectW(info.hbmColor,size_of::<BITMAP>() as i32,(&raw mut bm).cast());
                DeleteObject(info.hbmMask); DeleteObject(info.hbmColor);
                assert!(length>0);
                assert_eq!((bm.bmWidth,bm.bmHeight),(side as i32,side as i32));
            }
        }
    }
}
