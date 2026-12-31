//! FullReactions puts the recent list and installed packs on the same
//! scroll surface. The pack buttons jump within it instead of filtering.
use super::*;

#[derive(Clone, Copy)]
pub(in crate::ui::emoji_panel) struct Panel<'a> {
    pub(in crate::ui::emoji_panel) settings: bool,
    choices: &'a [ReactionId],
    selected: &'a [ReactionId],
    animations: &'a std::collections::HashMap<ReactionId,Item>,
}
impl<'a> Panel<'a> {
    // Telegram represents a reaction with a document, but sends the original
    // reaction identifier. The sticker alt may include a variation selector.
    fn index(self, id:&ReactionId)->Option<u32>{
        let ReactionId::Emoji(value)=id else{return None;};
        emoji::find(value).map(|e|e.index)
    }
    pub(super) fn reaction(self, index:u32)->Option<&'a ReactionId>{
        self.choices.iter().find(|r|self.index(r)==Some(index))
    }
    pub(in crate::ui::emoji_panel) fn matches(self,keys:&std::collections::HashSet<u32>)->Vec<u32>{
        self.choices.iter().filter_map(|id|{
            let value=self.index(id)?;
            let key=self.animations.get(id).and_then(|item|emoji::find(&item.emoji)).map_or(value,|e|e.index);
            (keys.contains(&key) || keys.contains(&value)).then_some(value)
        }).collect()
    }
    fn background(self,ui:&Ui,slot:Rect,hovered:bool,id:&ReactionId){
        let marked=self.selected.contains(id);
        if marked||hovered {
            let rect=if self.settings { Rect::from_center_size(slot.center(),AREA) }
                else{slot.shrink(1.)};
            ui.painter().rect_filled(rect,8.,palette_color(if marked {"windowBgActive"}else{"windowBgOver"}));
        }
    }
    pub(super) fn cell(self,ui:&Ui,slot:Rect,media:&mut Library,id:&ReactionId)->bool {
        let click=ui.interact(slot,ui.scope_id().with(("reaction",id)),Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        self.background(ui,slot,click.hovered(),id);
        let icon=Rect::from_center_size(slot.center(),Vec2::splat(if self.settings { REACTION_FRAME } else { EMOJI_SIZE_LARGE }));
        let animate=crate::ui::power::effective(ui.ctx()).emoji_reactions;
        let tint=palette_color("windowFg");
        if *id==ReactionId::Paid{
            crate::ui::settings_store::affiliate_star(ui,icon);
        }else if let ReactionId::CustomEmoji(doc)=id{
            media.paint_inline_preview(ui,*doc,icon,animate,tint);
        }else if !self.animations.get(id).is_some_and(|item|media.paint_preview(ui,item,icon,animate,tint))
            && let Some(index)=self.index(id){
            emoji::paint_emoji(ui.painter(),index,icon,Color32::WHITE);
        }
        click.clicked()
    }
    pub(super) fn custom(self,ui:&Ui,slot:Rect,key:egui::Id,media:&mut Library,item:&Item)->bool {
        let click=ui.interact(slot,key,Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        self.background(ui,slot,click.hovered(),&ReactionId::CustomEmoji(item.doc.id()));
        let icon=Rect::from_center_size(slot.center(),Vec2::splat(if self.settings { REACTION_FRAME } else { 25. }));
        media.paint_preview(ui,item,icon,crate::ui::power::effective(ui.ctx()).emoji_reactions,palette_color("windowFg"));
        click.clicked()
    }
}

pub(in crate::ui::emoji_panel) fn show(
    ui: &mut Ui,
    state: &mut EmojiPanelState,
    picker: &mut ReactionPicker,
    rect: Rect,
    connected: bool,
    inline: &mut Vec<i64>,
) -> Option<ReactionId> {
    let panel=Panel {
        settings:picker.settings,
        choices:&picker.choices,
        selected:&picker.selected,
        animations:&state.favorites.animations,
    };
    let mut body = rect;
    let mut jump = None;
    if picker.custom {
        let mut bar = Rect::from_min_size(rect.min, egui::vec2(rect.width(), REACTION_PACK_BAR));
        if picker.settings {
            bar = bar.translate(egui::vec2(0., (rect.height() - REACTION_PACK_BAR).max(0.)));
        }
        let mut tabs = EmojiSearch {
            pack: picker.section,
            ..Default::default()
        };
        if pack_bar(ui, &mut tabs, &state.packs, &mut state.media, bar, false) {
            jump = Some(tabs.pack);
            picker.search = EmojiSearch::default();
        }
        if picker.settings {
            body.max.y = bar.top();
        } else {
            body.min.y = bar.bottom() + 2.;
        }
        if picker.focus_search && !ui.is_sizing_pass() {
            picker.focus_search = false;
            let id = ui.scope_id().with(if picker.settings { "emoji-main-query" } else { "emoji-query" });
            ui.memory_mut(|memory| memory.request_focus(id));
            jump = Some(None);
        }
        if picker.search.active() {
            emoji_search(
                ui,
                &mut picker.search,
                &state.words,
                &state.groups,
                &mut state.media,
                &mut body,
                connected,
                !picker.settings,
            );
            if !picker.search.active() {
                picker.focus_search = true;
                ui.ctx().request_repaint();
                return None;
            }
            let recents=picker.choices.iter().filter_map(|id|match id {
                ReactionId::CustomEmoji(doc)=>state.custom_recents.iter().find(|item|item.doc.id()==*doc),
                _=>None
            }).cloned().collect::<Vec<_>>();
            return match emoji_results(ui,&mut picker.search,&state.packs,&mut state.media,body,Some(panel),true,&recents,None){
                Some(EmojiChoice::Plain(index))=>panel.reaction(index).cloned(),
                Some(EmojiChoice::Custom(item))=>Some(ReactionId::CustomEmoji(item.doc.id())),
                None=>None
            };
        }
    } else {
        body.min.y += 7.;
    }
    let cells = Cells::new(body.width(), !picker.settings);
    let first = if picker.custom { SEARCH_H } else { 0. };
    let packs = if picker.custom {
        state.packs.as_slice()
    } else {
        &[]
    };
    let mut height = first + cells.height(picker.choices.len());
    let mut sections = Vec::with_capacity(packs.len());
    for pack in packs {
        let key = shelf(pack);
        let count = state
            .media
            .items(key)
            .map_or_else(|| pack.set.count.max(0) as usize, <[Item]>::len);
        sections.push((height, key, count));
        height += HEADER_HEIGHT + cells.height(count);
    }
    if let Some((last, ..)) = sections.last() {
        height = height.max(*last + body.height());
    }
    let mut list = ui.new_child(egui::UiBuilder::new().max_rect(body));
    list.shrink_clip_rect(body);
    list.spacing_mut().item_spacing = Vec2::ZERO;
    let salt=("reaction-packs", picker.chat, picker.message);
    let mut scroll = if picker.settings { crate::ui::scroll::vertical(&list, salt, false) }
        else { egui::ScrollArea::vertical().id_salt(salt) }
        .auto_shrink([false, false])
        .max_height(body.height().max(0.));
    if let Some(target) = jump {
        let top = sections
            .iter()
            .find(|(_, key, _)| Some(*key) == target)
            .map_or(0., |s| s.0);
        scroll = scroll.vertical_scroll_offset(top);
    }
    let mut picked = None;
    let mut search = body;
    let area=scroll.show_viewport(&mut list, |ui, viewport| {
        let (area, _) = ui.allocate_exact_size(egui::vec2(body.width(), height), Sense::hover());
        let clip = ui.clip_rect().intersect(body);
        ui.shrink_clip_rect(clip);
        search.min.y = area.top();
        let start = area.min + egui::vec2(0., first);
        for i in cells.visible(clip, start, picker.choices.len()) {
            let reaction = &picker.choices[i];
            let slot = cells.rect(start, i);
            if let ReactionId::CustomEmoji(doc) = reaction {inline.push(*doc);}
            if panel.cell(ui,slot,&mut state.media,reaction) {
                picked = Some(reaction.clone());
            }
        }
        let previous = sections.partition_point(|s| s.0 <= viewport.top() + 0.5);
        let active = previous.checked_sub(1).map(|i| sections[i].1);
        if picker.section != active {
            picker.section = active;
            ui.ctx().request_repaint();
        }
        for (i, &(y, key, count)) in sections.iter().enumerate().skip(previous.saturating_sub(1)) {
            let top = area.min + egui::vec2(0., y);
            if top.y >= clip.bottom() {
                break;
            }
            let heading = Rect::from_min_size(top, egui::vec2(body.width(), HEADER_HEIGHT));
            if heading.intersects(clip) {
                header(ui, heading, &packs[i].set.title);
            }
            state.media.request(key);
            let origin = heading.left_bottom();
            for n in cells.visible(clip, origin, count) {
                let Some(item) = item_at(&state.media, key, n) else {
                    continue;
                };
                let slot = cells.rect(origin, n);
                let reaction = ReactionId::CustomEmoji(item.doc.id());
                let id = ui.scope_id().with(("pack-reaction", key, n));
                if panel.custom(ui,slot,id,&mut state.media,&item) {
                    picked = Some(reaction);
                }
            }
        }
    });
    if picker.settings{crate::ui::scroll::overlay(&list,&area,crate::ui::scroll::Kind::Emoji);}
    if picker.custom {
        // Keep the TextEdit in the same scope when changing to search results.
        let old = ui.clip_rect();
        ui.shrink_clip_rect(body);
        emoji_search(
            ui,
            &mut picker.search,
            &state.words,
            &state.groups,
            &mut state.media,
            &mut search,
            connected,
            !picker.settings,
        );
        ui.set_clip_rect(old);
        if picker.search.active() {
            ui.ctx().request_repaint();
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::stickers::{test_item, test_set};
    use egui::{Context, Event, Modifiers, PointerButton, pos2};

    #[test]
    fn favorites_keep_reactions_order_instead_of_keyword_order() {
        let choices=["❤","🥰","😍","🔥","💋"].map(|value|ReactionId::Emoji(value.into()));
        let animations=Default::default();
        let panel=Panel{choices:&choices,selected:&choices[..1],settings:true,animations:&animations};
        let keys=["💋","😍","❤️","🥰"].map(|s|emoji::find(s).unwrap().index).into_iter().collect();
        let result=panel.matches(&keys).into_iter().filter_map(|i|panel.reaction(i).cloned()).collect::<Vec<_>>();
        assert_eq!(result,[choices[0].clone(),choices[1].clone(),choices[2].clone(),choices[4].clone()]);
    }

    #[test]
    fn recent_and_installed_tags_share_a_list_and_select_only_on_left() {
        let ctx = Context::default();
        crate::ui::theme::install_theme(&ctx);
        let mut state = EmojiPanelState::default();
        let pack = IconPack {
            set: test_set(51, 20, true),
            cover: None,
        };
        let key = shelf(&pack);
        state
            .media
            .store_pack(key, (1..=20).map(test_item).collect());
        state.packs.push(pack);
        let plain = ReactionId::Emoji("🔥".into());
        let mut picker =
            ReactionPicker::new(1, 42, Pos2::ZERO, 302., vec![plain.clone()], vec![], true);
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(302., 332.));
        let mut frame = |picker: &mut ReactionPicker, events| {
            let mut picked = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events,
                    ..Default::default()
                },
                |ui| {
                    picked = show(ui, &mut state, picker, rect, false, &mut Vec::new());
                },
            );
            out.textures_delta.clear();
            picked
        };
        for _ in 0..3 {
            frame(&mut picker, vec![]);
        }
        let mut click = |picker: &mut ReactionPicker, pos, button| {
            let mut result = None;
            for pressed in [true, false] {
                let pick = frame(
                    picker,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
                result = pick.or(result);
            }
            frame(picker, vec![]);
            result
        };
        let left = PointerButton::Primary;
        let right = PointerButton::Secondary;
        assert_eq!(click(&mut picker, pos2(23., 101.), right), None);
        assert_eq!(click(&mut picker, pos2(23., 101.), left), Some(plain));
        assert_eq!(click(&mut picker, pos2(23., 166.), right), None);
        assert_eq!(
            click(&mut picker, pos2(23., 166.), left),
            Some(ReactionId::CustomEmoji(1))
        );
        assert_eq!(click(&mut picker, pos2(48., 18.), left), None);
        assert_eq!(picker.section, Some(key));
        assert!(!picker.search.active());
        assert_eq!(
            click(&mut picker, pos2(55., 87.), left),
            Some(ReactionId::CustomEmoji(2))
        );
        assert_eq!(click(&mut picker, pos2(18., 18.), left), None);
        assert_eq!(picker.section, None);
    }
}
