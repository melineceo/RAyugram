//! Separate the read-only picker from the two distinct Telegram mutations.
//! A selected contact is not consent to add that person to the group.
use super::*;
use crate::telegram::{directory, group_admin, peer_info};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationKind {
    Members, Link, Conference,
}

impl View {
    // Calls::Group::Members::setupAddMember and Panel::addMembers.
    pub fn invitation_kind(&self, owner:i64)->Option<InvitationKind> {
        if self.direct() || self.stage.finished() {return None;}
        if self.kind==Kind::Conference {Some(InvitationKind::Conference)}
        else if !self.broadcast() && self.room.can_send && self.room.join_as==owner {Some(InvitationKind::Members)}
        else if self.room.public {Some(InvitationKind::Link)}
        else {None}
    }
}

#[derive(Clone,Debug)]
pub struct Invitee {
    pub peer:Peer,
    pub video:bool,
}

#[derive(Clone,Debug,Default)]
pub struct InvitePage{
    pub members:Vec<Peer>,
    pub contacts:Vec<Peer>,
    pub next:Option<i32>,
}

fn eligible(p:&Peer)->bool{
    matches!(p, Peer::User(u) if !u.is_bot() && !u.is_self() && !u.deleted()
        && u.id().bot_api_dialog_id().is_some_and(|id|id>0 && id%1000!=0))
}

async fn lookup(client:&Client,group:Option<PeerRef>,query:String,offset:i32)->Result<InvitePage>{
    let members=async {
        let Some(chat)=group else{return Ok((Vec::new(),None))};
        let peer_info::Page::Members(page,next)=peer_info::members(client,chat,query.clone(),offset).await?
            else{bail!("Список участников недоступен")};
        Ok((page.into_iter().filter_map(|m|m.participant.peer).filter(eligible).collect(),next))
    };
    let contacts=async{
        if offset!=0{return Ok(Vec::new());}
        let mut peers=if query.is_empty(){
            let mut people=directory::execute(client,directory::Action::Contacts).await?.peers;
            people.sort_by_cached_key(|p|crate::text::names::sort_key(&peer_name(p)));
            people
        }else if query.chars().count()>=5{
            group_admin::search_invitees(client,&query).await?
        }else{Vec::new()};
        peers.retain(eligible);
        Ok(peers)
    };
    let ((members,next),contacts)=tokio::try_join!(members,contacts)?;
    Ok(InvitePage{members,contacts,next})
}

// Validate against the current call, even if membership or permissions changed
// while the confirmation dialog was open.
fn checked_additions(group:bool,selected:&[i64],confirmed:&[i64])->Result<HashSet<i64>>{
    let users:HashSet<_>=selected.iter().copied().collect();
    ensure!(!users.is_empty() && users.len()==selected.len(),"Выберите участников");
    ensure!(group || confirmed.is_empty(),"Действие недоступно");
    let add:HashSet<_>=confirmed.iter().copied().collect();
    ensure!(add.len()==confirmed.len() && add.is_subset(&users),"Состав участников изменился");
    Ok(add)
}

impl Active{
    pub(super) fn find_invitees(&mut self,request:Uuid,query:String,offset:i32){
        let target=match self.view.invitation_kind(self.net.owner){
            Some(InvitationKind::Members)=>self.group.parent,
            Some(InvitationKind::Conference)=>None,
            _=>return,
        };
        // Searches can be superseded and must never block hangup or mute.
        self.group.cancel_invite_search();
        let net=self.net.clone();
        let token=self.view.token();
        self.group.invite_search=Some(tokio::spawn(async move{
            let result=match tokio::time::timeout(Duration::from_secs(12),lookup(&net.client,target,query,offset)).await{
                Ok(page)=>page.map_err(|e|e.to_string()),
                Err(_)=>Err("Истекло время ожидания ответа Telegram".to_owned()),
            };
            net.emit(Event::Invitees{token,request,result});
        }).abort_handle());
    }

