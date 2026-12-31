//! Native WEB proxy carrier. Separate from Mini Apps, with no shared
//! navigation, Telegram API, browser profile or inherited site permissions.
use std::{cell::Cell,io,num::NonZeroIsize,rc::Rc};
use raw_window_handle::{HandleError,HasWindowHandle,RawWindowHandle,Win32WindowHandle,WindowHandle};
use rayugram_connection::{WebHost,WebPage};
use reqwest::Url;
use webview2_com::{
    BasicAuthenticationRequestedEventHandler,ClientCertificateRequestedEventHandler,
    WebResourceRequestedEventHandler,take_pwstr,Microsoft::Web::WebView2::Win32::*,
};
use windows::core::{Interface,PWSTR,w};
use windows_sys::Win32::{Foundation::HWND,UI::WindowsAndMessaging::*};
use wry::{WebView,WebViewBuilderExtWindows,WebViewExtWindows};

pub(super) struct Host;

impl WebHost for Host{
    fn launch(&self,page:WebPage)->io::Result<()>{
        std::thread::Builder::new().name("rayugram-web-proxy".into()).spawn(move||{
            // WebView errors can include the credentialed bridge URL.
            // Signal failure by dropping the page instead of logging them.
            if run(page,|_|Ok(())).is_err(){tracing::warn!("WEB proxy page closed");}
        })?;
        Ok(())
    }
}

struct Parent(NonZeroIsize);
impl Parent{
    fn new()->io::Result<Self>{
        // SAFETY: this thread owns this window until after WebView2 is gone.
        let handle=unsafe{CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,
            windows_sys::w!("STATIC"),std::ptr::null(),WS_POPUP,0,0,1,1,
            std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null())};
        NonZeroIsize::new(handle as isize).map(Self).ok_or_else(io::Error::last_os_error)
    }
}
impl HasWindowHandle for Parent{
    fn window_handle(&self)->Result<WindowHandle<'_>,HandleError>{
        let raw=RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // SAFETY: valid only for the lifetime of this thread's Parent.
        Ok(unsafe{WindowHandle::borrow_raw(raw)})
    }
}
impl Drop for Parent{
    fn drop(&mut self){unsafe{DestroyWindow(self.0.get() as HWND);}}
}

fn allowed_resource(domain:&str,target:&str)->bool{
    Url::parse(target).is_ok_and(|u|matches!(u.scheme(),"https"|"wss")&&u.host_str()==Some(domain)
        &&u.port_or_known_default()==Some(443)&&u.username().is_empty()&&u.password().is_none())
}

fn restrict(view:&WebView,domain:String)->windows::core::Result<()>{
    let web=view.webview();
    let env=view.environment();
    // SAFETY: WebView2 and all its callbacks run on the owning STA. The
    // registrations and environment are released with the controller.
    unsafe{
        let settings=web.Settings()?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        web.cast::<ICoreWebView2_8>()?.SetIsMuted(true)?;
        let mut token=0;
        web.cast::<ICoreWebView2_10>()?.add_BasicAuthenticationRequested(
            &BasicAuthenticationRequestedEventHandler::create(Box::new(|_,args|{
                if let Some(args)=args{args.SetCancel(true)?;}
                Ok(())
            })),&mut token)?;
        web.cast::<ICoreWebView2_5>()?.add_ClientCertificateRequested(
            &ClientCertificateRequestedEventHandler::create(Box::new(|_,args|{
                if let Some(args)=args{args.SetCancel(true)?;args.SetHandled(true)?;}
                Ok(())
            })),&mut token)?;
        if let Ok(advanced)=web.cast::<ICoreWebView2_22>(){
            advanced.AddWebResourceRequestedFilterWithRequestSourceKinds(w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL)?;
        }else{
            web.AddWebResourceRequestedFilter(w!("*"),COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        }
        web.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move|_,args|{
            if let Some(args)=args{
                let request=args.Request()?;
                let mut raw=PWSTR::null();
                request.Uri(&mut raw)?;
                if !allowed_resource(&domain,&take_pwstr(raw)){
                    let denied=env.CreateWebResourceResponse(None,403,w!("Forbidden"),w!("Cache-Control: no-store"))?;
                    args.SetResponse(&denied)?;
                }else{
                    request.Headers()?.RemoveHeader(w!("Cookie"))?;
                }
            }
            Ok(())
        })),&mut token)?;
    }
    Ok(())
}

