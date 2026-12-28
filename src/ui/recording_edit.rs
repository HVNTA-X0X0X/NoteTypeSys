//! Edit a recording: keep or cut a stretch, split, join, make the voice clearer and find out who is
//! speaking. Ink, captions and bookmarks stay with the sound they belong to.

use std::sync::{Arc, Mutex};

use egui::{Pos2, Rect, RichText, Sense, Ui, Vec2};
use uuid::Uuid;

use super::icons::IconKind;
use super::state::NoteSysApp;
use super::theme::{
    ACCENT_DANGER, accent_color, accent_ink, border_subtle, fill_soft, text_muted, text_secondary,
};
use super::widgets::{action_button, dropdown, group, row, segmented, settings_sheet, switch};
use crate::engine::job_pool::JobPool;
use crate::engine::recording::{self, Before, Sound};
use crate::engine::voice::{MAX_SPEAKERS, Turn};
use crate::model::document::{AudioClip, Notebook};

type Shared<T> = Arc<Mutex<Option<T>>>;

enum Done {
    Clearer(Vec<u8>),
    Voices(Vec<Turn>),
}

struct Job {
    notebook: Uuid,
    clip: Uuid,
    /// The sound the job works on. If it is another one at the end, the result is of no use.
    sound: Arc<Vec<u8>>,
    result: Shared<Result<Done, String>>,
    label: &'static str,
}