    pub(super) async fn invite_users(&mut self,users:Vec<Invitee>,add:Vec<i64>)->Result<()>{
        let call=self.group.input()?;
        let ordinary=match self.view.invitation_kind(self.net.owner){
            Some(InvitationKind::Members)=>true,
            Some(InvitationKind::Conference)=>false,
            _=>bail!("Недостаточно прав"),
        };
        let mut refs=Vec::new();
        let mut ids=Vec::new();
        for invitation in &users {
            let peer=&invitation.peer;
            let id=peer.id().bot_api_dialog_id().context("Пользователь недоступен")?;
            ensure!(eligible(peer) && id!=self.net.owner,"Нельзя пригласить этого пользователя");
            ensure!(!self.group.members.contains_key(&id),"Пользователь уже в звонке");
            let user=peer.to_ref().await.map_err(anyhow::Error::msg)?.context("Пользователь недоступен")?;
            ids.push(id);
            refs.push(user);
        }
        let added=checked_additions(ordinary,&ids,&add)?;
        if !added.is_empty(){
            let group=self.group.parent.context("Группа недоступна")?;
            let extra=refs.iter().copied().zip(&ids).filter_map(|(user,id)|added.contains(id).then_some(user)).collect::<Vec<_>>();
            let (_,missing)=group_admin::add_people(&self.net.client,group,&extra,true).await?;
            ensure!(missing.is_empty(),"Не удалось добавить всех выбранных участников в группу");
        }
        if ordinary{
            let updates=self.net.rpc(&f::phone::InviteToGroupCall{
                call,users:refs.into_iter().map(Into::into).collect()
            }).await?;
            for update in super::updates(updates){self.group_update(update).await?;}
        }else{
            for (user,choice) in refs.into_iter().zip(&users){
                self.net.rpc(&f::phone::InviteConferenceCallParticipant{
                    call:call.clone(),user_id:user.into(),video:choice.video,
                }).await?;
            }
        }
        self.net.emit(Event::Invited{token:self.view.token(),names:users.iter().map(|choice| match &choice.peer {
            Peer::User(user) if user.first_name().is_some() => user.first_name().unwrap_or_default().to_owned(),
            peer => peer_name(peer),
        }).collect()});
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn no_implicit_membership_change_or_cross_room_add(){
        assert!(checked_additions(true,&[1,2],&[]).unwrap().is_empty());
        assert_eq!(checked_additions(true,&[1,2],&[2]).unwrap(),HashSet::from([2]));
        assert!(checked_additions(true,&[1,2],&[3]).is_err());
        assert!(checked_additions(false,&[1,2],&[2]).is_err());
        assert!(checked_additions(true,&[1,2,2],&[1]).is_err());
        assert!(checked_additions(true,&[1,2],&[2,2]).is_err());
    }

    #[test]
    fn identity_and_public_channel_control_invite_access(){
        let mut v=View::preview(-12,"Testa".to_owned());
        v.kind=Kind::Group{broadcast:false};
        v.room.can_send=true;
        v.room.join_as=2;
        assert_eq!(v.invitation_kind(2),Some(InvitationKind::Members));
        assert_eq!(v.invitation_kind(1),None);
        v.room.can_send=false;
        assert_eq!(v.invitation_kind(2),None);
        v.room.public=true;
        assert_eq!(v.invitation_kind(2),Some(InvitationKind::Link));
        v.kind=Kind::Group{broadcast:true};
        v.room.can_send=true;
        assert_eq!(v.invitation_kind(2),Some(InvitationKind::Link));
        v.room.public=false;
        v.room.manager=true;
        assert_eq!(v.invitation_kind(2),None);
        v.kind=Kind::Conference;
        assert_eq!(v.invitation_kind(2),Some(InvitationKind::Conference));
        v.stage=Stage::Ended;
        assert_eq!(v.invitation_kind(2),None);
    }
}
