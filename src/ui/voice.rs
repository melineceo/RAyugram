pub(crate) mod notes;
pub(crate) mod player;
mod waveform;
#[cfg(windows)]
pub(crate) mod round;
use crate::ui::theme::color as palette_color;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2};

use crate::{
    app::RAyugramApp,
    media::voice::{Capture, Playback, Recording, waveform_at},
    model::MediaPreview,
    ui::{paint_icon, style::NativeIcon},
};

#[derive(Default)]
pub struct State {
    pub recording: Option<(i64, Capture)>,
    pub review: Option<Review>,
    locked: bool,
    video_mode:bool,
    held:Option<(i64,std::time::Instant)>,
    #[cfg(windows)] camera:Option<crate::media::round::Camera>,
    pub pending: Option<(i64, i32, u64)>,
    pub playing: Option<((i64, i32), Playback)>,
    queue: player::Queue,
    #[cfg(windows)]
    pub(crate) round: Option<round::Round>,
}

pub struct Review {
    pub chat_id: i64,
    recording: Recording,
    waveform: Vec<u8>,
    playback: Option<Playback>,
}

impl Review {
    pub fn new(chat_id: i64, recording: Recording) -> Self {
        let waveform = recording.display_waveform();
        Self {
            chat_id,
            recording,
            waveform,
            playback: None,
        }
    }
}

impl State {
    pub(super) fn has_draft(&self) -> bool {
        self.held.is_some() || self.review.is_some() || self.recording.is_some()
    }


    pub fn cancel_draft(&mut self) {
        self.held=None;
        #[cfg(windows)] {self.camera=None;}
        self.recording = None;
        self.review = None;
        self.locked = false;
    }

    pub fn cleanup(&mut self, selected: Option<i64>, focused: bool) {
        if self
            .recording
            .as_ref()
            .is_some_and(|(id, _)| !focused || Some(*id) != selected)
        {
            self.recording = None;
            self.locked = false;
        }
        if !focused||self.held.is_some_and(|(id,_)|Some(id)!=selected){self.held=None;}
        #[cfg(windows)] if self.recording.is_none(){self.camera=None;}
        if let Some(review) = self.review.as_mut() {
            if Some(review.chat_id) != selected {
                self.review = None;
            } else if !focused {
                review.playback = None;
            } else if let Some(playback) = review.playback.as_mut() {
                playback.finish_if_done();
            }
        }
    }

    pub fn stop_review_playback(&mut self) {
        if let Some(review) = self.review.as_mut() {
            review.playback = None;
        }
    }
}

pub(super) fn begin(ctx:&egui::Context, app:&mut RAyugramApp, chat_id:i64, round:bool,locked:bool) {
    #[cfg(not(windows))] if round {return;}
    if let Err(error)=app.start_voice(chat_id) {
        app.voice_error(error.to_string());
        return;
    }
    app.voice.held=None;
    app.voice.locked=locked;
    app.voice.video_mode=round;
    #[cfg(windows)] if round {
        match crate::media::round::Camera::open(app.settings.audio.camera.clone(),ctx){
            Ok(camera)=>app.voice.camera=Some(camera),
            Err(error)=>{app.voice.cancel_draft();app.voice_error(error.to_string());}
        }
    }
}

