//! Lazy, per-dialog slices equivalent to AddColorGiftTabs / AddGiftSelector.
//! A selected gift belongs to one draft, independent of the visible shelf.
use super::*;
use crate::telegram::Command;
use crate::ui::{dialog_quick::animation, language::text, power, settings_store};
use gifts::{Gift, Listing, Quote, Reply, Request, Series};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Gallery {
    catalog: Option<Vec<Series>>,
    loading: Option<Reply<Vec<Series>>>,
    error: Option<String>,
    pages: Vec<(Option<i64>, Page)>,
    checkout: Option<Checkout>,
    animation: Option<Instant>,
}

#[derive(Default)]
struct Page {
    items: Vec<Gift>,
    pending: Option<Reply<gifts::Page>>,
    offset: Option<String>,
    loaded: bool,
    error: Option<String>,
}

enum Checkout {
    Loading(Listing, Reply<Quote>),
    Review(Quote),
    Paying(Reply<gifts::Outcome>),
    Failed(String),
    Verify(String),
    Uncertain,
}

pub(super) enum Result {
    Applied,
    Topup(i64),
    Done,
}

fn request<T>(
    app: &App,
    make: impl FnOnce(oneshot::Sender<std::result::Result<T, String>>) -> Request,
) -> Reply<T> {
    let (tx, rx) = oneshot::channel();
    app.send(Command::StyleGifts {
        account: app.account.id,
        generation: app.auth_generation,
        request: make(tx),
    });
    rx
}

fn poll<T>(ui: &Ui, rx: &mut Reply<T>) -> Option<std::result::Result<T, String>> {
    match rx.try_recv() {
        Ok(result) => Some(result),
        Err(oneshot::error::TryRecvError::Closed) => Some(Err("Соединение прервано".into())),
        Err(oneshot::error::TryRecvError::Empty) => {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
            None
        }
    }
}

impl Page {
    fn fetch(&mut self, app: &App, series: Option<i64>) {
        if self.loaded || self.pending.is_some() || self.error.is_some() {
            return;
        }
        let offset = self.offset.clone().unwrap_or_default();
        self.pending = Some(request(app, |reply| Request::Gifts {
            series,
            offset,
            reply,
        }));
    }
    fn receive(&mut self, ui: &Ui) {
        if let Some(result) = self.pending.as_mut().and_then(|rx| poll(ui, rx)) {
            self.pending = None;
            match result {
                Ok(data) => {
                    let mut seen = self
                        .items
                        .iter()
                        .map(|g| g.id)
                        .collect::<std::collections::HashSet<_>>();
                    self.items
                        .extend(data.gifts.into_iter().filter(|g| seen.insert(g.id)));
                    self.loaded = data.next.is_none() || data.next == self.offset;
                    self.offset = data.next;
                }
                Err(e) => self.error = Some(e),
            }
        }
    }
}

fn count(n: i32) -> String {
    if n < 1000 {
        return n.to_string();
    }
    let (div, suffix) = if n < 1_000_000 {
        (1_000., "K")
    } else {
        (1_000_000., "M")
    };
    let value = format!("{:.1}", n as f64 / div);
    format!("{}{suffix}", value.trim_end_matches(".0").replace('.', ","))
}

pub(in crate::ui) fn ribbon(p: &egui::Painter, r: Rect, label: &str, ink: Color32) {
    let label = p.layout_no_wrap(label.to_owned(), semibold(10.), Color32::WHITE);
    let width = (label.size().x / 1.41 + 14.).clamp(38., r.width() * 0.64);
    let top = r.right_top();
    p.add(egui::Shape::convex_polygon(
        vec![
            top - vec2(width, 0.),
            top - vec2(width - 21., 0.),
            top + vec2(0., width - 21.),
            top + vec2(0., width),
        ],
        ink,
        egui::Stroke::NONE,
    ));
    let center = top + vec2(-1., 1.) * ((width - 10.5) / 2.);
    p.add(
        egui::epaint::TextShape::new(center - label.size() * 0.5, label, Color32::WHITE)
            .with_angle_and_anchor(std::f32::consts::FRAC_PI_4, Align2::CENTER_CENTER),
    );
}