// Minimal interop expected by a Telegram WEB provider. Grant the top
// document only the binary carrier, never a handle to the desktop client.
const INIT:&str=r#"(()=>{
for (const name of ['RTCPeerConnection','webkitRTCPeerConnection','WebTransport','WebAssembly']) {
  try {Object.defineProperty(window,name,{value:undefined,configurable:false,writable:false});} catch (_) {}
}
if(window.top!==window || window.location.origin!==__ORIGIN__)return;
const push=window.ipc.postMessage.bind(window.ipc);
let listener;
const api={
  set onmessage(fn){listener=typeof fn==='function'?fn:null},
  get onmessage(){return listener},
  heartbeat(){push('h')},
  postMessage(data){
    if(typeof data==='string'){push('c'+data);return;}
    if(!(data instanceof ArrayBuffer)||data.byteLength>1572850){push('f');return;}
    const bytes=new Uint8Array(data);
    let raw='';
    for(let p=0;p<bytes.length;p+=8192)raw+=String.fromCharCode(...bytes.subarray(p,p+8192));
    push('b'+btoa(raw));
  },
  receive(id,b64){
    try {
      const bytes=Uint8Array.from(atob(b64),c=>c.charCodeAt(0));
      listener({data:bytes.buffer});
      push('a'+id);
    } catch(_){push('f')}
  }
};
Object.defineProperty(window,'TelegramWebProxy',{value:Object.freeze(api)});
api.heartbeat();
})()"#;