pub fn record_button(
    ui: &mut egui::Ui,
    app: &mut RAyugramApp,
    chat_id: i64,
    row: Rect,
    button: Rect,
) {
    let response = ui.interact(
        button,
        ui.scope_id().with(("record-voice", chat_id)),
        Sense::click_and_drag(),
    );
    let (pressed, down, position, cancelled) = ui.input(|input| {
        (
            input.pointer.button_pressed(egui::PointerButton::Primary),
            input.pointer.primary_down(),
            input.pointer.latest_pos(),
            input.key_pressed(egui::Key::Escape) || !input.focused,
        )
    });
    if app.voice.recording.is_none() && pressed && response.is_pointer_button_down_on() && !cancelled {
        app.voice.held=Some((chat_id,std::time::Instant::now()));
    }
    if let Some((id,start))=app.voice.held {
        if cancelled||id!=chat_id || position.is_none_or(|p|!button.expand(12.).contains(p)){
            app.voice.held=None;
        }else if !down{
            app.voice.held=None;
            #[cfg(windows)] {app.voice.video_mode=!app.voice.video_mode;}
        }else if start.elapsed()>=Duration::from_millis(250){
            app.voice.held=None;
            begin(ui.ctx(),app,chat_id,app.voice.video_mode,false);
        }else{
            ui.ctx().request_repaint_after(Duration::from_millis(250).saturating_sub(start.elapsed()));
        }
    }
    #[cfg(windows)]
    if let (Some((_,audio)),Some(camera))=(&app.voice.recording,&mut app.voice.camera) {
        match camera.update(ui.ctx(),audio.duration()){
            Ok(Some(id))=>{
                let size=ui.ctx().content_rect().height().min(300.)*0.8;
                let r=Rect::from_center_size(Pos2::new(row.center().x,row.top()-size*0.5-26.),Vec2::splat(size));
                let painter=ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground,egui::Id::unique("record-round")));
                super::chats::paint_rounded_texture(&painter,&id,r,egui::CornerRadius::same(128));
            }
            Ok(None)=>(),
            Err(error)=>{app.voice.cancel_draft();app.voice_error(error.to_string());}
        }
    }
    if let Some((id, capture)) = app.voice.recording.as_ref()
        && *id == chat_id
    {
        if down
            && !app.voice.locked
            && position
                .is_some_and(|point| point.y <= row.top() - 52.0 && point.x >= button.left() - 32.0)
        {
            app.voice.locked = true;
        }
        let locked = app.voice.locked;
        let should_cancel =
            !locked && position.is_none_or(|point| !row.expand(12.0).contains(point));
        let elapsed = capture.duration() as u64;
        let cancel_rect = Rect::from_center_size(row.center(), Vec2::new(100.0, row.height()));
        let cancel_clicked = locked
            && ui
                .interact(
                    cancel_rect,
                    ui.scope_id().with(("voice-cancel", chat_id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
        if cancelled || cancel_clicked || capture.failed() {
            let failed = capture.failed();
            app.voice.recording = None;
            if failed {
                app.voice_error("Запись прервана из-за ошибки микрофона".into());
            }
        } else if (locked && response.clicked())
            || (!locked && !down)
            || (app.voice.video_mode && elapsed>=60)
            || elapsed as usize >= crate::media::voice::MAX_SECONDS
        {
            if let Some((_, capture)) = app.voice.recording.take()
                && !should_cancel
            {
                match capture.finish() {
                    #[cfg(windows)]
                    Ok(recording) if app.voice.video_mode=>{
                        let Some(camera)=app.voice.camera.take() else{return};
                        match camera.finish(recording){
                            Ok(video)=>super::send_confirmation::round(app,chat_id,video),
                            Err(e)=>app.voice_error(e.to_string()),
                        }
                    }
                    Ok(recording) if locked => {
                        app.voice.review = Some(Review::new(chat_id, recording))
                    }
                    Ok(recording) => super::send_confirmation::voice(app, chat_id, recording),
                    Err(error) => app.voice_error(error.to_string()),
                }
            }
        } else {
            let painter = ui.painter();
            painter.rect_filled(row, 0.0, palette_color("windowBg"));
            painter.circle_filled(
                Pos2::new(row.left() + 22.0, row.center().y),
                5.0,
                Color32::from_rgb(237, 80, 80),
            );
            painter.text(
                Pos2::new(row.left() + 40.0, row.center().y),
                Align2::LEFT_CENTER,
                format!("{:02}:{:02}", elapsed / 60, elapsed % 60),
                FontId::proportional(13.0),
                palette_color("windowFg"),
            );
            painter.text(
                Pos2::new(row.center().x + 12.0, row.center().y),
                Align2::CENTER_CENTER,
                if should_cancel {
                    "Отпустите для отмены"
                } else if locked {
                    "Отмена"
                } else {
                    "Запись голосового"
                },
                FontId::proportional(13.0),
                palette_color("windowSubTextFg"),
            );
            if locked {
                painter.rect_filled(
                    Rect::from_center_size(button.center(), Vec2::splat(12.0)),
                    3.0,
                    palette_color("windowBgActive"),
                );
                response.on_hover_text("Остановить и прослушать");
            } else {
                let icons = icons(ui.ctx());
                let center = Pos2::new(button.center().x, row.top() - 32.0);
                let layer = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::unique("voice-lock"),
                ));
                layer.circle_filled(center, 18.0, palette_color("windowBg"));
                paint_icon(
                    &layer,
                    &icons.lock,
                    Rect::from_center_size(center, Vec2::splat(20.0)),
                    palette_color("windowSubTextFg"),
                );
                NativeIcon::Record.paint(
                    painter,
                    &app.assets,
                    button.center(),
                    palette_color("windowBgActive"),
                );
            }
            ui.ctx().request_repaint_after(Duration::from_millis(80));
            return;
        }
    }
    if app.voice.video_mode{
        let icon=super::assets::load_adaptive_mask(ui.ctx(),"input-video",super::channel_tools::resource!("chat/input_video"));
        paint_icon(ui.painter(),&icon,Rect::from_center_size(button.center(),Vec2::splat(24.)),
            palette_color(if response.hovered(){"historyComposeIconFgOver"}else{"historyComposeIconFg"}));
        response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Удерживайте для записи видеосообщения");
        return;
    }
    NativeIcon::Record.paint(
        ui.painter(),
        &app.assets,
        button.center(),
        if response.hovered() {
            palette_color("historyComposeIconFgOver")
        } else {
            palette_color("historyComposeIconFg")
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Удерживайте для записи голосового");
}

#[derive(Clone)]
struct PlayerIcons {
    play: egui::TextureHandle,
    pause: egui::TextureHandle,
    delete: egui::TextureHandle,
    lock: egui::TextureHandle,
}

fn icons(ctx: &egui::Context) -> PlayerIcons {
    let id = egui::Id::unique("voice-player-icons");
    if let Some(icons) = ctx.data(|data| data.get_temp::<PlayerIcons>(id)) {
        return icons;
    }
    macro_rules! icon {
        ($name:literal) => {
            super::assets::load_mask_for_dpr(
                ctx,
                $name,
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                    $name,
                    ".png"
                )),
                include_bytes!(concat!(
                    "../../.upstream/AyuGramDesktop/Telegram/Resources/icons/",
                    $name,
                    "@2x.png"
                )),
            )
        };
    }
    let icons = PlayerIcons {
        play: icon!("history_file_play"),
        pause: icon!("history_file_pause"),
        delete: icon!("voice_lock/recorded_delete"),
        lock: icon!("voice_lock/voice_arrow"),
    };
    ctx.data_mut(|data| data.insert_temp(id, icons.clone()));
    icons
}