#[derive(Default)]
pub struct RecordingEdit {
    open: bool,
    clip: Option<Uuid>,
    /// The loudness of the recording along its length, and the sound it was taken from.
    shape: Shared<Vec<f32>>,
    shape_of: Option<Arc<Vec<u8>>>,
    /// The chosen stretch and the place to play from, in milliseconds.
    from: u64,
    to: u64,
    head: u64,
    dragged: Option<Grip>,
    strength: Strength,
    /// 0 stands for "find out".
    people: usize,
    job: Option<Job>,
    undo: Vec<(Uuid, Before)>,
    problem: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grip {
    From,
    To,
    Head,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Strength {
    Light,
    #[default]
    Medium,
    Strong,
}

const BARS: usize = 160;
const UNDO: usize = 10;

fn wish() -> egui::Id {
    egui::Id::unique("open_recording_edit")
}

/// Open the sheet, for the recording that was chosen last or the newest one.
pub fn open(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(wish(), Uuid::nil()));
}

pub fn open_clip(ctx: &egui::Context, clip: Uuid) {
    ctx.data_mut(|d| d.insert_temp(wish(), clip));
}

enum Act {
    Keep,
    Cut,
    Split,
    Join,
    Clearer,
    Voices,
    Undo,
    Play,
}

pub fn show(ctx: &egui::Context, app: &mut NoteSysApp) {
    if let Some(clip) = ctx.data_mut(|d| d.remove_temp::<Uuid>(wish())) {
        app.recording_edit.open = true;
        if !clip.is_nil() {
            app.recording_edit.clip = Some(clip);
        }
    }
    finish(app);
    if !app.recording_edit.open {
        return;
    }
    let Some(doc) = app.active_doc_mut() else {
        app.recording_edit.open = false;
        return;
    };
    let clips = doc.notebook.audio_clips.clone();
    let mut me = std::mem::take(&mut app.recording_edit);
    let found = clips.iter().find(|c| Some(c.id) == me.clip);
    let Some(clip) = found.or(clips.last()).cloned() else {
        app.notify("There is no recording in this notebook yet");
        return;
    };
    load(ctx, app, &mut me, &clip);
    let mut act = None;
    let out = settings_sheet(
        ctx,
        "recording_edit",
        "Edit recording",
        "Done",
        600.0,
        720.0,
        |ui| {
            body(ui, app, &mut me, &clips, &clip, &mut act);
        },
    );
    if out.done || out.cancel {
        me.open = false;
    }
    app.recording_edit = me;
    if let Some(act) = act {
        run(ctx, app, &clip, act);
    }
}

/// Take in a new or changed sound.
fn load(ctx: &egui::Context, app: &mut NoteSysApp, me: &mut RecordingEdit, clip: &AudioClip) {
    let sound = app
        .active_doc_mut()
        .and_then(|d| d.assets.files.materialize_lazy(&clip.asset_name));
    let same = match (&sound, &me.shape_of) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    if same && me.clip == Some(clip.id) {
        return;
    }
    me.clip = Some(clip.id);
    me.shape_of.clone_from(&sound);
    me.shape = Shared::default();
    (me.from, me.to, me.head) = (0, clip.duration_ms, 0);
    let Some(sound) = sound else {
        me.problem = crate::i18n::say("The recording is missing from this notebook").into();
        return;
    };
    let (out, ctx) = (Arc::clone(&me.shape), ctx.clone());
    JobPool::global().spawn_background(move || {
        let peaks = Sound::read(&sound).map_or(Vec::new(), |s| s.peaks(BARS));
        let top = peaks.iter().copied().fold(0.05_f32, f32::max);
        if let Ok(mut o) = out.lock() {
            *o = Some(peaks.into_iter().map(|p| p / top).collect());
        }
        ctx.request_repaint();
    });
}

fn clock(ms: u64) -> String {
    format!("{}:{:02}.{}", ms / 60_000, ms / 1000 % 60, ms / 100 % 10)
}

fn body(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    me: &mut RecordingEdit,
    clips: &[AudioClip],
    clip: &AudioClip,
    act: &mut Option<Act>,
) {
    if clips.len() > 1 {
        let names: Vec<(Uuid, String)> = clips
            .iter()
            .map(|c| (c.id, format!("{}  {}", c.label, clock(c.duration_ms))))
            .collect();
        let choices: Vec<(Uuid, &str)> = names.iter().map(|(i, n)| (*i, n.as_str())).collect();
        let mut id = clip.id;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::say("Recording"));
            let name = choices.iter().find(|c| c.0 == id).map_or("", |c| c.1);
            dropdown(ui, "recording_pick", name, &mut id, &choices);
        });
        if id != clip.id {
            me.clip = Some(id);
            me.shape_of = None;
        }
    } else {
        ui.label(RichText::new(&clip.label).color(text_secondary()));
    }
    ui.add_space(8.0);
    let mine = app.audio.playing_clip_id() == Some(clip.id);
    let playing = mine && app.audio.is_playing();
    if playing {
        me.head = app.audio.playback_position_ms().min(clip.duration_ms);
        crate::perf::request_repaint_after(std::time::Duration::from_millis(33));
    }
    if let Some(ms) = wave(ui, me, clip.duration_ms)
        && mine
    {
        app.audio.seek_ms(ms);
    }
    ui.add_space(8.0);
    let whole = me.from == 0 && me.to >= clip.duration_ms;
    ui.horizontal(|ui| {
        let icon = if playing {
            IconKind::Pause
        } else {
            IconKind::Play
        };
        if action_button(
            ui,
            Some(icon),
            if playing {
                crate::i18n::say("Pause")
            } else {
                crate::i18n::say("Play")
            },
            true,
        )
        .clicked()
        {
            *act = Some(Act::Play);
        }
        ui.label(RichText::new(clock(me.head)).color(text_secondary()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if whole {
                crate::i18n::say("Drag the ends to choose a part").to_owned()
            } else {
                format!("{} \u{2013} {}", clock(me.from), clock(me.to))
            };
            ui.label(RichText::new(text).size(12.5).color(text_muted()));
        });
    });
    let busy = me.job.is_some();
    group(
        ui,
        "Cut",
        "Your ink, the text and the bookmarks stay with the sound they belong to.",
        |ui| {
            ui.add_space(6.0);
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(!whole, |ui| {
                        if action_button(ui, None, crate::i18n::say("Keep only this part"), false)
                            .clicked()
                        {
                            *act = Some(Act::Keep);
                        }
                        if action_button(ui, None, crate::i18n::say("Remove this part"), false)
                            .clicked()
                        {
                            *act = Some(Act::Cut);
                        }
                    });
                    if action_button(ui, None, crate::i18n::say("Split at the line"), false)
                        .clicked()
                    {
                        *act = Some(Act::Split);
                    }
                    if clips.len() > 1
                        && action_button(ui, None, crate::i18n::say("Join all"), false).clicked()
                    {
                        *act = Some(Act::Join);
                    }
                });
            });
            ui.add_space(6.0);
        },
    );
    group(
        ui,
        "Voice",
        "Less background noise and rumble, clearer consonants, and quiet voices come closer.",
        |ui| {
            row(ui, true, crate::i18n::say("Make voices clearer"), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if action_button(ui, None, crate::i18n::say("Apply"), false).clicked() {
                        *act = Some(Act::Clearer);
                    }
                });
                segmented(
                    ui,
                    &mut me.strength,
                    &[
                        (Strength::Light, crate::i18n::say("Light")),
                        (Strength::Medium, crate::i18n::say("Medium")),
                        (Strength::Strong, crate::i18n::say("Strong")),
                    ],
                );
            });
        },
    );
    let written = app.active_doc_mut().is_some_and(|d| {
        let name = crate::engine::transcript::asset_name(clip.id);
        d.assets.files.materialize_lazy(&name).is_some()
    });
    group(
        ui,
        "Who is speaking",
        if written {
            crate::i18n::say(
                "Every line of the text gets its speaker. Voices that are alike can be mixed up, so give \
             the number of people if you know it.",
            )
        } else {
            crate::i18n::say("The recording has to be written down first.")
        },
        |ui| {
            row(ui, true, crate::i18n::say("People"), |ui| {
                if written {
                    ui.add_enabled_ui(!busy, |ui| {
                        if action_button(ui, None, crate::i18n::say("Find speakers"), false)
                            .clicked()
                        {
                            *act = Some(Act::Voices);
                        }
                    });
                    let names: Vec<(usize, String)> =
                        std::iter::once((0, crate::i18n::say("Find out").to_owned()))
                            .chain((2..=MAX_SPEAKERS).map(|n| (n, n.to_string())))
                            .collect();
                    let list: Vec<(usize, &str)> =
                        names.iter().map(|(n, s)| (*n, s.as_str())).collect();
                    let name = list.iter().find(|n| n.0 == me.people).map_or("", |n| n.1);
                    dropdown(ui, "recording_people", name, &mut me.people, &list);
                } else if let Some(share) = app.reading_share(clip.id) {
                    ui.label(crate::i18n::fill(
                        "Writing it down, {} %",
                        &[&format_args!("{:.0}", share * 100.0)],
                    ));
                } else if action_button(ui, None, crate::i18n::say("Write it down"), false)
                    .clicked()
                {
                    app.write_down_clip(clip.id, ui.ctx());
                    if app.overlays_ui.settings_open {
                        me.open = false;
                    }
                }
            });
        },
    );
    group(ui, "", "", |ui| {
        row(
            ui,
            true,
            crate::i18n::say("Show the ink as it was written while playing"),
            |ui| {
                switch(ui, &mut app.tools.note_replay_progressive);
            },
        );
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        if let Some(job) = &me.job {
            ui.spinner();
            ui.label(job.label);
        } else {
            let here = app.active_doc().map(|d| d.notebook.id);
            let last = me.undo.last().is_some_and(|u| Some(u.0) == here);
            if last
                && action_button(ui, Some(IconKind::Undo), crate::i18n::say("Undo"), false)
                    .clicked()
            {
                *act = Some(Act::Undo);
            }
        }
        if !me.problem.is_empty() {
            ui.label(RichText::new(&me.problem).color(ACCENT_DANGER));
        }
    });
}

