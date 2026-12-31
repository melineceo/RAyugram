use super::*;
use crate::storage::downloads::tests::{Temp,save};
use egui::{Event,PointerButton};
use view::{choices,Choice::*};

fn refresh(panel:&mut Panel,app:&App){
    let until=Instant::now()+Duration::from_secs(8);
    loop{
        panel.refresh(&app.context,app);
        if panel.loading.is_none()&&panel.initialized{
            assert!(panel.error.is_none(),"{:?}",panel.error);
            return;
        }
        assert!(Instant::now()<until,"the local catalog never settled");
        std::thread::yield_now();
    }
}

#[test]
fn account_and_file_identity_survive_resort_and_invalidate_before_detach(){
    let temp=Temp::new();
    let ctx=egui::Context::default();
    let mut app=App::isolated(&ctx);
    app.account.id=11;
    let a=temp.manager(11);
    let b=temp.manager(12);
    let x=Key(11,save(&a,44,&temp.0.join("one.txt"),false));
    let y=Key(12,save(&b,44,&temp.0.join("two.txt"),false));
    app.downloads=Some(a.clone());
    app.accounts.downloads.push(b);
    let mut panel=Panel::default();
    refresh(&mut panel,&app);
    assert_eq!(panel.rows.len(),2);
    assert_eq!(panel.by_key(x).unwrap().origin.message,panel.by_key(y).unwrap().origin.message);
    assert!(can_forward(&app,panel.by_key(x).unwrap()));
    assert!(!can_forward(&app,panel.by_key(y).unwrap()));
    panel.select(y,&[x,y],false);
    let z=Key(11,save(&a,45,&temp.0.join("later.txt"),false));
    refresh(&mut panel,&app);
    assert_eq!(panel.rows.len(),3);
    assert!(panel.selected.contains(&y));
    assert_eq!(panel.by_key(y).unwrap().name(),"two.txt");
    panel.select(x,&[z,x,y],true);
    assert_eq!(panel.selected,BTreeSet::from([x,y]));
    assert!(!panel.selected.contains(&z));
    app.storage_ui.downloads=panel;
    assert!(!can_forward_selection(&app));
    panel=std::mem::take(&mut app.storage_ui.downloads);
    app.accounts.downloads.clear();
    panel.refresh(&ctx,&app);
    assert!(panel.by_key(y).is_none()&&!panel.selected.contains(&y));
    refresh(&mut panel,&app);
    assert_eq!(panel.selected,BTreeSet::from([x]));
    panel.forward_selected();
    assert!(matches!(&panel.dialog,Some(Dialog::Forward(keys)) if keys==&[x]));
    assert!(panel.back()&&panel.selected.contains(&x));
    assert!(panel.back()&&!panel.active_header());
    assert!(!panel.back());
    assert!(temp.0.join("one.txt").is_file()&&temp.0.join("two.txt").is_file());
}

#[test]
fn gated_menu_and_tokenized_search(){
    assert_eq!(choices(false,true,false,false,true),[Jump,Reveal,Forward,Delete,Select]);
    assert_eq!(choices(false,true,true,true,false),[Jump,Reveal,Delete,Clear]);
    assert_eq!(choices(false,true,true,false,true),[Jump,Reveal,Select]);
    assert_eq!(choices(true,false,false,false,false),[Cancel,Delete,Select]);
    assert!(found("Ёлка (2025).png",&words("png елк")));
    assert!(!found("Ёлка (2025).png",&words("елка pdf")));
    assert_eq!(files(11),"11 файлов");
    assert_eq!(files(22),"22 файла");
    assert_eq!(files(101),"101 файл");
}

#[test]
fn file_menu_right_click_and_left_warning_do_not_open_or_remove_files(){
    let temp=Temp::new();
    let ctx=egui::Context::default();
    let mut app=App::isolated(&ctx);
    app.account.id=11;
    let manager=temp.manager(11);
    // This is a text fixture with an unknown extension. No shell action
    // can be invoked, even when a regression misclassifies its extension.
    let file=temp.0.join("file.rayu_unknown");
    let id=save(&manager,44,&file,false);
    let mut panel=Panel{initialized:true,rows:manager.list().unwrap(),..Default::default()};
    let mut time=0.;
    let mut frame=|panel:&mut Panel,pos:Pos2,press:Option<(PointerButton,bool)>,escape:bool|{
        time+=0.1;
        let mut events=vec![Event::PointerMoved(pos)];
        if let Some((button,pressed))=press{events.push(Event::PointerButton{button,pressed,pos,modifiers:Default::default()});}
        if escape{
            events.push(Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()});
        }
        let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(392.,500.))),
            time:Some(time),events,..Default::default()},|ui|{
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            view::rows(ui,&mut app,panel,500.);
            dialogs::show(ui,&mut app,panel);
        });
        out.textures_delta.clear();
        out.shapes.into_iter().filter_map(|s|if let egui::Shape::Text(text)=s.shape{
            Some(text.galley.job.text.clone())}else{None}).collect::<Vec<_>>()
    };
    let file_tile=pos2(40.,39.);
    frame(&mut panel,file_tile,None,false);
    frame(&mut panel,file_tile,Some((PointerButton::Secondary,true)),false);
    frame(&mut panel,file_tile,Some((PointerButton::Secondary,false)),false);
    let rows=frame(&mut panel,file_tile,None,false);
    assert!(rows.iter().any(|s|s.contains("Переслать"))&&rows.iter().any(|s|s.contains("Удалить с диска")),"{rows:?}");
    assert!(panel.dialog.is_none()&&panel.selected.is_empty());
    frame(&mut panel,file_tile,None,true);
    frame(&mut panel,file_tile,None,false);
    frame(&mut panel,file_tile,Some((PointerButton::Primary,true)),false);
    frame(&mut panel,file_tile,Some((PointerButton::Primary,false)),false);
    let warning=frame(&mut panel,file_tile,None,false);
    assert!(matches!(panel.dialog,Some(Dialog::Open{key:Key(11,k),remember:false,..}) if k==id),"{warning:?}");
    frame(&mut panel,file_tile,None,true);
    assert!(panel.dialog.is_none());
    assert_eq!(std::fs::read(file).unwrap(),b"original");
}
