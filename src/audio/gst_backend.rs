// SPDX-FileCopyrightText: 2022  Emmanuele Bassi
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};

use async_channel::Sender;
use glib::clone;
use gst::prelude::*;
use gtk::glib;
use log::{debug, error, warn};

use crate::audio::{PlaybackAction, ReplayGainMode, SeekDirection};

#[derive(Debug)]
pub struct GstBackend {
    sender: Sender<PlaybackAction>,
    gst_player: gst_play::Play,
    gst_signals: gst_play::PlaySignalAdapter,
    replaygain_available: bool,
    scaletempo_available: bool,
    eq_available: bool,
    timestretch: RefCell<Option<gst::Element>>,
    equalizer: RefCell<Option<gst::Element>>,
    eq_enabled: Cell<bool>,
    eq_bands: RefCell<[f64; 10]>,
    rate: Cell<f64>,
    replaygain_mode: Cell<ReplayGainMode>,
    smooth_transition: Cell<bool>,
    target_linear_volume: Cell<f64>,
    fade_source: RefCell<Option<glib::SourceId>>,
}

fn send_update_position(sender: &Sender<PlaybackAction>, clock: gst::ClockTime, notify: bool) {
    let pos = clock.seconds();
    if let Err(e) = sender.send_blocking(PlaybackAction::UpdatePosition(pos, notify)) {
        error!("Failed to send UpdatePosition({pos}): {e}");
    }
}

fn apply_eq_settings(eq: &gst::Element, enabled: bool, bands: &[f64; 10]) {
    for (i, gain) in bands.iter().enumerate() {
        let prop = format!("band{i}");
        let val = if enabled { gain.clamp(-24.0, 12.0) } else { 0.0 };
        eq.set_property(&prop, val);
    }
}

fn set_timestretch_tempo(element: &gst::Element, rate: f64) {
    if let Some(pspec) = element.find_property("tempo") {
        if pspec.value_type() == glib::Type::F32 {
            element.set_property("tempo", rate as f32);
        } else {
            element.set_property("tempo", rate);
        }
    }
}

fn create_timestretch_element(rate: f64, prefer_scaletempo: bool) -> (Option<gst::Element>, bool) {
    if prefer_scaletempo {
        if let Ok(scaletempo) = gst::ElementFactory::make_with_name("scaletempo", Some("scaletempo"))
        {
            debug!("Using 'scaletempo' element for pitch-preserving playback rate");
            return (Some(scaletempo), true);
        }
    }

    if let Ok(pitch) = gst::ElementFactory::make_with_name("pitch", Some("timestretch")) {
        pitch.set_property("pitch", 1.0f32);
        set_timestretch_tempo(&pitch, rate);
        debug!(
            "Using SoundTouch 'pitch' element for timestretch (tempo={})",
            rate
        );
        return (Some(pitch), false);
    }

    if let Ok(stretch) =
        gst::ElementFactory::make_with_name("audiotimestretch", Some("timestretch"))
    {
        set_timestretch_tempo(&stretch, rate);
        debug!(
            "Using 'audiotimestretch' element for timestretch (tempo={})",
            rate
        );
        return (Some(stretch), false);
    }

    (None, false)
}

fn build_audio_filter(
    replaygain: ReplayGainMode,
    replaygain_available: bool,
    scaletempo_available: bool,
    eq_available: bool,
    eq_enabled: bool,
    eq_bands: &[f64; 10],
    rate: f64,
) -> (gst::Element, Option<gst::Element>, Option<gst::Element>, bool) {
    let (timestretch, uses_segment_rate) = create_timestretch_element(rate, scaletempo_available);
    let use_rg = replaygain_available && !matches!(replaygain, ReplayGainMode::Off);

    let mut elements: Vec<gst::Element> = Vec::new();
    if let Some(ref ts) = timestretch {
        elements.push(ts.clone());
    }

    let equalizer = if eq_available {
        match gst::ElementFactory::make_with_name("equalizer-10bands", Some("equalizer")) {
            Ok(eq) => {
                apply_eq_settings(&eq, eq_enabled, eq_bands);
                elements.push(eq.clone());
                Some(eq)
            }
            Err(_) => None,
        }
    } else {
        None
    };

    if use_rg {
        if let (Ok(rg_volume), Ok(rg_limiter)) = (
            gst::ElementFactory::make_with_name("rgvolume", Some("rg volume")),
            gst::ElementFactory::make_with_name("rglimiter", Some("rg limiter")),
        ) {
            let album_mode = matches!(replaygain, ReplayGainMode::Album);
            rg_volume.set_property("album-mode", album_mode);
            elements.push(rg_volume);
            elements.push(rg_limiter);
        }
    }

    if elements.is_empty() {
        let identity = gst::ElementFactory::make_with_name("identity", None).unwrap();
        return (identity, None, None, false);
    }

    let filter_bin = gst::Bin::builder().name("filter bin").build();
    for el in &elements {
        if let Err(e) = filter_bin.add(el) {
            error!("Failed to add element {:?} to filter bin: {e}", el.name());
            let identity = gst::ElementFactory::make_with_name("identity", None).unwrap();
            return (identity, None, None, false);
        }
    }

    for pair in elements.windows(2) {
        if let Err(e) = pair[0].link(&pair[1]) {
            error!(
                "Failed to link {:?} -> {:?}: {e}",
                pair[0].name(),
                pair[1].name()
            );
            let identity = gst::ElementFactory::make_with_name("identity", None).unwrap();
            return (identity, None, None, false);
        }
    }

    let first = elements.first().unwrap();
    let last = elements.last().unwrap();

    if let Some(pad_sink) = first.static_pad("sink") {
        let _ = pad_sink.set_active(true);
        if let Ok(ghost_sink) = gst::GhostPad::with_target(&pad_sink) {
            let _ = filter_bin.add_pad(&ghost_sink);
        }
    }

    if let Some(pad_src) = last.static_pad("src") {
        let _ = pad_src.set_active(true);
        if let Ok(ghost_src) = gst::GhostPad::with_target(&pad_src) {
            let _ = filter_bin.add_pad(&ghost_src);
        }
    }

    let non_segment_ts = if uses_segment_rate {
        None
    } else {
        timestretch
    };
    (filter_bin.upcast(), non_segment_ts, equalizer, uses_segment_rate)
}

