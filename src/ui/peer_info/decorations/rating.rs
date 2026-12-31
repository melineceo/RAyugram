use super::*;

// ui/controls/stars_rating.cpp / info_levels.style
pub(super) fn shield(ui: &egui::Ui, rect: Rect, level: i32, digits: Option<Color32>) -> bool {
    let tex = match level {
        ..0 => svg!(ui, "levels/level_warning"),
        2 => svg!(ui, "levels/level2_inner"),
        3 => svg!(ui, "levels/level3_inner"),
        4 => svg!(ui, "levels/level4_inner"),
        5 => svg!(ui, "levels/level5_inner"),
        6 => svg!(ui, "levels/level6_inner"),
        7 => svg!(ui, "levels/level7_inner"),
        8 => svg!(ui, "levels/level8_inner"),
        9 => svg!(ui, "levels/level9_inner"),
        10..=19 => svg!(ui, "levels/level10_inner"),
        20..=29 => svg!(ui, "levels/level20_inner"),
        30..=39 => svg!(ui, "levels/level30_inner"),
        40..=49 => svg!(ui, "levels/level40_inner"),
        50..=59 => svg!(ui, "levels/level50_inner"),
        60..=69 => svg!(ui, "levels/level60_inner"),
        70..=79 => svg!(ui, "levels/level70_inner"),
        80..=89 => svg!(ui, "levels/level80_inner"),
        90.. => svg!(ui, "levels/level90_inner"),
        _ => svg!(ui, "levels/level1_inner"),
    };
    paint_icon(
        ui.painter(),
        &tex,
        rect,
        if digits.is_some() {
            color("windowFgActive")
        } else if level < 0 {
            color("attentionButtonFg")
        } else {
            color("windowBgActive")
        },
    );
    if level > 0 {
        ui.painter().text(
            rect.center() - vec2(0., 0.5),
            Align2::CENTER_CENTER,
            level.to_string(),
            FontId::proportional(10.),
            digits.unwrap_or_else(|| color("windowFgActive")),
        );
    }
    ui.interact(rect, ui.scope_id().with("stars-rating"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn fraction(r: &t::StarsRating, width: f32, left: f32, right: f32) -> f32 {
    let Some(max) = r.next_level_stars else {
        return 1.;
    };
    let count = max.saturating_sub(r.current_level_stars);
    let value = r.stars.saturating_sub(r.current_level_stars);
    if count <= 0 || value <= 0 {
        return 0.;
    }
    if value >= count {
        return 1.;
    }
    if count == 2 {
        return 0.5;
    }
    let step = width / count as f32;
    let first = left.max(step);
    let last = right.max(step);
    if width <= first + last {
        return value as f32 / count as f32;
    }
    (first + (value - 1) as f32 * (width - first - last) / (count - 2) as f32) / width
}

pub(super) fn show(root: &egui::Ui, rating: &t::StarsRating, own: bool) -> bool {
    let mut close = false;
    let modal = dialog_frame(root, "peer-stars-rating", 494., |ui, width, h| {
        ui.add_space(8.);
        let height = h - 86.;
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false,false]).show(ui,|ui|{
            ui.set_width(width);
            let (bar,_)=ui.allocate_exact_size(vec2(width,102.),Sense::hover());
            let progress=Rect::from_min_size(bar.min+vec2(24.,59.),vec2(width-48.,28.));
            let active=color("windowBgActive");
            let fg=color("windowFg");
            let left=format!("Уровень {}",rating.level);
            let right=format!("Уровень {}",rating.level+1);
            let normal=FontId::proportional(13.);
            let measure=|s:&str|ui.painter().layout_no_wrap(s.to_owned(),normal.clone(),fg).size().x+20.;
            let split=progress.width()*fraction(rating,progress.width(),measure(&left),measure(&right));
            let boundary=progress.left()+split;
            ui.painter().rect_filled(progress,4.,color("windowBgOver"));
            ui.painter_at(progress.with_max_x(boundary)).rect_filled(progress,4.,active);
            ui.painter().text(progress.left_center()+vec2(10.,0.),Align2::LEFT_CENTER,left,normal.clone(),fg);
            if rating.next_level_stars.is_some(){ui.painter().text(progress.right_center()-vec2(10.,0.),Align2::RIGHT_CENTER,right,normal.clone(),fg);}
            let count=match rating.next_level_stars{
                Some(next)=>format!("{}/{}",number(rating.stars),number(next)),
                None=>number(rating.stars)
            };
            let half=(measure(&count)*0.5+15.).min(progress.width()/2.);
            let middle=boundary.clamp(progress.left()+half,progress.right()-half);
            let tip=Rect::from_center_size(pos2(middle,bar.top()+22.),vec2(half*2.,32.));
            ui.painter().rect_filled(tip,16.,active);
            ui.painter().add(egui::Shape::convex_polygon(vec![tip.center_bottom()-vec2(8.,1.),tip.center_bottom()+vec2(8.,-1.),tip.center_bottom()+vec2(0.,6.)],active,Stroke::NONE));
            let crown=svg!(ui,"limits/filled_rating_crown");
            paint_icon(ui.painter(),&crown,Rect::from_center_size(tip.left_center()+vec2(18.,0.),Vec2::splat(24.)),Color32::WHITE);
            ui.painter().text(tip.center()+vec2(11.,0.),Align2::CENTER_CENTER,count,FontId::proportional(14.),Color32::WHITE);
            ui.vertical_centered(|ui|{
                ui.label(egui::RichText::new("Рейтинг").size(17.).color(fg));
                ui.add_space(6.);
                let who=if own { "Вашу активность".to_owned()}else{"активность пользователя".to_owned()};
                ui.label(egui::RichText::new(format!("Рейтинг отражает {who}\nв Telegram. На него влияют:")).size(13.).color(fg));
            });
            ui.add_space(12.);
            for (icon,title,plus,text) in [
                (svg!(ui,"menu/rating_gifts"),"Подарки от Telegram",true,"100% звёзд, потраченных на приобретение подарков от Telegram."),
                (svg!(ui,"menu/users_stars"),"Маркет и посты",true,"20% звёзд, потраченных на покупку подарков у пользователей, платные сообщения и посты в каналах."),
                (svg!(ui,"menu/rating_refund"),"Возвраты и обмены",false,"Возвращённые звёзды, умноженные на 10, и 85% от стоимости подарков после обмена на звёзды."),
            ]{
                let job=ui.painter().layout(format!("              {text}"),FontId::proportional(13.),color("windowSubTextFg"),width-94.);
                let (rect,_)=ui.allocate_exact_size(vec2(width,34.+job.size().y),Sense::hover());
                paint_icon(ui.painter(),&icon,Rect::from_center_size(rect.min+vec2(39.,17.),Vec2::splat(24.)),color("windowBoldFg"));
                let start=rect.min+vec2(70.,0.);
                ui.painter().text(start,Align2::LEFT_TOP,title,FontId::proportional(13.),fg);
                ui.painter().galley(start+vec2(0.,20.),job,color("windowSubTextFg"));
                let label=Rect::from_min_size(start+vec2(0.,21.),vec2(41.,16.));
                ui.painter().rect_filled(label,4.,if plus{active}else{color("windowSubTextFg")});
                ui.painter().text(label.center(),Align2::CENTER_CENTER,if plus{"ПЛЮС"}else{"МИНУС"},FontId::proportional(10.),Color32::WHITE);
            }
        });
        ui.add_space(18.);
        let at = ui.next_widget_position() + vec2(width * 0.5 - 12., 21.);
        close = done_button(ui, width, 14., "      OK");
        paint_icon(
            ui.painter(),
            &svg!(ui, "limits/filled_understood"),
            Rect::from_center_size(at, Vec2::splat(20.)),
            Color32::WHITE,
        );
    });
    close || modal.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rating_reserves_both_labels_at_boundaries() {
        let mut r = t::StarsRating {
            level: 1,
            current_level_stars: 1000,
            stars: 1000,
            next_level_stars: Some(5000),
        };
        assert_eq!(fraction(&r, 316., 84., 84.), 0.);
        r.stars += 1;
        assert_eq!(fraction(&r, 316., 84., 84.), 84. / 316.);
        r.stars = 5000;
        assert_eq!(fraction(&r, 316., 84., 84.), 1.);
        r.next_level_stars = None;
        assert_eq!(fraction(&r, 316., 84., 84.), 1.);
    }
}