pub(in crate::ui) fn gift_backdrop(
    ui: &Ui,
    r: Rect,
    colors: &[i32],
    mask: Option<&egui::TextureHandle>,
) {
    let (base, edge) = (rgb(colors[0]), rgb(colors[1]));
    let pattern = rgb(colors[2]);
    let p = ui.painter_at(r);
    p.rect_filled(r, 11., edge);
    let mut mesh = egui::Mesh::default();
    let mid = r.center();
    mesh.colored_vertex(mid, base);
    for i in 0..=40 {
        let delta = Vec2::angled(i as f32 * std::f32::consts::TAU / 40.);
        mesh.colored_vertex(mid + delta * r.size() * 0.5, edge);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    p.add(mesh);
    if let Some(mask) = mask {
        for (i, (offset, side)) in crate::ui::peer_info::cover_pattern_points()
            .into_iter()
            .enumerate()
        {
            let point = mid + offset * vec2(r.width() / 295., r.height() / 174.);
            if !r.shrink(9.).contains(point) {
                continue;
            }
            let alpha = if i < 6 { 0.32 } else { 0.21 };
            paint_icon(
                &p,
                mask,
                Rect::from_center_size(point, Vec2::splat(side * 0.55)),
                pattern.gamma_multiply(alpha),
            );
        }
    }
}

fn card(ui: &Ui, app: &mut App, r: Rect, gift: &Gift, resale: bool, selected: bool) -> bool {
    let resp = hit(ui, r, ("gift", gift.id));
    let colors = &gift.cover.light;
    let pattern = rgb(colors[2]);
    let p = ui.painter_at(r);
    let media = &mut app.emoji_panel.media;
    let animate = power::effective(ui.ctx()).emoji_panel;
    media.request_preview(&gift.pattern);
    gift_backdrop(ui, r, colors, media.background_frame(gift.pattern.doc.id()));
    let art = Rect::from_center_size(
        r.center() - vec2(0., if resale { 20. } else { 0. }),
        Vec2::splat(82f32.min(r.width() - 10.)),
    );
    media.paint_preview(
        ui,
        &gift.model,
        art,
        animate && (resp.hovered() || selected),
        Color32::WHITE,
    );
    if resale {
        let cost = gift
            .listing
            .as_ref()
            .map(|l| l.stars.to_string())
            .unwrap_or_else(|| "Мой".into());
        let pill = Rect::from_center_size(r.center_bottom() - vec2(0., 35.), vec2(64., 26.));
        p.rect_filled(pill, 13., Color32::from_white_alpha(46));
        let star =
            assets::load_adaptive_mask(ui.ctx(), "gift-price", resource!("payments/premium_emoji"));
        paint_icon(
            &p,
            &star,
            Rect::from_center_size(pill.left_center() + vec2(18., 0.), Vec2::splat(16.)),
            Color32::WHITE,
        );
        p.text(
            pill.center() + vec2(10., 0.),
            Align2::CENTER_CENTER,
            cost,
            semibold(12.),
            Color32::WHITE,
        );
        let center = r.min + vec2(14., 14.);
        p.circle_filled(center, 12., pattern);
        let mark =
            assets::load_adaptive_mask(ui.ctx(), "emoji-status-gifts", resource!("menu/unique"));
        paint_icon(
            &p,
            &mark,
            Rect::from_center_size(center, Vec2::splat(16.)),
            Color32::WHITE,
        );
    }
    let tag = if resale {
        format!("#{}", gift.number)
    } else {
        format!("1 из {}", count(gift.total))
    };
    ribbon(&p, r, &tag, pattern);
    if selected {
        p.rect_stroke(
            r.shrink(4.),
            9.,
            (2., color("boxBg")),
            egui::StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn tabs(ui: &mut Ui, app: &mut App, series: &[Series], tab: Tab, selected: &mut Option<i64>) {
    let r = space(ui, if tab == Tab::Profile { 46. } else { 40. });
    let bar = Rect::from_min_max(
        r.min + vec2(18., if tab == Tab::Profile { 12. } else { 6. }),
        r.max - vec2(12., 4.),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar));
    child.shrink_clip_rect(bar);
    egui::ScrollArea::horizontal()
        .id_salt(("gift-tabs", tab == Tab::Profile))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(5., 0.);
                for item in std::iter::once(None).chain(
                    series
                        .iter()
                        .filter(|g| tab == Tab::Profile || g.for_name)
                        .map(Some),
                ) {
                    let key = item.map(|g| g.id);
                    let active = key == *selected;
                    let title = item.map_or("Мои", |g| &g.title);
                    let fg = color(if active {
                        "windowFg"
                    } else {
                        "windowSubTextFg"
                    });
                    let g =
                        ui.painter()
                            .layout_no_wrap(text(title).into_owned(), semibold(13.), fg);
                    let w = g.size().x + if item.is_some() { 35. } else { 16. };
                    let (slot, button) = ui.allocate_exact_size(vec2(w, 30.), Sense::click());
                    if !ui.is_rect_visible(slot) {
                        continue;
                    }
                    if active || button.hovered() {
                        ui.painter().rect_filled(
                            slot.shrink2(vec2(0., 4.)),
                            11.,
                            color("windowBgOver"),
                        );
                    }
                    if let Some(series) = item {
                        let rect = Rect::from_center_size(
                            slot.left_center() + vec2(15., 0.),
                            Vec2::splat(20.),
                        );
                        app.emoji_panel.media.paint_preview(
                            ui,
                            &series.sticker,
                            rect,
                            button.hovered(),
                            Color32::WHITE,
                        );
                    }
                    ui.painter().galley(
                        slot.right_center() - vec2(g.size().x + 8., g.size().y / 2.),
                        g,
                        fg,
                    );
                    if button
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *selected = key;
                    }
                }
            });
        });
}

