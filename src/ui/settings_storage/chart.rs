use super::*;
use crate::ui::{assets,chats::plural_ru,power};

type Sizes=[u64;CATEGORIES];

/// The statistics chart assigns the rounding residual to the sector whose
/// absolute rounding error is largest. Tooltips round each value independently.
pub(super) fn percentages(values:Sizes)->[i32;CATEGORIES]{
    let total=values.iter().sum::<u64>();
    if total==0{return [0;CATEGORIES];}
    let mut result=[0;CATEGORIES];
    let mut largest=0.;
    let mut at=0;
    for (i,n) in values.into_iter().enumerate(){
        let fraction=n as f64/total as f64;
        result[i]=(fraction*100.).round() as i32;
        let residual=(fraction-result[i] as f64*0.01).abs();
        if residual>largest{at=i;largest=residual;}
    }
    result[at]+=100-result.iter().sum::<i32>();
    result
}

#[derive(Clone,Copy,Default)]
struct Arc{center:f32,half:f32}
impl Arc {
    fn contains(self,angle:f32)->bool{
        let d=(self.center-angle).abs()%360.;
        self.half>0.1 && d.min(360.-d)<=self.half
    }
    fn point(self,center:Pos2,radius:f32)->Pos2{center+Vec2::angled(self.center.to_radians())*radius}
}
fn arcs(sizes:Sizes)->[Arc;CATEGORIES]{
    let sum=sizes.iter().sum::<u64>().max(1) as f32;
    let count=sizes.iter().filter(|n|**n>0).count();
    let fractions=sizes.map(|s|s as f32/sum);
    let deficit=fractions.iter().filter(|v|**v>0.).map(|v|(0.02-*v).max(0.)).sum::<f32>();
    let gap=if count>1{2.}else{0.};
    let span=360.-gap*count as f32;
    let mut start=0.;
    fractions.map(|f|{
        if f==0.{return Arc{center:start,half:0.};}
        let half=span*0.5*if f<0.02{0.02}else{f*(1.-deficit)};
        let arc=Arc{center:start+half,half};
        start+=2.*half+gap;
        arc
    })
}
fn part_name(i:usize,n:usize)->String{
    let n=n as i32;
    let noun=match i{
        0=>plural_ru(n,"изображение","изображения","изображений"),
        1=>plural_ru(n,"стикер","стикера","стикеров"),
        2=>plural_ru(n,"голосовое сообщение","голосовых сообщения","голосовых сообщений"),
        3=>plural_ru(n,"видеосообщение","видеосообщения","видеосообщений"),
        4=>plural_ru(n,"GIF-анимация","GIF-анимации","GIF-анимаций"),
        _=>return name(i).into(),
    };
    format!("{n} {noun}")
}

#[derive(Default)]
pub(super) struct View{
    sizes:Option<Sizes>,
    prev:[Arc;CATEGORIES],
    target:[Arc;CATEGORIES],
    morph:f64,
    appeared:Option<f64>,
    detail:Option<usize>,
    last_time:Option<f64>,
    elapsed:f64,
}

