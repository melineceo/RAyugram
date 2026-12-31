//! HistoryView::CollectEmojiPacks, AddEmojiPacksAction. This indexes TL
//! documents by their source, never the character used as their fallback.
use super::*;
use crate::text::entities::EntityKind;
use indexmap::IndexMap;
use super::super::EmojiPanelState;

#[derive(Default)]
pub(super) struct Cache{
    by_document:IndexMap<i64,Key>,
    sets:IndexMap<Key,IconPack>,
    failed:HashMap<Key,Instant>,
}
impl Cache{
    pub(super) fn learn(&mut self,items:impl IntoIterator<Item=(i64,Key)>){
        for (id,key) in items{
            self.by_document.insert(id,key);
        }
        while self.by_document.len()>4096{self.by_document.shift_remove_index(0);}
    }
    pub(super) fn store(&mut self,pack:IconPack){
        let key=Key::new(&pack.set);
        self.failed.remove(&key);
        self.sets.shift_remove(&key);
        self.sets.insert(key,pack);
        while self.sets.len()>256{self.sets.shift_remove_index(0);}
    }
    pub(super) fn failed(&mut self,key:Key){
        self.failed.retain(|_,age|age.elapsed()<Duration::from_secs(30));
        self.failed.insert(key,Instant::now());
    }
    pub(super) fn forget(&mut self,key:Key){self.sets.shift_remove(&key);}
    fn present<'a>(&'a self,installed:&'a[IconPack],key:Key)->Option<&'a IconPack>{
        self.sets.get(&key).or_else(||installed.iter().find(|p|p.set.id==key.id))
    }
    fn find(&self,panel:&EmojiPanelState,id:i64)->Option<Key>{
        if let Some(key)=self.by_document.get(&id){return Some(*key);}
        let item=panel.large.document(id)
            .or_else(||panel.custom_recents.iter().find(|i|i.doc.id()==id))
            .or_else(||panel.media.document(id))?;
        match Reference::from_item(item)?{
            Reference::Id(key)=>Some(key),_=>None,
        }
    }
}
#[derive(Clone)]
enum Intent{Get(Vec<i64>),Name(Key),Show(i64,Vec<Key>)}
pub(in crate::ui) fn reaction_source(panel: &EmojiPanelState, doc: i64) -> Option<(Key, &str)> {
    let cache = &panel.manager.used;
    let key = cache.find(panel, doc)?;
    let pack = cache.present(&panel.packs, key)?;
    (!pack.set.title.is_empty()).then_some((key, &pack.set.title))
}

fn id()->Id{Id::unique("message-emoji-pack-actions")}
fn request(ui:&Ui,action:Intent){ui.ctx().data_mut(|d|d.insert_temp(id(),action));}

fn unique_sets(ids:impl Iterator<Item=i64>,lookup:impl Fn(i64)->Option<Key>)->(Vec<Key>,Vec<i64>){
    let mut present=HashSet::new();
    let mut seen=HashSet::new();
    let mut sets=Vec::new();
    let mut missing=Vec::new();
    for value in ids.filter(|&id|id!=0&&seen.insert(id)){
        if let Some(k)=lookup(value){
            if present.insert(k.id){sets.push(k);}
        }else{missing.push(value);}
    }
    (sets,missing)
}
fn label(count:usize,name:Option<&str>)->String{
    match name.filter(|s|!s.is_empty()){
        Some(title)=>tr("lng_context_animated_emoji","В этом сообщении эмодзи из набора **{name}**.").replace("{name}",title),
        None=>crate::telegram::settings_security::labels::counted("lng_context_animated_emoji_many",count,[
            "В этом сообщении эмодзи из **{count} набора**.",
            "В этом сообщении эмодзи из **{count} наборов**.",
            "В этом сообщении эмодзи из **{count} наборов**.",
        ]),
    }
}
pub(in crate::ui) fn message_footer(ui:&mut Ui,app:&App,chat:i64,message:&crate::model::Message,opening:bool){
    let panel=&app.emoji_panel;
    let cache=&panel.manager.used;
    let ids=message.formatted.entities.iter().filter_map(|entity|match entity.kind{
        EntityKind::CustomEmoji{document_id}=>Some(document_id),_=>None,
    });
    let (sets,missing)=unique_sets(ids,|id|cache.find(panel,id));
    if !missing.is_empty()&&opening{request(ui,Intent::Get(missing));}
    if sets.is_empty(){return;}
    let single=sets.len()==1;
    let name=single.then(||cache.present(&panel.packs,sets[0])).flatten().map(|p|p.set.title.as_str());
    if single&&name.is_none()&&!opening{request(ui,Intent::Name(sets[0]));}
    let value=label(sets.len(),name);
    let mut job=egui::text::LayoutJob::default();
    job.wrap.max_width=(ui.available_width()-24.).max(1.);
    for (i,part) in value.split("**").enumerate(){
        job.append(part,0.,egui::TextFormat{
            font_id:if i%2==0{FontId::proportional(11.)}else{semibold(11.)},line_height:Some(15.),
            color:color("windowFg"),..Default::default()
        });
    }
    let data=ui.painter().layout_job(job);
    let separator=row(ui,11.);
    ui.painter().hline(separator.x_range(),separator.center().y,egui::Stroke::new(1.,color("menuSeparatorFg")));
    let area=row(ui,data.size().y+8.);
    let hit=button(ui,area,ui.scope_id().with(("used-sets",message.id)));
    if hit.hovered(){ui.painter().rect_filled(area,0.,color("menuBgOver"));}
    ui.painter().galley(area.min+vec2(12.,4.),data,color("windowFg"));
    if hit.clicked() || hit.secondary_clicked(){
        request(ui,Intent::Show(chat,sets));
        ui.close();
    }
}
pub(in crate::ui) fn tag_footer(ui:&mut Ui,app:&App,chat:i64,doc:i64,opening:bool){
    let panel=&app.emoji_panel;
    let cache=&panel.manager.used;
    let Some(key)=cache.find(panel,doc) else{
        if opening {request(ui,Intent::Get(vec![doc]));}
        return;
    };
    let Some(pack)=cache.present(&panel.packs,key) else{request(ui,Intent::Name(key));return;};
    let line=row(ui,6.);
    ui.painter().rect_filled(line,0.,color("windowBgOver"));
    let value=tr("lng_context_animated_tag","Эмодзи-тег из набора **{name}**.").replace("{name}",&pack.set.title);
    let mut job=egui::text::LayoutJob::default();
    job.wrap.max_width=(ui.available_width()-24.).max(1.);
    for (i,part) in value.split("**").enumerate(){
        job.append(part,0.,egui::TextFormat{
            font_id:if i%2==0{FontId::proportional(11.)}else{semibold(11.)},line_height:Some(15.),
            color:color("windowFg"),..Default::default()
        });
    }
    let galley=ui.painter().layout_job(job);
    let area=row(ui,galley.size().y+12.);
    let hit=button(ui,area,ui.scope_id().with(("tag-set",doc)));
    if hit.hovered(){ui.painter().rect_filled(area,0.,color("menuBgOver"));}
    ui.painter().galley(area.min+vec2(12.,8.),galley,color("windowFg"));
    if hit.clicked()||hit.secondary_clicked(){request(ui,Intent::Show(chat,vec![key]));ui.close();}
}

