//! AyuGram Desktop, ayu/ui/settings/settings_other.cpp and donate_qr_box.cpp.
//! Addresses belong to the upstream project. These buttons only display or
//! copy static data and never create payments.
use super::*;
use crate::ui::{appearance::settings_row_response, assets::load_topic_art};
use egui::Color32;

macro_rules! art {
    ($file:literal) => {
        include_bytes!(concat!(
            "../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/ayu/donates/",
            $file,
            ".svg"
        ))
        .as_slice()
    };
}
const ITEMS: [(&str, &[u8], &str); 6] = [
    ("Boosty", art!("boosty"), "https://boosty.to/alexeyzavar"),
    (
        "TON",
        art!("ton"),
        "UQA4i8U8vP3mYUZSV3KqDQEHPwmhninEqCkkKc7BITQ652de",
    ),
    (
        "Bitcoin",
        art!("bitcoin"),
        "bc1qdk6qq4mzq5yap3fpy0qau3246w3m3uwac9f0xd",
    ),
    (
        "Ethereum",
        art!("ethereum"),
        "0x405589857C8DFAb45B2027c68ad1e58877FDa347",
    ),
    (
        "Solana",
        art!("solana"),
        "8ZHQpPxpsdRjsWoBcF1dmvRM5dB6zEhJ3jMBFZjYfyHs",
    ),
    ("Tron", art!("tron"), "TRpbajq38qU8joThgAfKJLyEPbNjzsdPJ1"),
];