impl View{
    pub(super) fn hide(&mut self){self.detail=None;}
    fn shown(&self,now:f64,animate:bool)->[Arc;CATEGORIES]{
        let t=progress(now-self.morph,0.65,animate);
        std::array::from_fn(|i|{
            let a=self.prev[i];let b=self.target[i];
            Arc{center:a.center+(b.center-a.center)*t,half:a.half+(b.half-a.half)*t}
        })
    }
    pub(super) fn show(&mut self,ui:&mut egui::Ui,data:&Snapshot,selection:Selection){
        let (r,response)=ui.allocate_exact_size(vec2(ui.available_width(),200.),Sense::click());
        let now=ui.input(|i|i.time);
        let animate=power::effective(ui.ctx()).interface;
        let sizes=data.sizes(selection);
        let total=sizes.iter().sum::<u64>();
        if self.sizes!=Some(sizes){
            self.prev=self.shown(now,animate);
            self.target=arcs(sizes);
            self.morph=now;
            self.sizes=Some(sizes);
            self.hide();
        }
        let delta=now-self.last_time.replace(now).unwrap_or(now);
        if !ui.is_rect_visible(r){return;}
        let active=animate && ui.is_enabled()&&ui.input(|i|i.focused)&&ui.ctx().memory(|m|m.top_modal_layer().is_none());
        if active{
            self.elapsed+=delta.clamp(0.,0.2);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        let appear=if total>0{progress(now-*self.appeared.get_or_insert(now),0.75,animate)}else{1.};
        let complete=ui.ctx().animate_bool_with_time_and_easing(response.id.with("complete"),total==0,power::interface_duration(ui.ctx(),0.65),|t|1.-(1.-t).powi(5));
        let shown=self.shown(now,animate);
        let center=r.center();
        let hover=response.hover_pos().and_then(|p|{
            let v=p-center;
            if !(39.0..=95.).contains(&v.length()){return None;}
            shown.iter().position(|a|a.contains(v.angle().to_degrees()))
        });
        if response.hovered()&&hover.is_some(){ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);}
        if response.hovered() && ui.input(|i|i.pointer.any_pressed()){
            self.detail=hover.filter(|&i|self.detail!=Some(i));
        }
        let opacity=appear*(1.-complete);
        let thickness=12.+26.*opacity;
        let middle=86.-thickness*0.5;
        let inner=86.-thickness;
        let painter=ui.painter().with_clip_rect(r);
        let percentages=percentages(sizes);
        for (i,mut arc) in shown.into_iter().enumerate(){
            if arc.half<=0.1 || opacity<=0.{continue;}
            arc.center-=(1.-appear)*120.;
            let selected=ui.ctx().animate_bool_with_time(response.id.with(("hover",i)),hover==Some(i),power::interface_duration(ui.ctx(),0.2));
            let outer=86.+9.*selected;
            sector(&painter,center,arc,inner,outer,opacity,Some(ink(i)));
            if animate{
                particles(&painter,center,arc,inner,outer,opacity,self.elapsed,i);
            }
            let fraction=sizes[i] as f64/total.max(1) as f64;
            let alpha=ui.ctx().animate_bool_with_time(response.id.with(("label",i)),fraction>0.05 && fraction<1.,power::interface_duration(ui.ctx(),0.2));
            if alpha>0. && percentages[i]>0{
                painter.text(arc.point(center,middle+selected*4.5), Align2::CENTER_CENTER,
                    format!("{}%",percentages[i]),semibold(15.*(1.+0.1*selected)),Color32::WHITE.gamma_multiply(alpha*opacity));
            }
        }
        if opacity>0.{
            let scale=0.6+0.4*appear;
            painter.text(center-vec2(0.,9.*scale),Align2::CENTER_CENTER,total.div_ceil(MB),semibold(32.*scale),color("windowBoldFg").gamma_multiply(opacity));
            painter.text(center+vec2(0.,22.*scale),Align2::CENTER_CENTER,"MB",FontId::proportional(13.*scale),color("windowSubTextFg").gamma_multiply(opacity));
        }
        if complete>0.{
            empty(&painter,center,inner,complete,self.elapsed,animate);
        }
        if let Some(i)=self.detail && sizes[i]>0 && ui.is_enabled(){
            let anchor=shown[i].point(center,67.);
            let mut amount=rows::storage_size(sizes[i]);
            let share=(sizes[i] as f64/total.max(1) as f64*100.).round();
            if share>0.{amount.push_str(&format!(" · {share}%"));}
            rows::tooltip(ui,"cached-category",anchor,&[
                (String::new(),part_name(i,data.usage[i].count)),(amount,String::new())
            ]);
        }
    }
}

fn progress(elapsed:f64,duration:f64,animate:bool)->f32{
    if !animate{return 1.;}
    1.-(1.-(elapsed/duration).clamp(0.,1.) as f32).powi(5)
}

fn green(y:f32)->Color32{
    Color32::from_rgb(110,213,86).lerp_to_gamma(Color32::from_rgb(65,186,113),((y+86.)/172.).clamp(0.,1.))
}