pub(super) fn run(root:&Ui,app:&mut App,state:&mut State){
    let action=root.ctx().data_mut(|d|{
        let action=d.get_temp::<Intent>(id());
        d.remove::<Intent>(id());
        action
    });
    let mut lookup=vec![];
    let mut opening=false;
    if let Some(action)=action && !state.active(){
        match action{
            Intent::Get(ids)=>if !state.pending.values().any(|p|matches!(p,Action::Documents(v) if *v==ids)){
                state.request(app,Action::Documents(ids));
            }
            Intent::Name(key)=>lookup.push(key),
            Intent::Show(chat,sets) if sets.len()==1=>state.load(app,Reference::Id(sets[0]),Some(chat)),
            Intent::Show(_,sets)=>{state.list=Some(list::List::used(sets,vec![]));opening=true;}
        }
    }
    let attached=state.list.as_ref().and_then(|l|l.attached.as_deref());
    let mut failed=0;
    if let Some(keys)=attached{
        let mut packs=Vec::new();
        for &key in keys{
            if let Some(pack)=state.used.present(&app.emoji_panel.packs,key){
                packs.push(pack.clone());
            }else if state.used.failed.get(&key).is_some_and(|t|t.elapsed()<Duration::from_secs(30)){
                failed+=1;
            }else{lookup.push(key);}
        }
        if failed==keys.len()||app.worker.is_none()&&packs.is_empty(){
            state.close_list(app);return;
        }
        if let Some(l)=state.list.as_mut() && (opening||!lookup.is_empty()||l.known_count()!=packs.len()){
            l.add_known(packs);
        }
    }
    let mut in_flight=state.pending.values().filter_map(|a|if let Action::Info(key)=a{Some(*key)}else{None}).collect::<HashSet<_>>();
    for key in lookup{
        if in_flight.len()>=3{break;}
        if !state.used.failed.get(&key).is_some_and(|t|t.elapsed()<Duration::from_secs(30))&&in_flight.insert(key){
            state.request(app,Action::Info(key));
        }
    }
}
#[test]
fn used_packs_deduplicate_sources_keep_order_and_skip_zero_ids(){
    let (packs,unknown)=unique_sets([34,12,15,0,34,16,19,20,20].into_iter(),|doc|{
        let id=match doc{34|15=>105,12=>100,16=>88,_=>return None};
        Some(Key{id,access_hash:doc})
    });
    assert_eq!(packs.iter().map(|p|p.id).collect::<Vec<_>>(),[105,100,88]);
    assert_eq!(unknown,[19,20]);
    assert!(label(1,Some("Ток ток")).contains("Ток ток"));
    assert!(label(1,None).contains("1 набора"));
    assert!(label(24,None).contains("24 наборов"));
}