pub(super) fn rows(ui: &mut egui::Ui) {
    let id = egui::Id::unique("ayu-support-qr");
    for (i, (name, svg, address)) in ITEMS.iter().copied().enumerate() {
        let row = settings_row_response(ui, 60., name, None, true, true);
        let icon = Rect::from_center_size(
            row.rect.left_center() + Vec2::new(32., 0.),
            Vec2::splat(24.),
        );
        ui.painter().rect_filled(
            icon,
            6.,
            if ui.visuals().dark_mode {
                Color32::from_gray(238)
            } else {
                Color32::from_rgb(36, 43, 44)
            },
        );
        paint_icon(
            ui.painter(),
            &load_topic_art(ui.ctx(), name, svg, 24),
            icon,
            Color32::WHITE,
        );
        if row.clicked() {
            if i == 0 {
                ui.ctx().open_url(egui::OpenUrl::new_tab(address));
            } else {
                ui.data_mut(|d| d.insert_temp(id, i));
            }
        }
    }
    let Some(i) = ui.data(|d| d.get_temp::<usize>(id)) else {
        return;
    };
    let (name, svg, address) = ITEMS[i];
    let response=egui::Modal::new(id.with("box")).frame(egui::Frame::new().fill(palette_color("boxBg")).corner_radius(6.))
        .show(ui.ctx(),|ui|{
            let available=ui.ctx().input(|i|i.content_rect()).size();
            let width=487_f32.min(available.x-24.).min(available.y-165.).max(260.);
            let (r,_)=ui.allocate_exact_size(Vec2::new(width,width+141.),Sense::hover());
            ui.painter().text(r.min+Vec2::splat(24.),Align2::LEFT_CENTER,"Получить QR-код",semibold(16.),palette_color("windowBoldFg"));
            let close=header_button(ui,Rect::from_min_size(r.right_top()-Vec2::new(44.,0.),Vec2::new(44.,48.)),"Закрыть","support-close",4.,Vec2::splat(32.),[
                include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_close.png"),
                include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_close@2x.png"),
                include_bytes!("../../../.upstream/AyuGramDesktop/Telegram/Resources/icons/info/info_close@3x.png")
            ],false);
            let qr=Rect::from_min_size(r.min+Vec2::new(24.,60.),Vec2::splat(width-48.));
            ui.painter().rect_filled(qr,6.,Color32::WHITE);
            if let Some(texture)=matrix(ui.ctx(),address){
                let inner=qr.shrink(24.);
                ui.painter().image(texture.id(),inner,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);
                ui.painter().circle_filled(inner.center(),inner.width()*0.10,Color32::WHITE);
                paint_icon(ui.painter(),&load_topic_art(ui.ctx(),name,svg,80),Rect::from_center_size(inner.center(),inner.size()*0.2),Color32::WHITE);
            }
            for (button,label) in [(false,address),(true,"Копировать")]{
                let area=Rect::from_center_size(r.center_bottom()-Vec2::new(0.,if button{43.}else{96.}),Vec2::new(width-if button{44.}else{48.},42.));
                let resp=ui.interact(area,id.with(button),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let bg=if !button {"windowBgOver"}else if resp.is_pointer_button_down_on(){"activeButtonBgRipple"}else if resp.hovered(){"activeButtonBgOver"}else{"activeButtonBg"};
                ui.painter().rect_filled(area,4.,palette_color(bg));
                let font=if button{semibold(13.)}else{FontId::proportional(13.)};
                let fg=palette_color(if button{"activeButtonFg"}else{"windowFg"});
                let (text,_)=elided_text(ui,label,font.clone(),fg,area.width()-16.);
                ui.painter().text(area.center(),Align2::CENTER_CENTER,text,font,fg);
                if resp.clicked(){
                    ui.ctx().copy_text(address.into());
                    ui.data_mut(|d|d.insert_temp(id.with("copied"),std::time::Instant::now()));
                }
            }
            if ui.data(|d|d.get_temp::<std::time::Instant>(id.with("copied"))).is_some_and(|t| t.elapsed().as_millis()<1500){
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                ui.painter().rect_filled(Rect::from_center_size(r.center(),Vec2::new(180.,44.)),8.,palette_color("toastBg"));
                ui.painter().text(r.center(),Align2::CENTER_CENTER,"Текст скопирован.",FontId::proportional(13.),palette_color("toastFg"));
            }
            close.clicked()
        });
    if response.inner || response.should_close() {
        ui.data_mut(|d| {
            d.remove::<usize>(id);
            d.remove::<std::time::Instant>(id.with("copied"));
        });
    }
}

fn matrix(ctx: &egui::Context, address: &str) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("donation-matrix", address));
    if let Some(texture) = ctx.data(|d| d.get_temp(id)) {
        return Some(texture);
    }
    let code = qrcode::QrCode::new(address).ok()?;
    let n = code.width();
    let scale = 16;
    let side = n * scale;
    let mut pixels = egui::ColorImage::filled([side; 2], Color32::WHITE);
    let dark = |x: usize, y: usize| x < n && y < n && code[(x, y)] == qrcode::Color::Dark;
    for y in 0..side {
        for x in 0..side {
            let (col, row) = (x / scale, y / scale);
            let (dx, dy) = (x % scale, y % scale);
            let left = if dx < 8 { col.wrapping_sub(1) } else { col + 1 };
            let top = if dy < 8 { row.wrapping_sub(1) } else { row + 1 };
            let inside = (dx as f32 - 7.5).powi(2) + (dy as f32 - 7.5).powi(2) <= 64.;
            let black = if dark(col, row) {
                inside || dark(left, row) || dark(col, top)
            } else {
                !inside && dark(left, row) && dark(col, top) && dark(left, top)
            };
            if black {
                pixels.pixels[y * side + x] = Color32::BLACK;
            }
        }
    }
    let texture = ctx.load_texture("donation-qr", pixels, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

#[test]
fn labels_addresses_and_icons_match_vendored_ayugram() {
    let source = include_str!(
        "../../../.upstream/AyuGramDesktop/Telegram/SourceFiles/ayu/ui/settings/settings_other.cpp"
    );
    let ctx = egui::Context::default();
    for (name, svg, address) in ITEMS {
        assert!(
            source
                .lines()
                .any(|line| line.contains(address) && (name == "Boosty" || line.contains(name)))
        );
        assert_eq!(load_topic_art(&ctx, name, svg, 24).size(), [24, 24]);
        if name != "Boosty" {
            assert!(matrix(&ctx, address).is_some());
        }
    }
}