fn run(mut page:WebPage,setup:impl FnOnce(&WebView)->windows::core::Result<()>)->anyhow::Result<()>{
    let parsed=Url::parse(page.url())?;
    let domain=parsed.host_str().ok_or_else(||anyhow::anyhow!("WEB endpoint"))?.to_owned();
    let origin=serde_json::to_string(&parsed.origin().ascii_serialization())?;
    let owner=Parent::new()?;
    let base=crate::config::AppPaths::discover()?.settings.with_file_name("wvproxy");
    let mut context=wry::WebContext::new(Some(base));
    let url=zeroize::Zeroizing::new(page.url().to_owned());
    let input=page.input();
    let invalid=Rc::new(Cell::new(false));
    let failed=invalid.clone();
    let view=wry::WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_focused(false)
        .with_incognito(true)
        .with_devtools(false)
        .with_general_autofill_enabled(false)
        .with_browser_accelerator_keys(false)
        .with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
        .with_additional_browser_args("--force-webrtc-ip-handling-policy=disable_non_proxied_udp --mute-audio")
        .with_download_started_handler(|_,_|false)
        .with_new_window_req_handler(|_,_|wry::NewWindowResponse::Deny)
        .with_permission_handler(|_|wry::PermissionResponse::Deny)
        .with_navigation_handler(move|next|next==*url)
        .with_initialization_script_for_main_only(INIT.replace("__ORIGIN__",&origin),false)
        .with_ipc_handler(move|req|{
            if !input.post(&req.uri().to_string(),req.body()){failed.set(true);}
        })
        .build_as_child(&owner)?;
    restrict(&view,domain)?;
    setup(&view)?;
    if page.input().closed(){return Ok(())}
    view.load_url(page.url())?;
    loop{
        // SAFETY: handle messages of this thread only. Check termination also
        // when the page is idle and WebView2 has throttled its own timers.
        unsafe{
            let mut msg=std::mem::zeroed();
            for _ in 0..64{
                if PeekMessageW(&mut msg,std::ptr::null_mut(),0,0,PM_REMOVE)==0{break}
                if msg.message==WM_QUIT{return Ok(())}
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if invalid.get(){break}
        while let Some(script)=match page.next_script(){
            Ok(value)=>value,
            Err(_)=>return Ok(()),
        }{view.evaluate_script(&script)?;}
        unsafe{MsgWaitForMultipleObjectsEx(0,std::ptr::null(),12,QS_ALLINPUT,MWMO_INPUTAVAILABLE);}
    }
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn carrier_cannot_navigate_to_arbitrary_origins(){
        for address in ["https://example.org/a","wss://example.org/socket","https://example.org:443/"]{
            assert!(allowed_resource("example.org",address));
        }
        for address in ["http://example.org/","https://example.org.x/","https://example.org:8080/",
            "data:text/html,foo","https://example.org@localhost/","https://x@example.org/","file:///C:/"]{
            assert!(!allowed_resource("example.org",address));
        }
    }
}

#[cfg(test)]
mod webview_test{
    use super::*;
    use rayugram_connection::{Preferences,Proxy,Kind};
    use std::{sync::Arc,time::Duration};
    use windows::Win32::UI::Shell::SHCreateMemStream;
    struct Local(tokio::sync::mpsc::UnboundedSender<bool>);
    impl WebHost for Local{
        fn launch(&self,page:WebPage)->io::Result<()>{
            let tx=self.0.clone();
            std::thread::Builder::new().name("isolated-proxy-test".into()).spawn(move||{
                let r=run(page,|view|{
                    let env=view.environment();
                    let mut token=0;
                    unsafe{
                        view.webview().add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move|_,args|{
                            if let Some(args)=args{
                                let mut raw=PWSTR::null();
                                args.Request()?.Uri(&mut raw)?;
                                if allowed_resource("carrier.invalid",&take_pwstr(raw)){
                                    let stream=SHCreateMemStream(Some(SITE));
                                    let response=env.CreateWebResourceResponse(stream.as_ref(),200,w!("OK"),w!("Content-Type: text/html; charset=utf-8"))?;
                                    args.SetResponse(&response)?;
                                }
                            }
                            Ok(())
                        })),&mut token)?;
                    }
                    Ok(())
                });
                let _=tx.send(r.is_ok());
            })?;
            Ok(())
        }
    }

    // WebView2 intercepts the reserved .invalid URL in memory. No Telegram
    // account, proxy service, or network access is needed for this test.
    const SITE:&[u8]=br#"<html><script>
    const wp=window.TelegramWebProxy;
    wp.onmessage=({data})=>{
        if(new Uint8Array(data)[0]===16){
            wp.postMessage(Uint8Array.of(17,0,0,0,0,0,0,0).buffer);
        }
    };
    (async()=>{
        if(typeof window.WebAssembly!=='undefined' || typeof window.WebTransport!=='undefined'|| typeof window.RTCPeerConnection!=='undefined')return;
        const blocked=await fetch("https://blocked.invalid/test",{mode:"no-cors"}).then(v=>!v.ok).catch(()=>true);
        if(!blocked)return;
        wp.postMessage(JSON.stringify({t:'tproxy-android-init',v:1,nonce:location.hash.slice(9)}));
    })()
    </script></html>"#;

    #[tokio::test]
    #[ignore="Windows desktop with the WebView2 runtime"]
    async fn isolated_webview_handshake_and_shutdown(){
        let p=Proxy::new(Kind::Web,"carrier.invalid/test",0,"",&"ab".repeat(16)).unwrap();
        let mut config=Preferences::default();
        config.add(p);
        config.select(0);
        let (tx,mut rx)=tokio::sync::mpsc::unbounded_channel();
        let route=config.route(Some(Arc::new(Local(tx)))).unwrap().unwrap();
        let opened=tokio::time::timeout(Duration::from_secs(19),
            route.open(2,"192.0.2.2:443".parse().unwrap(),"[::1]:443".parse().unwrap())).await;
        drop(route);
        let closed=tokio::time::timeout(Duration::from_secs(4),rx.recv()).await;
        assert_eq!(closed,Ok(Some(true)));
        drop(opened.expect("WEB page didn't initialize").expect("invalid bridge"));
    }
}
