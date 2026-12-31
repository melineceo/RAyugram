//! Window::Theme::ColorizerFrom and style::colorize.
use super::{ACCENT_IGNORED, Embedded};
use eframe::egui::{self, Color32};

const DAY: [u32; 8] = [
    0x45bce7, 0x52b440, 0xd46c99, 0xdf8a49, 0x9978c8, 0xc55245, 0x687b98, 0xdea922,
];
const NIGHT: [u32; 8] = [
    0x58bfe8, 0x466f42, 0xaa6084, 0xa46d3c, 0x917bbd, 0xab5149, 0x697b97, 0x9b834b,
];
const GREEN: [u32; 8] = [
    0x60a8e7, 0x4e9c57, 0xca7896, 0xcc925c, 0xa58ed2, 0xd27570, 0x7b8799, 0xcbac67,
];
pub(super) fn base(t: Embedded) -> u32 {
    match t {
        Embedded::Classic | Embedded::DayBlue => 0x40a7e3,
        Embedded::Night => 0x5288c1,
        Embedded::NightGreen => 0x3fc1b0,
    }
}
fn limits(t: Embedded) -> (i32, i32) {
    match t {
        Embedded::Classic | Embedded::DayBlue => (0, 160),
        _ => (64, 255),
    }
}

#[derive(Clone, Copy)]
struct Hsv {
    h: i32,
    s: i32,
    v: i32,
}
fn rgb_parts(rgb: u32) -> [f64; 3] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b].map(|v| f64::from(v) / 255.)
}
fn rgb_color(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}
fn components(rgb: u32) -> (f64, f64, f64) {
    let [r, g, b] = rgb_parts(rgb);
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let d = hi - lo;
    let hue = if d == 0. {
        -1.
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.) * 60.
    } else if hi == g {
        ((b - r) / d + 2.) * 60.
    } else {
        ((r - g) / d + 4.) * 60.
    };
    (hue, lo, hi)
}
fn qt_hue(h: f64) -> i32 {
    if h < 0. {
        -1
    } else {
        ((h * 100.).round() as i32 / 100) % 360
    }
}
fn byte(x: f64) -> i32 {
    (x * 255.).round() as i32
}
fn hsv(rgb: u32) -> Hsv {
    let (h, lo, hi) = components(rgb);
    Hsv {
        h: qt_hue(h),
        s: if hi == 0. { 0 } else { byte((hi - lo) / hi) },
        v: byte(hi),
    }
}
fn to_rgb(h: i32, c: f64, m: f64) -> u32 {
    let x = c * (1. - ((h as f64 / 60.).rem_euclid(2.) - 1.).abs());
    let [r, g, b] = match h.max(0) / 60 {
        0 => [c, x, 0.],
        1 => [x, c, 0.],
        2 => [0., c, x],
        3 => [0., x, c],
        4 => [x, 0., c],
        _ => [c, 0., x],
    };
    u32::from_be_bytes([0, byte(r + m) as u8, byte(g + m) as u8, byte(b + m) as u8])
}
impl Hsv {
    fn rgb(self) -> u32 {
        let v = self.v as f64 / 255.;
        let c = v * self.s as f64 / 255.;
        to_rgb(self.h, c, v - c)
    }
    fn lightness(self) -> i32 {
        self.v - self.v * self.s / 511
    }
}
pub(in crate::ui) fn hsl(rgb: u32) -> [i32; 3] {
    let (h, lo, hi) = components(rgb);
    let l = (hi + lo) / 2.;
    let s = if hi == lo {
        0.
    } else {
        (hi - lo) / (1. - (2. * l - 1.).abs())
    };
    [qt_hue(h), byte(s), byte(l)]
}
pub(in crate::ui) fn hsl_rgb([h, s, l]: [i32; 3]) -> u32 {
    let l = l as f64 / 255.;
    let c = (1. - (2. * l - 1.).abs()) * s as f64 / 255.;
    to_rgb(h, c, l - c / 2.)
}
pub(super) struct Colorizer {
    theme: Embedded,
    was: Hsv,
    now: Hsv,
}
impl Colorizer {
    pub(super) fn new(theme: Embedded, rgb: u32) -> Self {
        let [h, s, l] = hsl(rgb);
        let (min,max)=limits(theme);
        let rgb=if (min..=max).contains(&l){rgb}else{hsl_rgb([h,s,l.clamp(min,max)])};
        Self{theme, was:hsv(base(theme)), now:hsv(rgb)}
    }

