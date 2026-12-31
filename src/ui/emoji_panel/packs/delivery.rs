//! Same destination throughout the picker menu, scheduler and optional confirmation.
use super::*;
use crate::{telegram::{attachments::Target,gif_picker},ui::{forwarding::{Options,schedule},send_confirmation,send_files}};

pub(super) struct Later{
    target:Target, document:Document, when:schedule::When,
}

pub(super) enum Document{
    Saved(Item,bool),
    WithEffect(Item,crate::telegram::effects::Selection),
    Inline(gif_picker::Key),
}
impl Document{
    fn send(self,app:&mut App,state:&mut State,target:Target,options:Options){
        let chat=target.chat;
        if send_files::target(app,chat)!=Some(target){return}
        state.close_view();
        match self{
            Self::Saved(item,gif)=>send_confirmation::send_document(app,chat,item,gif,options,None),
            Self::WithEffect(item,effect)=>send_confirmation::send_document_with_effect(
                app,chat,item,false,options,None,Some(effect)) ,
            Self::Inline(key)=>{
                let draft=send_files::draft(app,chat).to_owned();
                if send_files::inline_gif(app,chat,key,draft,options){
                    app.set_composer_draft(chat,String::new());
                }
            }
        }
    }
    pub(super) fn primary(self,app:&mut App,state:&mut State,target:Target){
        self.send(app,state,target,Options::default())
    }
    pub(super) fn choose(self,app:&mut App,state:&mut State,target:Target,choice:schedule::Choice){
        if send_files::target(app,target.chat)!=Some(target){return}
        if !schedule::choices(app,&[target.chat]).iter().any(|(allowed,_)|*allowed==choice){return}
        match choice.action(){
            schedule::Entry::When=>{
                let mut when=schedule::When::new(app,&[target.chat]);
                // messages.sendInlineBotResult has no schedule_repeat_period.
                when.set_can_repeat(!matches!(&self,Self::Inline(_)));
                state.delivery=Some(Later{target,document:self,when});
            }
            schedule::Entry::Send(options)=>self.send(app,state,target,options),
            schedule::Entry::None=>{}
        }
    }
}

pub(super) fn show(root:&Ui,app:&mut App,state:&mut State){
    let Some(mut later)=state.delivery.take()else{return};
    if send_files::target(app,later.target.chat)!=Some(later.target){return;}
    match later.when.show(root,app){
        schedule::Decision::Stay=>state.delivery=Some(later),
        schedule::Decision::Cancel=>{}
        schedule::Decision::Send(opts)=>later.document.send(app,state,later.target,opts),
    }
}
