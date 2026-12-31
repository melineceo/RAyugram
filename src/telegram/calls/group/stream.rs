use super::*;

impl Active {
    async fn stream_rpc<R:tl::RemoteCall>(&self,request:&R)->Result<R::Return>{
        match self.group.stream_dc {
            Some(dc) => Ok(tokio::time::timeout(Duration::from_secs(3),self.net.client.invoke_in_dc(dc,request)).await??),
            None => self.net.rpc(request).await,
        }
    }

    async fn broadcast_time(&self)->Result<()> {
        let response=self.stream_rpc(&f::phone::GetGroupCallStreamChannels{call:self.group.input()?}).await;
        let time=response.ok().and_then(|e::phone::GroupCallStreamChannels::Channels(v)|v.channels.into_iter().next())
            .map_or(0,|e::GroupCallStreamChannel::Channel(c)|c.last_timestamp_ms);
        self.media.engine.send_broadcast_timestamp(self.view.peer_id,time).await?;
        Ok(())
    }

    async fn part(&self,p:ntg::SegmentPartRequest)->Result<()> {
        use ntg::{MediaSegmentPartStatus as Status,MediaSegmentQuality as Quality};
        let video_channel=(p.channel_id>0).then_some(p.channel_id);
        let video_quality=video_channel.map(|_|match p.quality {Quality::Full=>2,Quality::Medium=>1,_=>0});
        let location=t::InputGroupCallStream{call:self.group.input()?,time_ms:p.timestamp,scale:0,video_channel,video_quality}.into();
        let response=self.stream_rpc(&f::upload::GetFile{location,offset:0,limit:p.limit,precise:false,cdn_supported:false}).await;
        let (status,bytes)=match response {
            Ok(e::upload::File::File(data)) if !data.bytes.is_empty()=>(Status::Success,Some(data.bytes)),
            Err(e) if !e.to_string().contains("FLOOD_WAIT")=>(Status::ResyncNeeded,None),
            _=>(Status::NotReady,None),
        };
        self.media.engine.send_broadcast_part(self.view.peer_id,p.segment_id,p.part_id,status,p.quality_update,bytes.as_deref()).await?;
        Ok(())
    }

    pub(in crate::telegram::calls) async fn group_signal(&mut self,signal:Signal)->Result<()>{
        match signal {
            Signal::Time=>self.broadcast_time().await?,
            Signal::Part(request)=>self.part(request).await?,
            Signal::Participants(sources) if self.view.kind == Kind::Conference=>{
                if self.resolve_sources(sources).await.is_err(){self.group.next_refresh=Some(Instant::now()+Duration::from_secs(1));}
            }
            Signal::Connection(info) if info.kind==ntg::ConnectionKind::Presentation && self.view.sharing &&
                matches!(info.state,ntg::ConnectionState::Failed|ntg::ConnectionState::Closed|ntg::ConnectionState::Timeout)=>{
                self.capture(self.view.muted,self.view.camera,None).await?;
                self.net.emit(Event::Error("Демонстрация экрана завершена".to_owned()));
            }
            Signal::Block(block) if self.view.kind==Kind::Conference=>{
                let result=self.net.rpc(&f::phone::SendConferenceCallBroadcast{call:self.group.input()?,block}).await?;
                for item in updates(result){self.group_update(item).await?;}
            }
            Signal::Subchain(request) if self.view.kind==Kind::Conference=>{
                let result=self.net.rpc(&f::phone::GetGroupCallChainBlocks{call:self.group.input()?,sub_chain_id:request.subchain,
                    offset:request.height,limit:request.limit}).await;
                if let Ok(data)=result{
                    for update in updates(data){
                        if let e::Update::GroupCallChainBlocks(c)=update && self.group.matches(&c.call){
                            self.media.engine.apply_blocks(self.view.peer_id,c.sub_chain_id,c.next_offset,&c.blocks,true).await?;
                        }
                    }
                }
                self.media.engine.finish_subchain_request(self.view.peer_id,request.subchain).await?;
            }
            _=>(),
        }
        Ok(())
    }
}
