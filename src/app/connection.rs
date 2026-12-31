//! Proxy checks are independent of login and use no user authentication.
//! Rotation belongs to the multi-account domain, never a single session.
use super::{RAyugramApp,egui};
use crate::telegram::connection::{Endpoint,Monitor};
use rayugram_connection::{Kind,Preferences,Stored};
use std::{sync::mpsc,time::{Duration,Instant}};
use tokio::{sync::oneshot,task::JoinSet};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Status{
    Web,
    Pending,
    Available(Duration),
    Unavailable,
}

pub(crate) struct Checks{
    pub snapshot:Stored,
    pub results:Vec<Status>,
    replies:mpsc::Receiver<(usize,Status)>,
    _cancel:oneshot::Sender<()>,
}
impl Checks{
    pub fn start(ctx:&egui::Context,snapshot:&Stored,dc:Endpoint,rotation:bool)->Self{
        let (tx,rx)=mpsc::channel();
        let (stop,mut done)=oneshot::channel();
        let settings=snapshot.preferences().cloned().unwrap_or_default();
        let mut results=vec![Status::Unavailable;settings.list.len()];
        for (i,p) in settings.list.iter().enumerate(){if p.kind==Kind::Web{results[i]=Status::Web;}}
        let indices:Vec<_>=if rotation{settings.alternatives()}else{
            settings.list.iter().enumerate().filter_map(|(i,p)|(p.kind!=Kind::Web).then_some(i)).collect()
        };
        for &i in &indices{results[i]=Status::Pending;}
        if !indices.is_empty(){
            let ctx=ctx.clone();
            let _=std::thread::Builder::new().name("rayugram-check-proxies".into()).spawn(move||{
                let Ok(runtime)=tokio::runtime::Builder::new_current_thread().enable_all().build()else{
                    drop(tx);ctx.request_repaint();return
                };
                runtime.block_on(async move{
                    let mut pending=indices.into_iter().peekable();
                    let mut jobs=JoinSet::new();
                    let mut next=tokio::time::Instant::now();
                    loop{
                        if jobs.is_empty()&&pending.peek().is_none(){break}
                        tokio::select!{
                            biased;
                            _=&mut done=>break,
                            result=jobs.join_next(),if !jobs.is_empty()=>{
                                if let Some(Ok(outcome))=result{
                                    if tx.send(outcome).is_err(){break}
                                    ctx.request_repaint();
                                }
                            }
                            _=tokio::time::sleep_until(next),if pending.peek().is_some()&&jobs.len()<10=>{
                                let Some(i)=pending.next()else{break};
                                let proxy=settings.list[i].clone();
                                let ipv6=settings.ipv6;
                                jobs.spawn(async move{
                                    let result=proxy.probe(dc.id,dc.ipv4,dc.ipv6,ipv6).await;
                                    (i,result.map(Status::Available).unwrap_or(Status::Unavailable))
                                });
                                if rotation{next=tokio::time::Instant::now()+Duration::from_secs(2);}
                            }
                        }
                    }
                });
            });
        }
        Self{snapshot:snapshot.clone(),results,replies:rx,_cancel:stop}
    }
    pub fn poll(&mut self)->Vec<usize>{
        let mut online=Vec::new();
        loop{
            match self.replies.try_recv(){
                Ok((i,state))=>{
                    self.results[i]=state;
                    if matches!(state,Status::Available(_)){online.push(i)}
                }
                Err(mpsc::TryRecvError::Empty)=>break,
                Err(mpsc::TryRecvError::Disconnected)=>{
                    for state in &mut self.results{if *state==Status::Pending{*state=Status::Unavailable;}}
                    break
                }
            }
        }
        online
    }
}

struct Rotation{
    checks:Checks,
    preferred:Preferences,
    switch_at:Instant,
    next_retry:Instant,
}

fn needs_rotation(settings:&Preferences,online:bool)->bool{
    !online && settings.rotate && settings.can_rotate()
        &&settings.list.iter().enumerate().any(|(i,p)|Some(i)!=settings.selected && p.kind!=Kind::Web)
}
fn choose(preferences:&Preferences,results:&[Status],elapsed:bool)->Option<usize>{
    elapsed.then(||preferences.alternatives().into_iter().find(|&i|matches!(results.get(i),Some(Status::Available(_)))))?
}

#[derive(Default)]
pub(crate) struct Network{
    pub monitor:Monitor,
    rotation:Option<Rotation>,
}