impl GstBackend {
    pub fn new(sender: Sender<PlaybackAction>) -> Self {
        let gst_player = gst_play::Play::default();
        let gst_signals = gst_play::PlaySignalAdapter::new(&gst_player);

        gst_player.set_video_track_enabled(false);

        let mut config = gst_player.config();
        config.set_position_update_interval(250);
        gst_player.set_config(config).unwrap();

        let replaygain_available = gst::ElementFactory::find("rgvolume").is_some()
            && gst::ElementFactory::find("rglimiter").is_some();
        let scaletempo_available = gst::ElementFactory::find("scaletempo").is_some();
        let eq_available = gst::ElementFactory::find("equalizer-10bands").is_some();

        let res = Self {
            sender,
            gst_player,
            gst_signals,
            replaygain_available,
            scaletempo_available,
            eq_available,
            timestretch: RefCell::new(None),
            equalizer: RefCell::new(None),
            eq_enabled: Cell::new(false),
            eq_bands: RefCell::new([0.0; 10]),
            rate: Cell::new(1.0),
            replaygain_mode: Cell::new(ReplayGainMode::default()),
            smooth_transition: Cell::new(false),
            target_linear_volume: Cell::new(1.0),
            fade_source: RefCell::new(None),
        };

        res.setup_signals();
        res.rebuild_audio_filter();

        if !res.scaletempo_available && res.timestretch.borrow().is_none() {
            warn!(
                "No pitch-preserving timestretch element ('scaletempo', 'pitch', or 'audiotimestretch') available; falling back to GstPlay rate"
            );
        }

        res
    }

    fn rebuild_audio_filter(&self) {
        let bands = *self.eq_bands.borrow();
        let (filter, timestretch, equalizer, _uses_segment_rate) = build_audio_filter(
            self.replaygain_mode.get(),
            self.replaygain_available,
            self.scaletempo_available,
            self.eq_available,
            self.eq_enabled.get(),
            &bands,
            self.rate.get(),
        );
        self.timestretch.replace(timestretch);
        self.equalizer.replace(equalizer);
        self.gst_player
            .pipeline()
            .set_property("audio-filter", &filter);
    }

    fn setup_signals(&self) {
        self.gst_signals.connect_warning(move |_, warn, _| {
            warn!("GStreamer warning: {}", warn);
        });

        self.gst_signals.connect_end_of_stream(clone!(
            #[strong(rename_to = sender)]
            self.sender,
            move |_| {
                if let Err(e) = sender.send_blocking(PlaybackAction::PlayNext) {
                    error!("Failed to send PlayNext: {e}");
                }
            }
        ));

        self.gst_signals.connect_position_updated(clone!(
            #[strong(rename_to = sender)]
            self.sender,
            move |_, clock| {
                if let Some(clock) = clock {
                    send_update_position(&sender, clock, false);
                }
            }
        ));

        self.gst_signals.connect_seek_done(clone!(
            #[strong(rename_to = sender)]
            self.sender,
            move |_, clock| {
                send_update_position(&sender, clock, true);
            }
        ));

        self.gst_signals.connect_volume_changed(clone!(
            #[strong(rename_to = sender)]
            self.sender,
            move |_, volume| {
                let volume = gst_audio::StreamVolume::convert_volume(
                    gst_audio::StreamVolumeFormat::Linear,
                    gst_audio::StreamVolumeFormat::Cubic,
                    volume,
                );
                if let Err(e) = sender.send_blocking(PlaybackAction::VolumeChanged(volume)) {
                    error!("Failed to send VolumeChanged({volume}): {e}");
                }
            }
        ));
    }