    fn change(&self,c:Hsv)->Option<Hsv>{
        let (old,new)=(self.was,self.now);
        if (c.h-old.h).abs()>=15 {return None;}
        let map=|n:i32,a:i32,b:i32,upper:bool|{
            if n>a && upper {b + (n-a)*(255-b)/(255-a)}
            else if n!=a && a!=0{n*b/a}
            else{b}
        };
        Some(Hsv{h:(c.h+new.h-old.h).rem_euclid(360),
            s:map(c.s,old.s,new.s,new.s>old.s),
            v:map(c.v,old.v,new.v,true)})
    }

    pub(super) fn role(&self,key:&str,rgba:u32)->Color32{
        let [r,g,b,a]=rgba.to_be_bytes();
        if ACCENT_IGNORED.contains(&key){return Color32::from_rgba_unmultiplied(r,g,b,a);}
        let source=hsv(rgba>>8);
        let changed=self.change(source);
        let recolor=|rgb|{let original=hsv(rgb);self.change(original).unwrap_or(original)};
        let rgb=if let Some((over,alt))=contrast(self.theme,key)
            && (changed.unwrap_or(source).lightness()-recolor(over).lightness()).abs()<64{
            recolor(alt).rgb()
        }else{changed.map_or(rgba>>8,Hsv::rgb)};
        let [_,r,g,b]=rgb.to_be_bytes();
        Color32::from_rgba_unmultiplied(r,g,b,a)
    }
}
fn contrast(t:Embedded,key:&str)->Option<(u32,u32)>{
    use Embedded::*;
    Some(match (t,key){
        (Night,"activeButtonFg")=>(0x2f6ea5,0x17212b),
        (Night,"profileVerifiedCheckFg"|"overviewCheckFgActive")=>(0x5288c1,0x17212b),
        (Night,"historyFileInIconFg"|"historyFileInRadialFg")=>(0x3f96d0,0x182533),
        (Night,"historyFileInIconFgSelected"|"historyFileInRadialFgSelected")=>(0x6ab4f4,0x2e70a5),
        (Night,"historyFileOutIconFg"|"historyFileOutRadialFg")=>(0x4c9ce2,0x2b5278),
        (Night,"historyFileOutIconFgSelected"|"historyFileOutRadialFgSelected")=>(0x58abf3,0x2e70a5),
        (NightGreen,"activeButtonFg")=>(0x2da192,0x282e33),
        (NightGreen,"profileVerifiedCheckFg"|"overviewCheckFgActive")=>(0x3fc1b0,0x282e33),
        _=>return None,
    })
}
pub(super) fn preview(theme:Embedded,rgb:u32,accent:Option<u32>)->Color32{
    let Some(a)=accent.filter(|&n|n<=0xffffff && n!=base(theme)) else{return rgb_color(rgb)};
    let c=Colorizer::new(theme,a);
    rgb_color(c.change(hsv(rgb)).map_or(rgb,Hsv::rgb))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn accent_colorizer_hue_threshold_contrast_alpha_and_exclusions(){
        let c=Colorizer::new(Embedded::Night,0xffaa11);
        assert!(c.change(Hsv{h:c.was.h+14,..c.was}).is_some());
        assert!(c.change(Hsv{h:c.was.h-15,..c.was}).is_none());
        assert_eq!(c.role("boxTextFgGood",0x5288c1ff),rgb_color(0x5288c1));
        assert_eq!(c.role("windowBgActive",0x5288c17f).a(),127);
        assert_eq!(c.role("windowBgActive",0xff0000ff),Color32::RED);
        let light=Colorizer::new(Embedded::Night,0xffffee);
        assert_ne!(light.role("activeButtonFg",0xffffffff),Color32::WHITE);
        assert_eq!(light.role("callIconFg",0xffffffff),Color32::WHITE);
        assert_eq!(Colorizer::new(Embedded::Night,0x000000).now.v,64);
        assert_eq!(Colorizer::new(Embedded::Classic,0xffffff).now.v,160);
        assert_eq!(hsl(0x5288c1),[210,120,138]);
    }
    #[test]
    fn accent_selection_updates_preview_palette_aliases_and_widgets(){
        let ctx=egui::Context::default();
        let theme=Embedded::Night;
        theme.select(&ctx);
        let orig=theme.color("windowBgActive");
        let good=theme.color("boxTextFgGood");
        let error=theme.color("boxTextFgError");
        for accent in NIGHT{
            theme.select_with_accent(&ctx,Some(accent));
            assert_eq!(Embedded::active_accent(),Some(accent));
            assert_eq!(theme.color("windowBgActive"),theme.preview_color(base(theme),Some(accent)));
            assert_eq!(theme.color("boxTextFgGood"),good);
            assert_eq!(theme.color("boxTextFgError"),error);
            assert_ne!(theme.color("windowBgActive"),orig);
            assert_eq!(theme.color("boxBg"),theme.color("windowBg"));
        }
        theme.select_with_accent(&ctx,None);
        assert_eq!(theme.color("windowBgActive"),orig);
        assert_eq!(Embedded::active_accent(),None);
    }
}
pub(super) fn to_hsv(rgb:u32)->[i32;3]{let v=hsv(rgb);[v.h.max(0),v.s,v.v]}
pub(super) fn from_hsv([h,s,v]:[i32;3])->u32{Hsv{h,s,v}.rgb()}
use super::picker::Editor;