pub fn review_bar(ui: &mut egui::Ui, app: &mut RAyugramApp, row: Rect, button: Rect) {
    let Some(review) = app.voice.review.as_mut() else {
        return;
    };
    let icons = icons(ui.ctx());
    let delete = Rect::from_min_size(row.min, Vec2::new(44.0, row.height()));
    let play = Rect::from_min_size(
        Pos2::new(delete.right(), row.top()),
        Vec2::new(36.0, row.height()),
    );
    let painter = ui.painter();
    painter.rect_filled(row, 0.0, palette_color("windowBg"));
    let playing = review.playback.as_ref().is_some_and(Playback::playing);
    let progress = review.playback.as_ref().map_or(0.0, Playback::progress);
    let start = play.right() + 3.0;
    let end = button.left() - 48.0;
    paint_waveform(
        painter,
        &review.waveform,
        start,
        end,
        row.center().y,
        progress,
    );
    let duration = display_seconds(review.recording.duration_seconds(), progress);
    painter.text(
        Pos2::new(button.left() - 9.0, row.center().y),
        Align2::RIGHT_CENTER,
        format!("{}:{:02}", duration / 60, duration % 60),
        FontId::proportional(12.0),
        palette_color("windowSubTextFg"),
    );
    paint_icon(
        painter,
        &icons.delete,
        Rect::from_center_size(delete.center(), Vec2::splat(24.0)),
        palette_color("menuIconFg"),
    );
    paint_icon(
        painter,
        if playing { &icons.pause } else { &icons.play },
        Rect::from_center_size(play.center(), Vec2::splat(22.0)),
        palette_color("windowBgActive"),
    );
    paint_icon(
        painter,
        &app.assets.send,
        Rect::from_center_size(button.center(), Vec2::splat(24.0)),
        palette_color("windowBgActive"),
    );
    let id = ui.scope_id().with(("voice-review", review.chat_id));
    let clicked = |rect, name, hint| {
        ui.interact(rect, id.with(name), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
    };
    if clicked(delete, "delete", "Удалить запись")
        || ui.input(|input| input.key_pressed(egui::Key::Escape))
    {
        app.voice.review = None;
    } else if clicked(button, "send", "Отправить запись") {
        if let Some(review) = app.voice.review.take() {
            super::send_confirmation::voice(app, review.chat_id, review.recording);
        }
    } else if clicked(play, "play", "Прослушать запись") {
        let result = match review.playback.as_mut() {
            Some(playback) => playback.toggle(),
            None => review
                .recording
                .playback(app.settings.audio.output.as_ref())
                .map(|playback| review.playback = Some(playback)),
        };
        if let Err(error) = result {
            app.voice_error(error.to_string());
        }
    }
    if playing {
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }
}

fn paint_waveform(
    painter: &egui::Painter,
    waveform: &[u8],
    left: f32,
    right: f32,
    center_y: f32,
    progress: f32,
) {
    let bars = ((right - left) / 3.0).floor().clamp(1.0, 100.0) as usize;
    let sample_count = waveform.len() * 8 / 5;
    for index in 0..bars {
        let sample = waveform_at(waveform, index * sample_count / bars);
        let height = 3.0 + sample * 14.0;
        let x = left + (index * 3) as f32;
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(x, center_y - height / 2.0),
                Vec2::new(2.0, height),
            ),
            1.0,
            if index as f32 / (bars as f32) < progress {
                palette_color("windowBgActive")
            } else {
                palette_color("windowSubTextFg")
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::ui) fn voice_player(
    ui: &mut egui::Ui,
    app: &RAyugramApp,
    transcribe: bool,
    key: (i64, i32),
    media: &MediaPreview,
    size: Vec2,
    outgoing: bool,
    top_minus: f32,
    radii: egui::CornerRadius,
) -> (Rect, Option<player::Action>) {
    use crate::ui::bubble::*;
    let state=&app.voice;
    let (rect, slot) = ui.allocate_exact_size(size, Sense::hover());
    let top=rect.top()-top_minus;
    let left=rect.left()+MSG_FILE_PADDING_LEFT+MSG_FILE_THUMB_SIZE+MSG_FILE_THUMB_SKIP;
    let right=rect.right()-MSG_FILE_PADDING_RIGHT-if transcribe {38.}else{0.};
    let click=rect.with_max_x(right.max(rect.left()));
    let response=ui.interact(click,slot.id.with(("voice-play",key)),Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, radii, palette_color(if outgoing {"msgOutBg"}else{"msgInBg"}));
    let (playing, progress) = state
        .playing
        .as_ref()
        .filter(|(id, _)| *id == key)
        .map_or((false, 0.0), |(_, player)| {
            (player.playing() || player.seeking().is_some(), player.progress())
        });
    let pending = state
        .pending
        .is_some_and(|(chat, message, _)| (chat, message) == key);
    #[cfg(windows)]
    let (playing, progress, pending) = round::current(app,key)
        .map_or((playing,progress,pending), |player|(player.playing || player.seeking.is_some(),player.progress(),player.waiting()));
    let active = !pending && state.active_note()==Some(key);
    let wave = Rect::from_min_max(
        Pos2::new(left,top+MSG_FILE_NAME_TOP),
        Pos2::new(right,top+MSG_FILE_PADDING_TOP+20.),
    );
    let (hover, seek, dragging) = if active {
        waveform::interact(ui,wave,slot.id.with(("voice-seek",key)))
    }else{(None,None,false)};
    let button = Pos2::new(rect.left()+MSG_FILE_PADDING_LEFT+MSG_FILE_THUMB_SIZE/2., top+MSG_FILE_PADDING_TOP+MSG_FILE_THUMB_SIZE/2.);
    let over=response.hover_pos().is_some_and(|p|p.distance(button)<=22.);
    let bg = palette_color(match (outgoing,over) {
        (true,true)=>"msgFileOutBgOver",(true,false)=>"msgFileOutBg",
        (false,true)=>"msgFileInBgOver",(false,false)=>"msgFileInBg",
    });
    painter.circle_filled(button, 22.0, bg);
    if media.round {
        #[cfg(windows)]
        let frame=round::current(app,key).and_then(round::Round::texture);
        #[cfg(not(windows))]
        let frame:Option<&egui::TextureHandle>=None;
        if let Some(texture)=frame.or_else(||app.media_content.get(&key).map(|v|v.frame_with_loop(false,false).0)){
            super::chats::paint_rounded_texture(&painter,texture,Rect::from_center_size(button,Vec2::splat(44.)),22.into());
            painter.circle_filled(button,22.,Color32::from_black_alpha(52));
        }
    }
    let loading=pending.then(||state.fraction(key,media.file_size));
    super::chats::files::song::playback_icon(ui,&painter,button,Some((playing,loading)));
    let unread=app.notes.unread(key, media);
    let shown=if !outgoing && unread && !active{1.}else{progress};
    let bars=wave.with_min_y(top+MSG_FILE_PADDING_TOP).with_max_x(right+1.);
    waveform::paint(&painter,media.voice_waveform.as_deref().unwrap_or_default(),bars,outgoing,shown,hover);
    let total=media.duration.unwrap_or_default().max(0.);
    let duration=if active {
        let position=match seek {
            Some(player::Action::Preview(x)|player::Action::Seek(x))=>x,
            _=>hover.unwrap_or(progress),
        };
        ((total*1000.*position as f64).round()/1000.) as u64
    } else { total as u64 };
    let time=painter.text(
        Pos2::new(left, top+MSG_FILE_STATUS_TOP),
        Align2::LEFT_TOP,
        if let Some((ready,total)) = state.received(key).zip(media.file_size.filter(|n| *n>0)) {
            super::chats::files::progress(ready, total)
        } else {
            super::chats::files::voice_status(media, duration, active)
        },
        FontId::proportional(13.0),
        palette_color(if outgoing{"msgOutDateFg"}else{"msgInDateFg"}),
    );
    if unread {
        painter.circle_filled(time.right_center()+egui::vec2(8.5,0.),3.5, bg);
    }
    if playing || pending {
        ui.ctx().request_repaint_after(Duration::from_millis(60));
    }
    let toggle=(!dragging && response.clicked()).then_some(player::Action::Toggle);
    (rect,seek.or(toggle))
}

fn display_seconds(total: u64, progress: f32) -> u64 {
    if 0.0 < progress && progress < 1.0 {
        (total as f32 * progress) as u64
    } else {
        total
    }
}

#[cfg(test)]
#[test]
fn changing_chat_drops_review_without_accessing_audio_devices() {
    let mut state = State {
        review: Some(Review::new(
            17,
            Recording {
                samples: vec![0; 24_000],
                rate: 48_000,
            },
        )),
        ..State::default()
    };
    state.cleanup(Some(17), false);
    assert!(state.review.is_some());
    state.cleanup(Some(18), true);
    assert!(state.review.is_none());
    assert_eq!(display_seconds(30, 0.5), 15);
}