    pub fn set_song_uri(&self, uri: Option<&str>) {
        // FIXME: https://gitlab.freedesktop.org/gstreamer/gstreamer/-/issues/1124
        if uri.is_some() {
            self.gst_player.set_uri(uri);
            if self.timestretch.borrow().is_some() {
                // Keep GstPlay at 1.0 so pitch-preserving timestretch controls speed
                self.gst_player.set_rate(1.0);
            } else {
                // Fallback: changing the URI resets the pipeline rate, so re-apply it
                self.gst_player.set_rate(self.rate.get());
            }
        }
    }

    pub fn set_rate(&self, rate: f64) {
        self.rate.set(rate);
        debug!("Setting playback rate to: {}", rate);
        if let Some(ref ts) = *self.timestretch.borrow() {
            set_timestretch_tempo(ts, rate);
            self.gst_player.set_rate(1.0);
        } else {
            self.gst_player.set_rate(rate);
        }
    }

    pub fn seek(&self, position: u64, duration: u64, offset: u64, direction: SeekDirection) {
        let offset = gst::ClockTime::from_seconds(offset);
        let position = gst::ClockTime::from_seconds(position);
        let duration = gst::ClockTime::from_seconds(duration);

        let destination = match direction {
            SeekDirection::Backwards if position >= offset => position.checked_sub(offset),
            SeekDirection::Backwards if position < offset => Some(gst::ClockTime::from_seconds(0)),
            SeekDirection::Forward if !duration.is_zero() && position + offset <= duration => {
                position.checked_add(offset)
            }
            SeekDirection::Forward if !duration.is_zero() && position + offset > duration => {
                Some(duration)
            }
            _ => None,
        };

        if let Some(destination) = destination {
            self.gst_player.seek(destination);
        }
    }

    pub fn seek_position(&self, position: u64) {
        self.gst_player.seek(gst::ClockTime::from_seconds(position));
    }

    pub fn seek_start(&self) {
        self.gst_player.seek(gst::ClockTime::from_seconds(0));
    }

    pub fn play(&self) {
        if self.smooth_transition.get() {
            self.start_fade_in();
        }
        self.gst_player.play();
    }

    pub fn pause(&self) {
        self.cancel_fade();
        self.gst_player.pause();
    }

    pub fn stop(&self) {
        self.cancel_fade();
        self.gst_player.stop();
    }

    pub fn set_volume(&self, volume: f64) {
        self.cancel_fade();
        let linear_volume = gst_audio::StreamVolume::convert_volume(
            gst_audio::StreamVolumeFormat::Cubic,
            gst_audio::StreamVolumeFormat::Linear,
            volume,
        );
        self.target_linear_volume.set(linear_volume);
        debug!("Setting volume to: {}", &linear_volume);
        self.gst_player.set_volume(linear_volume);
    }

    fn cancel_fade(&self) {
        if let Some(src) = self.fade_source.borrow_mut().take() {
            src.remove();
            self.gst_player.set_volume(self.target_linear_volume.get());
        }
    }

    fn start_fade_in(&self) {
        self.cancel_fade();
        let target = self.target_linear_volume.get();
        if target <= 0.001 {
            return;
        }
        let steps = 10u32;
        let current = std::rc::Rc::new(Cell::new(1u32));
        self.gst_player.set_volume(target * 0.1);
        let player = self.gst_player.clone();
        let src_id = glib::timeout_add_local(std::time::Duration::from_millis(25), move || {
            let step = current.get() + 1;
            current.set(step);
            let frac = (step as f64 / steps as f64).min(1.0);
            player.set_volume(target * frac);
            if step >= steps {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        self.fade_source.replace(Some(src_id));
    }

    pub fn set_smooth_transition(&self, enabled: bool) {
        self.smooth_transition.set(enabled);
        if !enabled {
            self.cancel_fade();
        }
    }

    pub fn set_eq_enabled(&self, enabled: bool) {
        self.eq_enabled.set(enabled);
        if let Some(ref eq) = *self.equalizer.borrow() {
            apply_eq_settings(eq, enabled, &self.eq_bands.borrow());
        }
    }

    pub fn set_eq_bands(&self, bands: [f64; 10]) {
        self.eq_bands.replace(bands);
        if let Some(ref eq) = *self.equalizer.borrow() {
            apply_eq_settings(eq, self.eq_enabled.get(), &bands);
        }
    }

    pub fn set_eq_band(&self, index: usize, gain: f64) {
        if index >= 10 {
            return;
        }
        let mut bands = self.eq_bands.borrow_mut();
        bands[index] = gain.clamp(-24.0, 12.0);
        if let Some(ref eq) = *self.equalizer.borrow() {
            let val = if self.eq_enabled.get() {
                bands[index]
            } else {
                0.0
            };
            eq.set_property(&format!("band{index}"), val);
        }
    }

    pub fn eq_available(&self) -> bool {
        self.eq_available
    }

    pub fn set_replaygain(&self, replaygain: ReplayGainMode) {
        self.replaygain_mode.set(replaygain);
        self.rebuild_audio_filter();
    }

    pub fn replaygain_available(&self) -> bool {
        self.replaygain_available
    }
}