/// The recording drawn along its length, with the ends of the stretch and the line where playing
/// starts. Returns where the line was moved to.
fn wave(ui: &mut Ui, me: &mut RecordingEdit, len: u64) -> Option<u64> {
    let len = len.max(1);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 104.0),
        Sense::click_and_drag(),
    );
    let inner = rect.shrink2(Vec2::new(12.0, 0.0));
    let x = |ms: u64| inner.left() + inner.width() * (ms.min(len) as f32 / len as f32);
    let ms = |p: Pos2| {
        (((p.x - inner.left()) / inner.width()).clamp(0.0, 1.0) as f64 * len as f64) as u64
    };
    let near = |p: Pos2| {
        let (a, b) = ((p.x - x(me.from)).abs(), (p.x - x(me.to)).abs());
        if a.min(b) > 12.0 {
            Grip::Head
        } else if a < b || (a == b && p.x < x(me.from)) {
            Grip::From
        } else {
            Grip::To
        }
    };
    if resp.drag_started() {
        me.dragged = ui.input(|i| i.pointer.press_origin()).map(near);
    } else if let Some(p) = resp.hover_pos()
        && me.dragged.is_none()
        && near(p) != Grip::Head
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let mut moved = None;
    if let Some(p) = resp.interact_pointer_pos()
        && (resp.dragged() || resp.clicked())
    {
        // At least a tenth of a second stays between the ends.
        let gap = 100.min(len);
        match me.dragged.unwrap_or(Grip::Head) {
            Grip::From => me.from = ms(p).min(me.to.saturating_sub(gap)),
            Grip::To => me.to = ms(p).max((me.from + gap).min(len)),
            Grip::Head => {
                me.head = ms(p);
                moved = Some(me.head);
            }
        }
    }
    if resp.drag_stopped() {
        me.dragged = None;
    }

    let paint = ui.painter();
    paint.rect_filled(rect, 12.0, fill_soft());
    let stretch = Rect::from_x_y_ranges(x(me.from)..=x(me.to), rect.y_range());
    paint.rect_filled(stretch, 6.0, accent_color().gamma_multiply(0.10));
    if let Ok(shape) = me.shape.lock()
        && let Some(peaks) = shape.as_ref()
    {
        let step = inner.width() / peaks.len().max(1) as f32;
        for (i, p) in peaks.iter().enumerate() {
            let c = Pos2::new(inner.left() + (i as f32 + 0.5) * step, rect.center().y);
            let h = (p * (rect.height() - 28.0)).max(2.0);
            let on = (stretch.left()..=stretch.right()).contains(&c.x);
            let color = if on { accent_ink() } else { text_muted() };
            let bar = Rect::from_center_size(c, Vec2::new((step * 0.6).max(1.0), h));
            paint.rect_filled(bar, 1.5, color);
        }
    }
    for at in [x(me.from), x(me.to)] {
        let bar = Rect::from_center_size(Pos2::new(at, rect.center().y), Vec2::new(6.0, 40.0));
        paint.rect_filled(bar, 3.0, accent_color());
        paint.rect_stroke(
            bar,
            3.0,
            egui::Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Outside,
        );
    }
    let pen = egui::Stroke::new(2.0_f32, ACCENT_DANGER);
    paint.vline(x(me.head), rect.y_range().shrink(6.0), pen);
    moved
}