/// The inner option is empty when the base color is selected.
pub fn show(ui:&mut egui::Ui,theme:Embedded,saved:Option<u32>)->Option<Option<u32>>{
    let default=base(theme);
    let current=saved.filter(|&n|n<=0xffffff).unwrap_or(default);
    let list=match theme{Embedded::Classic|Embedded::DayBlue=>DAY,Embedded::Night=>NIGHT,Embedded::NightGreen=>GREEN};
    let mut colors=[default;9];
    colors[1..].copy_from_slice(&list);
    if !colors.contains(&current){colors[8]=current;}
    let id=ui.scope_id().with(("accent-editor",theme));
    let mut edit=ui.data_mut(|d|d.get_temp::<Editor>(id));
    let mut choice=None;
    let (rect,_)=ui.allocate_exact_size(egui::vec2(ui.available_width(),66.),egui::Sense::hover());
    let pad=22.0_f32.min((rect.width()-240.).max(0.)/2.);
    let diameter=((rect.width()-2.*pad)/10.).clamp(0.,24.);
    let step=(rect.width()-2.*pad-diameter)/9.;
    for i in 0..10{
        let center=egui::pos2(rect.left()+pad+diameter/2.+(i as f32*step).round(),rect.top()+4.+diameter/2.);
        let area=egui::Rect::from_center_size(center,egui::Vec2::splat(diameter));
        let response=ui.interact(area,id.with(i),egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if i==9 {
            ui.painter().circle_filled(center,diameter/8.,rgb_color(default));
            for j in 0..6{
                let dir=egui::Vec2::angled(j as f32*std::f32::consts::TAU/6.);
                ui.painter().circle_filled(center+dir*(diameter*0.375),diameter/8.,rgb_color(colors[j+1]));
            }
            response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,ui.is_enabled(),"Выбрать свой цвет"));
            crate::ui::settings_search::highlight_round(ui, "Выберите акцентный цвет", area.expand(3.));
            if response.clicked(){edit=Some(Editor::accent(current,limits(theme)));}
        }else{
            let rgb=colors[i];
            ui.painter().circle_filled(center,diameter/2.,rgb_color(rgb));
            let t=ui.ctx().animate_bool_with_time(response.id.with("selected"),rgb==current,crate::ui::power::interface_duration(ui.ctx(),0.3));
            if t>0.{
                // egui strokes extend outwards from the given circle. The Qt
                // stroke is centred on the ring, leaving 6.5 px at full selection.
                ui.painter().circle_stroke(center,(diameter/2.-5.5*t).max(0.),egui::Stroke::new(3.,super::color("boxBg").gamma_multiply(t)));
            }
            response.widget_info(||egui::WidgetInfo::selected(egui::Role::RadioButton,ui.is_enabled(),rgb==current,format!("#{rgb:06X}")));
            if response.clicked()&&rgb!=current {choice=Some((rgb!=default).then_some(rgb));}
        }
    }
    let mut close=false;
    if let Some(e)=edit.as_mut() {
        if let Some(result)=e.show(ui.ctx(),id.with("modal"),"Выберите акцентный цвет",egui::Vec2::ZERO) {
            close=true;
            if let Some(value)=result{
                let rgb=u32::from_be_bytes([0,value.r(),value.g(),value.b()]);
                choice=Some((rgb!=default).then_some(rgb));
            }
        }
    }
    ui.data_mut(|d| {
        if close {
            d.remove::<Editor>(id);
        } else if let Some(e) = edit {
            d.insert_temp(id, e);
        }
    });
    choice
}