fn sector(p:&egui::Painter,center:Pos2,arc:Arc,inner:f32,outer:f32,alpha:f32,base:Option<Color32>){
    let steps=(arc.half*0.8).ceil().max(2.) as u32;
    let mut mesh=egui::Mesh::default();
    for n in 0..=steps{
        let angle=arc.center-arc.half+2.*arc.half*n as f32/steps as f32;
        let dir=Vec2::angled(angle.to_radians());
        for (rad,a) in [(inner-0.6,0.),(inner+0.4,alpha),(outer-0.4,alpha),(outer+0.6,0.)]{
            let c=base.map_or_else(||green(dir.y*rad),|fg|fg.lerp_to_gamma(Color32::WHITE,0.3*((outer-rad)/(0.7*outer)).clamp(0.,1.)));
            mesh.colored_vertex(center+dir*rad,c.gamma_multiply(a));
        }
        if n>0{
            let start=(n-1)*4;
            for j in start..start+3{
                mesh.add_triangle(j,j+4,j+1);
                mesh.add_triangle(j+1,j+4,j+5);
            }
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

fn texture(ctx:&egui::Context,index:usize)->egui::TextureHandle{
    macro_rules! glyph {($name:literal)=>{include_bytes!(concat!(
        "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/local_storage/",$name,".svg")).as_slice()}}
    let (key,bytes)=match index{
        0=>("photos",glyph!("photos")),1=>("stickers",glyph!("stickers")),
        2=>("music",glyph!("music")),3|4=>("videos",glyph!("videos")),_=>("documents",glyph!("documents"))
    };
    let id=egui::Id::unique(("local-storage-particle",key));
    if let Some(tex)=ctx.data(|d|d.get_temp(id)){return tex;}
    let tex=assets::load_svg_mask(ctx,key,bytes,72);
    ctx.data_mut(|d|d.insert_temp(id,tex.clone()));
    tex
}

fn particles(p:&egui::Painter,center:Pos2,arc:Arc,inner:f32,outer:f32,alpha:f32,elapsed:f64,i:usize){
    let icon=texture(p.ctx(),i);
    let start=arc.center-arc.half;
    let end=arc.center+arc.half;
    let from=inner-15.*std::f32::consts::SQRT_2;
    let to=outer+15.*std::f32::consts::SQRT_2;
    for n in (start/7.).ceil() as i32..=(end/7.).floor() as i32{
        let a=f64::from(n*7);
        let t=((elapsed*0.1+100.)*(1.+((a*2000.).sin()+1.)*0.25)).fract() as f32;
        let radius=from+(to-from)*t;
        if radius<=inner || radius>=outer{continue;}
        let wave=0.75+0.25*(t*std::f32::consts::PI).sin();
        let size=15.*0.75*wave*(0.8+((a as f32).sin()+1.)*0.25);
        let edge=if arc.half>=179.9{1.}else{((a as f32-start).min(end-a as f32).to_radians()*radius/(size*0.5)).clamp(0.,1.)};
        let fade=((radius-inner).min(outer-radius)/(size*0.5)).min(1.)*edge;
        let opacity=0.45*alpha*(1.-1.75*(t-0.5).abs())*wave*(radius/64.).min(1.)*fade;
        let point=center+Vec2::angled((a as f32).to_radians())*radius;
        p.image(icon.id(),Rect::from_center_size(point,Vec2::splat(size)),Rect::from_min_max(Pos2::ZERO,pos2(1.,1.)),Color32::WHITE.gamma_multiply(opacity));
    }
}

fn empty(p:&egui::Painter,center:Pos2,inner:f32,alpha:f32,elapsed:f64,animate:bool){
    if animate {
        for i in 0..25{
            let t=elapsed as f32*0.04+i as f32*2.39996;
            let phase=(t*0.6).sin();
            let pos=center+vec2(t.cos()*154.,t.sin()*92.)*(1.+0.16*phase);
            if pos.distance(center)<80.{continue;}
            let tint=green(pos.y-center.y).gamma_multiply(alpha*(0.45+0.35*phase));
            let length=[9.,6.,5.][i%3]*(0.7+phase*0.3);
            for n in 0..4{
                let axis=Vec2::angled(n as f32*std::f32::consts::FRAC_PI_2)*length;
                let cross=axis.rot90()*0.23;
                p.add(egui::Shape::convex_polygon(vec![pos-cross,pos+axis,pos+cross],tint,egui::Stroke::NONE));
            }
        }
    }
    sector(p,center,Arc{center:180.,half:180.},inner,86.,alpha,None);
    let points=[(0.348,0.538),(0.447,0.636),(0.678,0.402)].map(|(x,y)|center+vec2((x-0.5)*172.,(y-0.5)*172.));
    p.add(egui::Shape::line(points.to_vec(),(12.,green(0.).gamma_multiply(alpha))));
    for v in points {p.circle_filled(v,6.,green(0.).gamma_multiply(alpha));}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pie_corrects_rounding_but_sector_sizing_uses_raw_bytes(){
        assert_eq!(percentages([0;6]),[0;6]);
        assert_eq!(percentages([1,1,1,0,0,0]),[34,33,33,0,0,0]);
        assert_eq!(percentages([0,0,0,0,0,400]),[0,0,0,0,0,100]);
        let parts=arcs([2,998,0,0,0,0]);
        assert!((parts[0].half-3.56).abs()<0.01);
        assert!(parts[0].contains(4.));
        assert!(!parts[0].contains(8.)&&!parts[1].contains(8.));
        assert!(parts[1].contains(180.));
    }
}