fn run(ctx: &egui::Context, app: &mut NoteSysApp, clip: &AudioClip, act: Act) {
    let (from, to, head) = {
        let me = &mut app.recording_edit;
        me.problem.clear();
        (me.from, me.to, me.head)
    };
    if let Act::Play = act {
        if app.audio.playing_clip_id() == Some(clip.id)
            && app.audio.playback_position_ms() + 50 < clip.duration_ms
        {
            app.audio.toggle_pause();
            return;
        }
        let at = if head + 50 >= clip.duration_ms {
            from
        } else {
            head
        };
        let sound = app
            .active_doc_mut()
            .and_then(|d| d.assets.files.materialize_lazy(&clip.asset_name));
        if let Some(sound) = sound
            && let Err(e) = app.audio.play_wav_bytes(clip.id, &sound, at)
        {
            app.recording_edit.problem = e;
        }
        return;
    }
    let strength = match app.recording_edit.strength {
        Strength::Light => 0.4,
        Strength::Medium => 0.7,
        Strength::Strong => 1.0,
    };
    let people = Some(app.recording_edit.people).filter(|p| *p > 0);
    match act {
        Act::Clearer => start(
            ctx,
            app,
            clip,
            crate::i18n::say("Making voices clearer"),
            move |wav| recording::clearer(wav, strength).map(Done::Clearer),
        ),
        Act::Voices => start(
            ctx,
            app,
            clip,
            crate::i18n::say("Listening for the speakers"),
            move |wav| recording::turns(wav, people).map(Done::Voices),
        ),
        Act::Undo => {
            app.audio.stop_playback();
            if let Some((id, before)) = app.recording_edit.undo.pop()
                && let Some(doc) = app.open_docs.iter_mut().find(|d| d.notebook.id == id)
            {
                before.restore(&mut doc.notebook, &mut doc.assets.files);
                doc.dirty = true;
            }
        }
        Act::Keep => edit(app, |nb, files| {
            recording::keep(nb, files, clip.id, from..to)
        }),
        Act::Cut => edit(app, |nb, files| {
            recording::cut(nb, files, clip.id, from..to)
        }),
        Act::Split => edit(app, |nb, files| {
            recording::split(nb, files, clip.id, head).map(|r| r.0)
        }),
        Act::Join => edit(app, recording::join),
        Act::Play => {}
    }
}

