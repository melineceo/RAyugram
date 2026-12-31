//! chat_helpers/emoji_suggestions_widget.cpp and chat_helpers.style.
use super::*;
use crate::ui::{power,theme::color};
use egui::{Pos2,Vec2,Color32,vec2,pos2};
use std::f32::consts::PI;

const CELL:f32=40.;
const PAD:f32=8.;
const DELAY:f64=0.300;
const DURATION:f64=0.120;

#[derive(Default)]
struct Motion{start:f64,from:f32,to:f32}
impl Motion{
    fn value(&self,now:f64)->f32{
        let progress=((now-self.start)/DURATION).clamp(0.,1.) as f32;
        egui::lerp(self.from..=self.to,(1.-(PI*progress).cos())*0.5)
    }
    fn set(&mut self,target:f32,now:f64,animate:bool){
        self.from=if animate{self.value(now)}else{target};
        self.to=target;
        self.start=now;
    }
}
struct Press{index:usize,at:Pos2,scroll:f32,drag:bool}
pub(super) struct Strip{
    pub at:Snapshot,
    query:Query,
    anchor:Rect,
    bounds:Rect,
    pub deadline:f64,
    generation:Option<u64>,
    rows:Vec<Choice>,
    revision:u64,
    select_first:bool,
    selected:Option<usize>,
    hover:bool,
    press:Option<Press>,
    offset:Motion,
    over:Motion,
}
impl Strip{
    pub fn new(field:&Observed,query:Query,shown:bool,now:f64)->Self{
        let delay=if !shown&&matches!(query.token,Token::Exact(_)){DELAY}else{0.};
        let select_first=matches!(query.token,Token::Colon(_));
        Self{at:field.at,query,anchor:field.anchor,bounds:Rect::NOTHING,deadline:now+delay,
            generation:None,rows:vec![],revision:0,select_first,selected:None,hover:false,press:None,
            offset:Motion::default(),over:Motion{start:now,from:-1.,to:-1.}}
    }
    pub fn visible(&self)->bool{ !self.rows.is_empty() }
    pub fn emoji_query(&self)->bool{matches!(self.query.token,Token::Emoji(..))}
    pub fn held(&self)->bool{self.press.is_some()}
    pub fn anchor(&self)->(Snapshot,usize){(self.at,self.query.anchor)}
    pub fn update_anchor(&mut self,field:&Observed){self.anchor=field.anchor;}
    pub fn populate(&mut self,ui:&Ui,panel:&mut EmojiPanelState,custom:bool,unrestricted:bool,online:bool){
        let revision=if custom {panel.media.page_revision}else{0};
        if self.generation!=Some(panel.dictionary_generation)||revision!=self.revision{
            self.rows=choices(panel,&self.query,&recent::plain(ui),custom,unrestricted);
            self.generation=Some(panel.dictionary_generation);
            self.revision=revision;
            if self.select_first && self.visible(){
                self.set_selected(Some(0),0.,false);
                self.select_first=false;
            }else if self.selected.is_some_and(|i|i>=self.rows.len()){self.set_selected(None,0.,false);}
        }
        if online && custom && (self.visible() || matches!(self.query.token,Token::Emoji(..))){
            panel.media.request_search_sets(panel.packs.iter().map(shelf));
        }
    }
    fn width(&self)->f32{
        if self.rows.len()>7 {240.}else{CELL*self.rows.len() as f32}
    }
    fn max_scroll(&self)->f32{
        let w=self.width().min((self.bounds.width()-PAD*2.).max(CELL));
        (CELL*self.rows.len() as f32-w).max(0.)
    }
    fn set_selected(&mut self,index:Option<usize>,now:f64,keyboard:bool){
        self.selected=index;
        self.over.set(index.map_or(-1.,|i|i as f32),now,keyboard);
        if keyboard && self.max_scroll()>0.{
            let limit=self.rows.len().saturating_sub(3).max(1);
            let step=index.unwrap_or(0).saturating_sub(1).min(limit);
            self.offset.set((self.max_scroll()*step as f32/limit as f32).floor(),now,true);
        }
    }
    fn navigate(&mut self,next:bool,now:f64)->bool{
        if !self.visible(){return false;}
        let i=if next{
            Some(self.selected.map_or(0,|i|(i+1)%self.rows.len()))
        }else if let Some(i)=self.selected{i.checked_sub(1)}else{return false;};
        self.hover=false;
        self.set_selected(i,now,true);
        true
    }
    fn hit(&self,mouse:Pos2,now:f64)->Option<usize>{
        let inner=self.bounds.shrink(PAD);
        let i=((mouse.x-inner.left()+self.offset.value(now))/CELL).floor() as usize;
        (inner.contains(mouse)&&i<self.rows.len()).then_some(i)
    }
    fn choose(&self,i:usize)->Option<Pending>{
        self.rows.get(i)?.clone().into_change(&self.query,self.at)
    }
    pub fn events(&mut self,ui:&Ui,edit:&mut Option<Pending>)->bool{
        if !self.visible(){return false;}
        let now=ui.input(|i|i.time);
        let mut close=false;
        ui.input_mut(|i|{
            i.events.retain(|event|{
                if !close && let egui::Event::Key{key,pressed:true,..}=event{
                    match key{
                        Key::Escape=>close=true,
                        Key::Enter|Key::Tab if *key==Key::Tab||self.selected.is_some()=>{
                            *edit=self.choose(self.selected.unwrap_or(0));close=true;
                        }
                        Key::ArrowRight|Key::ArrowDown=>return !self.navigate(true,now),
                        Key::ArrowUp|Key::ArrowLeft=>return !self.navigate(false,now),
                        _=>return true,
                    }
                    return false;
                }
                true
            });
        });
        if close{return true;}
        let Some(mouse)=ui.input(|i|i.pointer.interact_pos())else{
            self.press=None;
            if self.hover{self.set_selected(None,now,false);self.hover=false;}
            return false;
        };
        let inside=self.bounds.contains(mouse);
        let (moved,down,up)=ui.input(|i|(i.pointer.delta()!=Vec2::ZERO,i.pointer.any_pressed(),i.pointer.any_released()));
        let mut scroll=0.;
        if inside && self.max_scroll()>0.{
            ui.input_mut(|i|{
                for event in &i.events{
                    if let egui::Event::MouseWheel{delta,unit,..}=event{
                        let n=if delta.x!=0.{delta.x}else{delta.y};
                        scroll+=n*match unit{egui::MouseWheelUnit::Point=>1.,egui::MouseWheelUnit::Line=>120.,egui::MouseWheelUnit::Page=>self.width()};
                    }
                }
                i.smooth_scroll_delta=Vec2::ZERO;
            });
            if scroll!=0.{
                self.offset.set((self.offset.value(now)-scroll).clamp(0.,self.max_scroll()),now,false);
            }
        }
        let current=self.hit(mouse,now);
        if down{
            self.press=current.map(|index|Press{at:mouse,index,scroll:self.offset.value(now),drag:false});
        }
        let max=self.max_scroll();
        if let Some(p)=self.press.as_mut(){
            let diff=p.at-mouse;
            if max>0. && diff.x.abs()+diff.y.abs()>=10.{p.drag=true;}
            if p.drag{self.offset.set((p.scroll+diff.x).clamp(0.,max),now,false);}
        }else if moved||scroll!=0.{
            if inside||self.hover{self.set_selected(current,now,false);self.hover=inside;}
        }
        if up && let Some(pressed)=self.press.take() && !pressed.drag && current==Some(pressed.index){
            *edit=self.choose(pressed.index);
            return true;
        }
        false
    }
    fn geometry(&self,clip:Rect)->Rect{
        let size=vec2((self.width()+2.*PAD).min(clip.width()),CELL+PAD*2.);
        // InnerDropdown's 10px outer shadow belongs to the window. The 8px
        // scroll margin belongs to the cells, not to the cursor anchor.
        let x=(self.anchor.left()-CELL*0.5).clamp(clip.left(),(clip.right()-size.x).max(clip.left()));
        let y=self.anchor.top()-10.-size.y;
        let y=if y>=clip.top(){y}else{self.anchor.bottom()+10.};
        Rect::from_min_size(pos2(x,y.min(clip.bottom()-size.y).max(clip.top())),size)
    }
    pub fn paint(&mut self,root:&mut Ui,library:&mut super::super::Library){
        let ctx=root.ctx();
        // egui normally gives Tab/Escape to the focus manager at begin_pass.
        // Keep them with the edit while the suggestions dropdown is visible.
        ctx.memory_mut(|m|m.set_focus_lock_filter(self.at.field,egui::EventFilter{
            tab:true,escape:true,horizontal_arrows:true,vertical_arrows:true,
        }));
        self.bounds=self.geometry(ctx.content_rect());
        let now=root.input(|i|i.time);
        let prefs=power::effective(ctx);
        let read=|v:&Motion|{
            if !prefs.interface{return v.to;}
            if now<v.start+DURATION && v.from!=v.to{ctx.request_repaint();}
            v.value(now)
        };
        let offset=read(&self.offset);
        let selected=self.press.as_ref().map_or_else(||read(&self.over),|p|p.index as f32);
        let id=self.at.field.with("emoji-suggestions");
        ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground,id));
        egui::Area::new(id).fixed_pos(self.bounds.min).order(egui::Order::Foreground)
            .movable(false).constrain(false).sense(egui::Sense::click_and_drag()).show(ctx,|ui|{
            ui.set_min_size(self.bounds.size());
            let frame=crate::ui::chats::popup_frame().fill(color("menuBg")).inner_margin(0).corner_radius(8.);
            ui.painter().add(frame.paint(self.bounds));
            let cells=self.bounds.shrink(PAD);
            ui.set_clip_rect(self.bounds);
            if selected> -1.{
                let at=cells.min+vec2(selected*CELL-offset,0.);
                ui.painter().rect_filled(Rect::from_min_size(at,Vec2::splat(CELL)),6.,color("windowBgOver"));
            }
            let first=((offset-PAD)/CELL).floor().max(0.) as usize;
            let last=(((offset+cells.width()+PAD)/CELL).ceil() as usize).min(self.rows.len());
            for i in first..last{
                let center=cells.left_center()+vec2((i as f32+0.5)*CELL-offset,0.);
                let icon=Rect::from_center_size(center,Vec2::splat(super::super::EMOJI_SIZE_LARGE));
                match &self.rows[i]{
                    Choice::Plain(i)=>{emoji::paint_emoji(ui.painter(),*i,icon,Color32::WHITE);},
                    Choice::Custom(item)=>{
                        library.mark_inline_grid_visible();
                        library.paint_preview(ui,item,icon,prefs.emoji_panel,color("windowFg"));
                    },
                };
            }
            if self.max_scroll()>0.{crate::ui::subtabs::fade(ui,self.bounds,offset,self.max_scroll(),color("boxBg"));}
            if ui.rect_contains_pointer(self.bounds){ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
        });
    }
}
#[cfg(test)]
mod tests {
    use crate::telegram::emoji_keywords::Words;
    use super::*;
    use egui::{Event,Modifiers,PointerButton};
    struct Harness{
        ctx:egui::Context,
        app:RAyugramApp,
        draft:String,
        time:f64,
        field:Id,
    }
    fn key_event(key:Key)->Event{
        Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:Modifiers::NONE}
    }
    impl Harness{
        fn new()->Self{
            let ctx=egui::Context::default();
            let mut app=RAyugramApp::isolated(&ctx);
            app.account.id=47;
            app.emoji_panel.set_catalog(Words::from([("кот".into(),vec!["😺".into(),"🐱".into()])]),vec![],vec![]);
            let field=Id::unique("test-typing");
            let mut h=Self{app,ctx,draft:String::new(),time:1.,field};
            h.ctx.memory_mut(|m|m.request_focus(field));
            h.frame(vec![]);
            h
        }
        fn frame(&mut self,events:Vec<Event>)->bool{
            self.time+=0.02;
            let mut passed=false;
            let mut output=self.ctx.run_ui(egui::RawInput{events,time:Some(self.time),
                screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(700.,400.))),..Default::default()},|ui|{
                begin(ui,&mut self.app);
                passed|=ui.input(|i|i.key_pressed(Key::Enter));
                let mut input=ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(150.,190.),vec2(280.,38.))));
                let edit=egui::TextEdit::singleline(&mut self.draft).id(self.field).show(&mut input);
                observe(ui,&edit,&mut self.draft,128,None);
                finish(ui,&mut self.app);
            });
            output.textures_delta.clear();
            passed
        }
        fn type_in(&mut self,s:&str){
            for c in s.chars(){ self.frame(vec![Event::Text(c.to_string())]); }
        }
        fn strip(&self)->&Strip{self.app.emoji_panel.input.strip.as_ref().expect("suggestions")}
    }

    #[test]fn cold_start_matches_even_if_the_first_word_precedes_the_dictionary(){
        let mut h=Harness::new();
        h.app.emoji_panel.set_catalog(Words::default(),vec![],vec![]);
        h.type_in("Привет");
        h.time+=0.35;
        h.frame(vec![]);
        assert!(!h.strip().visible());
        let dict=Words::from([("привет".to_string(),vec!["🙋","👋","🤚","🖐","✋","🙋‍♀️","🙋‍♂️","🫡"]
            .into_iter().map(str::to_owned).collect())]);
        let mut other=super::super::super::WindowState::default();
        other.exchange(&mut h.app.emoji_panel);
        h.app.emoji_panel.set_catalog(dict,vec![],vec![]);
        other.exchange(&mut h.app.emoji_panel);
        h.frame(vec![]);
        assert_eq!(h.strip().bounds.size(),vec2(256.,56.));
        assert_eq!(h.strip().selected,None);
        h.type_in("!");
        assert!(h.app.emoji_panel.input.strip.is_none());
    }
    #[test]fn choose_without_submitting_and_restore_token(){
        let mut h=Harness::new();
        h.type_in("Поле :кот");
        assert_eq!(h.strip().rows.len(),2);
        assert_eq!(h.strip().bounds.size(),vec2(96.,56.));
        assert_eq!(h.strip().selected,Some(0));
        h.frame(vec![key_event(Key::ArrowRight)]);
        assert_eq!(h.strip().selected,Some(1));
        assert!(!h.frame(vec![key_event(Key::Enter)]));
        assert_eq!(h.draft,"Поле 🐱");
        assert!(h.app.emoji_panel.input.strip.is_none());
        h.frame(vec![key_event(Key::Backspace)]);
        assert_eq!(h.draft,"Поле :кот");
        h.frame(vec![key_event(Key::Escape)]);
        assert!(h.app.emoji_panel.input.strip.is_none());
        assert_eq!(h.draft,"Поле :кот");
        assert!(h.frame(vec![key_event(Key::Enter)]));
    }
    #[test]fn exact_word_delayed_no_automatic_enter_selection_tab_chooses_first(){
        let mut h=Harness::new();
        h.type_in("кот");
        assert!(!h.strip().visible());
        h.time+=0.35;
        h.frame(vec![]);
        assert_eq!(h.strip().selected,None);
        assert_eq!(h.strip().rows.len(),2);
        h.frame(vec![key_event(Key::Tab)]);
        assert_eq!(h.draft,"😺");
        let mut h=Harness::new();
        h.type_in("кот");
        h.time+=0.35;
        h.frame(vec![]);
        assert!(h.frame(vec![key_event(Key::Enter)]));
    }
    #[test]fn primary_and_context_click_both_choose_once(){
        for button in [PointerButton::Primary,PointerButton::Secondary]{
            let mut h=Harness::new();
            h.type_in("Testa :кот");
            h.frame(vec![]);
            let p=h.strip().bounds.left_center()+vec2(68.,0.);
            let mouse=|pressed|Event::PointerButton{pos:p,button,pressed,modifiers:Modifiers::NONE};
            h.frame(vec![Event::PointerMoved(p),mouse(true)]);
            h.frame(vec![mouse(false)]);
            h.frame(vec![]);
            assert_eq!(h.draft,"Testa 🐱","{button:?}");
        }
    }
    #[test]fn replace_and_suggest_are_independent(){
        let mut h=Harness::new();
        h.app.appearance.emoji_input.suggest=false;
        h.type_in("Test --");
        assert_eq!(h.draft,"Test —");
        h.frame(vec![key_event(Key::Backspace)]);
        assert_eq!(h.draft,"Test --");
        h.type_in(" :кот");
        assert!(h.app.emoji_panel.input.strip.is_none());
        h.app.appearance.emoji_input.replace=false;
        h.frame(vec![Event::Paste(" :shrug:".into())]);
        h.type_in("<3");
        assert!(h.draft.ends_with(" :shrug:<3"));
    }
}