fn busy(ui: &mut Ui) {
    let r = space(ui, 96.);
    egui::Spinner::new().paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(24.)));
}
fn retry(ui: &mut Ui, error: &str) -> bool {
    let message = ui.painter().layout(
        error.into(),
        FontId::proportional(13.),
        color("boxTextFgError"),
        ui.available_width() - 44.,
    );
    let r = space(ui, message.size().y + 10.);
    ui.painter()
        .galley(r.min + vec2(22., 4.), message, color("boxTextFgError"));
    ui.vertical_centered(|ui| ui.link("Повторить").clicked())
        .inner
}

impl Gallery {
    #[cfg(test)]
    pub(super) fn test_owned(&mut self, gifts: Vec<Gift>) {
        self.catalog = Some(vec![Series {
            id: 6,
            title: "Gift".into(),
            for_name: true,
            sticker: crate::telegram::stickers::test_item(51),
        }]);
        self.pages = vec![(
            None,
            Page {
                items: gifts,
                loaded: true,
                ..Default::default()
            },
        )];
    }
    pub(super) fn show(&mut self, ui: &mut Ui, app: &mut App, tab: Tab, d: &mut Draft) {
        if let Some(result) = self.loading.as_mut().and_then(|rx| poll(ui, rx)) {
            self.loading = None;
            match result {
                Ok(data) => self.catalog = Some(data),
                Err(err) => self.error = Some(err),
            }
        }
        if let Some(err) = &self.error {
            if retry(ui, err) {
                self.error = None;
            }
        } else if self.catalog.is_none() && self.loading.is_none() {
            self.loading = Some(request(app, Request::Catalog));
        }
        let categories = self.catalog.as_deref().unwrap_or_default();
        tabs(ui, app, categories, tab, &mut d.series);
        if !self.pages.iter().any(|(key, _)| *key == d.series) {
            // Keep the personal collection and a few recently opened shelves.
            if self.pages.len() >= 4
                && let Some(i) = self.pages.iter().position(|p| p.0.is_some())
            {
                self.pages.remove(i);
            }
            self.pages.push((d.series, Page::default()));
        }
        let page = &mut self
            .pages
            .iter_mut()
            .find(|(key, _)| *key == d.series)
            .unwrap()
            .1;
        page.receive(ui);
        let resale = d.series.is_some();
        let height = if resale { 164. } else { 108. };
        let width = ((ui.available_width() - 42.) / 3.).max(40.);
        let mut n = 0;
        let mut row = Rect::NOTHING;
        for gift in &page.items {
            if tab == Tab::Name && gift.name.is_none() {
                continue;
            }
            if n % 3 == 0 {
                if n > 0 {
                    ui.add_space(8.);
                }
                row = space(ui, height);
            }
            let r = Rect::from_min_size(
                row.min + vec2(11. + (n % 3) as f32 * (width + 10.), 0.),
                vec2(width, height),
            );
            if ui.is_rect_visible(r)
                && card(ui, app, r, gift, resale, d.value.gift_id() == Some(gift.id))
            {
                d.choose_gift(tab, gift);
                ui.scroll_to_rect(
                    Rect::from_min_size(ui.min_rect().min, Vec2::splat(1.)),
                    Some(egui::Align::Min),
                );
            }
            n += 1;
        }
        if !page.loaded && ui.next_widget_position().y < ui.clip_rect().bottom() + 400. {
            page.fetch(app, d.series);
        }
        if let Some(e) = &page.error {
            if retry(ui, e) {
                page.error = None;
            }
        } else if page.pending.is_some() {
            busy(ui);
        } else if n == 0 && page.loaded {
            let first = categories
                .iter()
                .find(|s| tab == Tab::Profile || s.for_name);
            let r = space(ui, 262.);
            let art = Rect::from_center_size(r.center_top() + vec2(0., 94.), Vec2::splat(120.));
            if ui.is_rect_visible(art) {
                let started = self.animation.get_or_insert_with(Instant::now);
                animation::paint_asset(
                    ui.painter(),
                    include_bytes!(
                        "../../../.upstream/AyuGramDesktop/Telegram/Resources/animations/my_gifts_empty.tgs"
                    ),
                    art,
                    started.elapsed().as_secs_f64(),
                    None,
                );
            }
            let label = if resale {
                "Нет подарков в продаже"
            } else {
                "У Вас нет подарков, которые подходят\nдля оформления обложки профиля."
            };
            ui.painter().text(
                r.center_top() + vec2(0., 194.),
                Align2::CENTER_CENTER,
                text(label),
                FontId::proportional(13.),
                color("windowFg"),
            );
            if !resale && let Some(first) = first {
                let loc = ui.painter().text(
                    r.center_bottom() - vec2(0., 22.),
                    Align2::CENTER_CENTER,
                    text("Посмотреть подарки в продаже ›"),
                    FontId::proportional(13.),
                    color("windowActiveTextFg"),
                );
                let link = hit(ui, loc.expand(4.), "see-gifts");
                if link.hovered() {
                    ui.painter().hline(
                        loc.x_range(),
                        loc.bottom(),
                        (1., color("windowActiveTextFg")),
                    );
                }
                if link.clicked() {
                    d.series = Some(first.id);
                }
            }
        } else {
            ui.add_space(23.);
        }
    }