fn edit(
    app: &mut NoteSysApp,
    f: impl FnOnce(&mut Notebook, &mut crate::model::archive::AssetMap) -> Result<Before, String>,
) {
    // The sound that is playing would no longer fit its times.
    app.audio.stop_playback();
    let Some(doc) = app.active_doc_mut() else {
        return;
    };
    let id = doc.notebook.id;
    match f(&mut doc.notebook, &mut doc.assets.files) {
        Ok(before) => {
            doc.dirty = true;
            remember(&mut app.recording_edit, id, before);
        }
        Err(e) => app.recording_edit.problem = crate::i18n::heard(&e).into_owned(),
    }
}

fn remember(me: &mut RecordingEdit, notebook: Uuid, before: Before) {
    if me.undo.len() == UNDO {
        me.undo.remove(0);
    }
    me.undo.push((notebook, before));
}

fn start(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    clip: &AudioClip,
    label: &'static str,
    work: impl FnOnce(&[u8]) -> Result<Done, String> + Send + 'static,
) {
    let Some(doc) = app.active_doc_mut() else {
        return;
    };
    let notebook = doc.notebook.id;
    let Some(sound) = doc.assets.files.materialize_lazy(&clip.asset_name) else {
        return;
    };
    let result = Shared::default();
    let (out, ctx, wav) = (Arc::clone(&result), ctx.clone(), Arc::clone(&sound));
    JobPool::global().spawn_background(move || {
        let done = work(&wav);
        if let Ok(mut o) = out.lock() {
            *o = Some(done);
        }
        ctx.request_repaint();
    });
    app.recording_edit.job = Some(Job {
        notebook,
        clip: clip.id,
        sound,
        result,
        label,
    });
}

/// Take over what a job in the background has made.
fn finish(app: &mut NoteSysApp) {
    let ready = app.recording_edit.job.as_ref().is_some_and(|j| {
        let done = j.result.lock();
        done.is_ok_and(|r| r.is_some())
    });
    if !ready {
        return;
    }
    let Some(job) = app.recording_edit.job.take() else {
        return;
    };
    let Some(result) = job.result.lock().ok().and_then(|mut r| r.take()) else {
        return;
    };
    let Some(doc) = app
        .open_docs
        .iter_mut()
        .find(|d| d.notebook.id == job.notebook)
    else {
        return;
    };
    let files = &mut doc.assets.files;
    let clip = doc.notebook.audio_clips.iter().find(|c| c.id == job.clip);
    let same = clip
        .and_then(|c| files.get_arc(&c.asset_name))
        .is_some_and(|now| Arc::ptr_eq(now, &job.sound));
    if !same {
        app.recording_edit.problem =
            crate::i18n::say("The recording has changed in the meantime").into();
        return;
    }
    match result {
        Ok(Done::Clearer(wav)) => {
            match recording::replace(&mut doc.notebook, files, job.clip, wav) {
                Ok(before) => {
                    doc.dirty = true;
                    if app.audio.playing_clip_id() == Some(job.clip) {
                        app.audio.stop_playback();
                    }
                    remember(&mut app.recording_edit, job.notebook, before);
                    app.notify("The voices are clearer now");
                }
                Err(e) => app.recording_edit.problem = crate::i18n::heard(&e).into_owned(),
            }
        }
        Ok(Done::Voices(turns)) => {
            let Some(cues) = recording::cues(files, job.clip) else {
                return;
            };
            let named = recording::name_speakers(&cues, &turns);
            if let Err(e) = recording::set_cues(files, job.clip, &named) {
                app.recording_edit.problem = e;
                return;
            }
            doc.notebook.touch();
            doc.dirty = true;
            let n = turns.iter().map(|t| t.speaker + 1).max().unwrap_or(0);
            app.notify(match n {
                0 => crate::i18n::say("Nobody could be heard").to_owned(),
                1 => crate::i18n::say("One speaker").to_owned(),
                n => crate::i18n::fill("{n} speakers. Give them names above the text.", &[&n]),
            });
        }
        Err(e) => app.recording_edit.problem = crate::i18n::heard(&e).into_owned(),
    }
}
