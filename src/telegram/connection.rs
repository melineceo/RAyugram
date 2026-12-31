//! Share the main DC's transport state without handing the UI a session
//! (or the authorization keys carried by a DcOption).
pub(super) mod recovery;
use grammers_session::{Session,SessionData,types::DcOption};
use std::{net::{SocketAddrV4,SocketAddrV6},sync::{Arc,atomic::{AtomicUsize,Ordering}}};

#[derive(Clone,Copy,Debug)]
pub(crate) struct Endpoint{
    pub id:i32,
    pub ipv4:SocketAddrV4,
    pub ipv6:SocketAddrV6,
}
impl From<&DcOption> for Endpoint{
    fn from(dc:&DcOption)->Self{Self{id:dc.id,ipv4:dc.ipv4,ipv6:dc.ipv6}}
}
impl Default for Endpoint{
    fn default()->Self{
        let data=SessionData::default();
        Self::from(&data.dc_options[&data.home_dc])
    }
}
#[derive(Clone,Debug,Default)]
pub(crate) struct Monitor{
    pub endpoint:Endpoint,
    senders:Arc<AtomicUsize>,
}
impl Monitor{
    pub(super) fn for_session(session:&impl Session)->Self{
        let endpoint=session.home_dc_id().ok().and_then(|id|session.dc_option(id).ok().flatten()).as_ref().map(Endpoint::from).unwrap_or_default();
        Self{endpoint,..Default::default()}
    }
    pub(super) fn observer(&self,ctx:eframe::egui::Context)->Arc<dyn Fn(bool)+Send+Sync>{
        let count=self.senders.clone();
        Arc::new(move |online|{
            let changed=if online{count.fetch_add(1,Ordering::AcqRel)==0}else{count.fetch_sub(1,Ordering::AcqRel)==1};
            if changed{ctx.request_repaint();}
        })
    }
    pub fn connected(&self)->bool{self.senders.load(Ordering::Acquire)!=0}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn connection_guard_handles_overlapping_senders_and_old_sessions(){
        let first=Monitor::default();
        let second=Monitor::default();
        let old=first.observer(Default::default());
        let current=second.observer(Default::default());
        old(true); current(true);current(true);
        old(false);current(false);
        assert!(!first.connected());
        assert!(second.connected());
        current(false);
        assert!(!second.connected());
    }
}
