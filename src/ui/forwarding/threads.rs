//! Topic, channel inbox and community recipients. Use a distinct request
//! token so opening/closing the box never changes the active chat.
use super::*;
use crate::telegram::{self,forum,saved};
use crate::ui::channel_settings::modal_footer_button;
use std::time::Duration;

enum Entry{Topic(forum::Topic),Direct(saved::Source),Community(Chat)}
pub(super) enum Choice{Stay,Cancel,Open(Chat,Option<i32>,Option<saved::Source>)}
pub(super) struct BoxState{
    pub(super) chat:Chat,
    pub(super) token:Option<u64>,
    rows:Vec<Entry>,
    forum_next:Option<forum::Cursor>,
    direct_next:Option<saved::Cursor>,
    focus:bool,
    search:multi_select::Selection,
    query:String,
    pending:Option<Instant>,
    error:Option<String>,
    cursor:Option<usize>,
}
impl BoxState{
    pub(super) fn new(app:&mut App,chat:Chat)->Self{
        let mut state=Self{chat,token:None,rows:vec![],forum_next:None,direct_next:None,focus:true,
            search:Default::default(),query:String::new(),pending:None,error:None,cursor:None};
        state.load(app);
        state
    }
    fn load(&mut self,app:&mut App){
        if self.token.is_some(){return;}
        let chat=self.chat.id;
        let token=app.next_request_id();
        self.token=Some(token);
        self.error=None;
        if self.chat.direct_messages{
            app.send(Command::DirectTopics{chat,token,cursor:self.direct_next.clone()});
        }else{
            let request=if self.chat.community{forum::Request::Community}
                else{forum::Request::List{query:self.query.trim().to_owned(),cursor:self.forum_next}};
            app.send(Command::Forum{chat,token,request});
        }
    }
    pub(super) fn forum(&mut self,result:Result<forum::Response,String>){
        self.token=None;
        match result{
            Ok(forum::Response::List(page)) if !self.chat.community=>{
                self.forum_next=page.next.filter(|next|self.forum_next!=Some(*next));
                for topic in page.topics{
                    if !topic.hidden&&!self.rows.iter().any(|r|matches!(r,Entry::Topic(t) if t.id==topic.id)){
                        self.rows.push(Entry::Topic(topic));
                    }
                }
            }
            Ok(forum::Response::Community(community)) if self.chat.community=>{
                self.rows=community.peers.into_iter().filter(|p|p.joined).map(|p|{
                    let label=p.peer.name().unwrap_or_default().to_owned();
                    Entry::Community(telegram::discovery_chat(&p.peer,label))
                }).collect();
            }
            Err(e)=>self.error=Some(e),
            _=>()
        }
    }
    pub(super) fn direct(&mut self,result:saved::DirectSources){
        self.token=None;
        match result{
            Ok((rows,next,_))=>{
                self.direct_next=next.filter(|n|Some(n)!=self.direct_next.as_ref());
                for row in rows{
                    if !self.rows.iter().any(|r|matches!(r,Entry::Direct(t) if t.id==row.id)){
                        self.rows.push(Entry::Direct(row));
                    }
                }
            }
            Err(error)=>self.error=Some(error),
        }
    }
    pub(super) fn label(&self,id:i64,topic:Option<i32>,direct:Option<&saved::Source>)->String{
        if let Some(source)=direct{return source.title.clone();}
        self.rows.iter().find_map(|entry|match entry{
            Entry::Topic(t) if Some(t.id)==topic=>Some(t.title.clone()),
            Entry::Community(c) if c.id==id=>Some(c.title.clone()),
            _=>None,
        }).unwrap_or_else(||self.chat.title.clone())
    }
    pub(super) fn show(&mut self,root:&egui::Ui,app:&mut App)->Choice{
        let mut result=Choice::Stay;
        let mut load=false;
        let modal=join::dialog(root,"forward-threads").show(root.ctx(),|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let size=vec2(364.,648.).min(root.max_rect().size()-vec2(20.,20.));
            let (r,_)=ui.allocate_exact_size(size,Sense::hover());
            join::heading(ui,r,tr("lng_forward_choose","Переслать..."));
            let top=Rect::from_min_size(r.min+vec2(0.,48.),vec2(r.width(),44.));
            let reset=!self.query.is_empty()&&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape));
            if reset{self.query.clear();self.focus=true;}
            let (h,_,changed)=self.search.show(ui,app,top,&[],&mut self.query,&mut self.focus);
            let remote_query=!self.chat.direct_messages&&!self.chat.community;
            if reset||changed{
                self.cursor=None;
                if remote_query{
                    self.token=None;
                    self.rows.clear();
                    self.forum_next=None;
                    self.pending=Some(Instant::now()+Duration::from_millis(250));
                }
            }
            if let Some(then)=self.pending{
                if then<=Instant::now(){self.pending=None;load=true;}
                else{ui.ctx().request_repaint_after(then.saturating_duration_since(Instant::now()));}
            }
            let term=self.query.trim().to_lowercase();
            let bar=Rect::from_min_max(r.left_bottom()-vec2(0.,54.),r.max);
            let view=Rect::from_min_max(top.min+vec2(0.,h),bar.right_top());
            let mut inner=ui.new_child(egui::UiBuilder::new().max_rect(view));
            inner.set_clip_rect(view.intersect(ui.clip_rect()));
            let mut scroll=scroll::vertical(&inner,"choose-topic",false).auto_shrink([false,false]);
            if reset||changed{scroll=scroll.vertical_scroll_offset(0.);}
            let area=scroll.show(&mut inner,|ui|{
                ui.add_space(9.);
                let mut count=0;
                let up=ui.input(|i|i.key_pressed(egui::Key::ArrowUp));
                let down=ui.input(|i|i.key_pressed(egui::Key::ArrowDown));
                if up||down{self.cursor=Some(self.cursor.map_or(0,|v|v.saturating_add_signed(if down{1}else{-1})));}
                for entry in &self.rows{
                    let (name,enabled)=match entry{
                        Entry::Topic(t)=>(&t.title,!t.closed||t.mine||app.filter_dialogs.get(&self.chat.id)
                            .and_then(|d|d.channel_menu).is_some_and(|rights|rights.manage_topics)),
                        Entry::Direct(p)=>(&p.title,!p.deleted),
                        Entry::Community(c)=>(&c.title,recipients::acceptable(app,c)&&c.id!=self.chat.id&&!c.community),
                    };
                    if !remote_query&&!term.is_empty()&&!name.to_lowercase().contains(&term){continue;}
                    let active=Some(count)==self.cursor;
                    count+=1;
                    let (line,hit)=ui.allocate_exact_size(vec2(ui.available_width(),44.),if enabled{Sense::click()}else{Sense::hover()});
                    if active&&(up||down){ui.scroll_to_rect(line,None);}
                    if !ui.is_rect_visible(line){continue;}
                    if enabled&&(hit.hovered()||active){
                        ui.painter().rect_filled(line,0.,color("windowBgOver"));
                        if hit.hovered(){ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
                    }
                    let avatar=Rect::from_center_size(line.left_center()+vec2(26.,0.),Vec2::splat(20.));
                    match entry{
                        Entry::Topic(t)=>crate::ui::forum::paint_topic_icon(ui,t,avatar,false,&mut app.emoji_panel.media),
                        Entry::Direct(p)=>crate::ui::direct_topics::paint_avatar(ui,app,p,avatar),
                        Entry::Community(c)=>call_log::avatar(ui,app,avatar.center(),c.id,name,20.),
                    }
                    appearance::paint_left_elided(ui,line,name,semibold(14.),color(if enabled{"windowFg"}else{"windowSubTextFg"}),line.left()+55.,line.right()-16.);
                    if enabled&&(hit.clicked()||active&&ui.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter))){
                        result=match entry{
                            Entry::Topic(t)=>Choice::Open(self.chat.clone(),Some(t.id),None),
                            Entry::Direct(p)=>Choice::Open(self.chat.clone(),None,Some(p.clone())),
                            Entry::Community(c)=>Choice::Open(c.clone(),None,None),
                        };
                    }
                }
                if let Some(pos)=self.cursor{self.cursor=Some(pos.min(count.saturating_sub(1)));}
                if let Some(error)=&self.error{
                    ui.colored_label(color("attentionButtonFg"),error);
                    load=appearance::no_icon_settings_row(ui,"Повторить",None,true).clicked();
                }else if self.token.is_some()||self.pending.is_some(){
                    ui.vertical_centered(|ui|{ui.spinner();});
                }else if self.direct_next.is_some()||self.forum_next.is_some(){
                    load=ui.next_widget_position().y<ui.clip_rect().bottom()+250.;
                }else if count==0{ui.vertical_centered(|ui|{
                    ui.colored_label(color("windowSubTextFg"),tr("lng_topics_not_found","Ничего не найдено"));
                });}
            });
            scroll::overlay(&inner,&area,scroll::Kind::Dialogs);
            if modal_footer_button(ui,bar,r.right()-10.,"Отмена",true).0{result=Choice::Cancel;}
        });
        if modal.should_close(){return Choice::Cancel;}
        if load&&matches!(result,Choice::Stay){self.load(app);}
        result
    }
}