impl Network{
    fn tick(&mut self,ctx:&egui::Context,stored:&Stored,any_online:bool)->Option<Preferences>{
        let Ok(settings)=stored.preferences()else{self.rotation=None;return None};
        if !needs_rotation(settings,any_online){
            self.rotation=None;
            return None
        }
        let now=Instant::now();
        if self.rotation.as_ref().is_none_or(|r|!r.checks.snapshot.same_snapshot(stored)){
            let switch_at=now+Duration::from_secs(u64::from(settings.rotate_after));
            self.rotation=Some(Rotation{
                checks:Checks::start(ctx,stored,self.monitor.endpoint,true),
                preferred:settings.clone(),switch_at,next_retry:now+Duration::from_secs(2),
            });
        }
        let r=self.rotation.as_mut()?;
        for index in r.checks.poll(){r.preferred.promote(index);}
        if let Some(index)=choose(&r.preferred,&r.checks.results,now>=r.switch_at){
            let mut selected=self.rotation.take()?.preferred;
            selected.select(index);
            return Some(selected)
        }
        if !r.checks.results.iter().any(|s|matches!(s,Status::Pending|Status::Available(_)))&&now>=r.next_retry{
            r.checks=Checks::start(ctx,stored,self.monitor.endpoint,true);
            r.next_retry=now+Duration::from_secs(2);
        }
        let delay=if now<r.switch_at{(r.switch_at-now).min(Duration::from_secs(2))}else{Duration::from_secs(2)};
        ctx.request_repaint_after(delay);
        None
    }
}

impl RAyugramApp{
    fn apply_connection(&mut self,stored:Stored){
        let reload=match (self.settings.connection.preferences(),stored.preferences()){
            (Ok(before),Ok(next))=>!before.same_connection(next),
            _=>true,
        };
        self.settings.connection=stored;
        self.network.rotation=None;
        if reload&&self.settings.is_complete()&&(self.worker.is_some()||self.paths.is_some()){
            self.network.monitor=Monitor::default();
            self.retry_connection();
        }
    }

    pub(crate) fn store_connection(&mut self,new:Preferences)->anyhow::Result<()>{
        let stored=Stored::new(new)?;
        let mut next=self.settings.clone();
        next.connection=stored.clone();
        if let Some(paths)=&self.paths{paths.save_settings(&next)?;}
        self.apply_connection(stored);
        Ok(())
    }

    pub(super) fn share_connection(&mut self,stored:&Stored){
        if !stored.same_snapshot(&self.settings.connection){
            self.apply_connection(stored.clone());
        }
    }

    pub(super) fn rotate_connection(&mut self,ctx:&egui::Context,other_online:bool){
        if self.worker.is_none(){return}
        let connected=other_online||self.network.monitor.connected();
        if let Some(settings)=self.network.tick(ctx,&self.settings.connection,connected)
            && let Err(error)=self.store_connection(settings){self.global_error=Some(error.to_string());}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use rayugram_connection::Proxy;
    fn prefs()->Preferences{
        let mut p=Preferences::default();
        for n in 0..3{p.add(Proxy::new(Kind::Socks5,"localhost",1080+n,"","").unwrap());}
        p.add(Proxy::new(Kind::Web,"example.org",0,"",&"ff".repeat(16)).unwrap());
        p.select(1);
        p.rotate=true;
        p
    }

    #[test]
    fn rotation_waits_for_all_accounts_and_skips_the_current_and_web_entries(){
        let mut p=prefs();
        assert!(!needs_rotation(&p,true));
        assert!(needs_rotation(&p,false));
        let mut states=vec![Status::Available(Duration::from_secs(1));4];
        assert_eq!(choose(&p,&states,false),None);
        assert_eq!(choose(&p,&states,true),Some(0));
        p.promote(2);
        assert_eq!(choose(&p,&states,true),Some(2));
        states[2]=Status::Pending;
        states[0]=Status::Unavailable;
        assert_eq!(choose(&p,&states,true),None);
        p.remove(0);
        assert_eq!(p.preferred,vec![1]);
        assert_eq!(p.alternatives(),vec![1]);
        p.remove(1);
        assert!(p.preferred.is_empty());
        assert!(!needs_rotation(&p,false));
    }

    #[test]
    fn only_route_changes_restart_a_session(){
        let current=prefs();
        let mut next=current.clone();
        next.rotate=false;
        next.rotate_after=60;
        next.promote(2);
        next.remove(0);
        assert!(current.same_connection(&next));
        next.ipv6=true;
        assert!(!current.same_connection(&next));
        next.ipv6=false;
        next.select(1);
        assert!(!current.same_connection(&next));
    }
}