    pub(super) fn confirming(&self) -> bool {
        self.checkout.is_some()
    }
    pub(super) fn quote(&mut self, app: &mut App, listing: Listing) {
        if self.checkout.is_some() {
            return;
        }
        settings_store::balance(app);
        let rx = request(app, |reply| Request::Form {
            listing: listing.clone(),
            reply,
        });
        self.checkout = Some(Checkout::Loading(listing, rx));
    }

    pub(super) fn checkout(&mut self, root: &Ui, app: &mut App) -> Option<Result> {
        let mut step = self.checkout.take()?;
        match &mut step {
            Checkout::Loading(offer, rx) => {
                if let Some(result) = poll(root, rx) {
                    step = match result {
                        Ok(form) if form.listing == *offer => Checkout::Review(form),
                        Ok(_) => Checkout::Failed("Сведения о подарке изменились.".into()),
                        Err(e) => Checkout::Failed(e),
                    }
                }
            }
            Checkout::Paying(rx) => {
                if let Some(result) = poll(root, rx) {
                    step = match result {
                        Ok(gifts::Outcome::Paid) => {
                            settings_store::refresh_after_gift(app);
                            return Some(Result::Applied);
                        }
                        Ok(gifts::Outcome::Verify(url)) => Checkout::Verify(url),
                        Ok(gifts::Outcome::Uncertain) => Checkout::Uncertain,
                        Err(e) => Checkout::Failed(e),
                    }
                }
            }
            _ => (),
        }
        let mut submit = false;
        let mut cancel = false;
        let mut topup = None;
        let modal=join::dialog(root,"peer-color-stars").show(root.ctx(),|ui|{
            ui.set_width((root.max_rect().width()-20.).clamp(1.,364.));
            ui.spacing_mut().item_spacing=Vec2::ZERO;
            let r=space(ui,48.);
            join::heading(ui,r,"Покупка подарка");
            match &step{
                Checkout::Review(quote)=>{
                    let cost=quote.listing.stars;
                    let caption=format!("{}\n{}\n\nКупить за {cost} ⭐ и применить оформление?",quote.listing.title,app.display_text(&app.account.name));
                    appearance::divider_text(ui,&caption);
                    let low=app.store_settings.stars_available().is_some_and(|n|n<cost);
                    let label=if low{"Пополнить баланс".to_owned()}else{format!("Купить за {cost} ⭐")};
                    let r=space(ui,54.);
                    let (yes,no)=join::footer(ui,r,&label,true);
                    if yes && low{topup=Some(cost);}else{submit=yes;}
                    cancel=no;
                },
                Checkout::Loading(..)|Checkout::Paying(..)=>busy(ui),
                Checkout::Failed(error)=>{appearance::divider_text(ui,error);cancel=view::primary(ui,"Закрыть",false,true);}
                Checkout::Verify(url)=>{
                    appearance::divider_text(ui,"Для завершения покупки требуется подтверждение.");
                    if view::primary(ui,"Перейти к подтверждению",false,true){ui.ctx().open_url(egui::OpenUrl::new_tab(url));cancel=true;}
                }
                Checkout::Uncertain=>{
                    appearance::divider_text(ui,"Не удалось подтвердить платёж. Проверьте историю звёзд перед новой покупкой.");
                    cancel=view::primary(ui,"Закрыть",false,true);
                }
            }
        });
        if let Some(stars) = topup {
            return Some(Result::Topup(stars));
        }
        if !matches!(step, Checkout::Paying(_)) && (cancel || modal.should_close()) {
            return matches!(
                step,
                Checkout::Failed(_) | Checkout::Verify(_) | Checkout::Uncertain
            )
            .then_some(Result::Done);
        }
        if submit && let Checkout::Review(quote) = step {
            self.checkout = Some(Checkout::Paying(request(app, |reply| Request::Pay {
                quote,
                reply,
            })));
        } else {
            self.checkout = Some(step);
        }
        None
    }
}
