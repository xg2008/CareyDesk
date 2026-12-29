//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use smooth_core::lyrics::{clean_track_query, TrackQuery};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub rate: f64,
    pub stopped: bool,
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// How many apps offer something to play.
    pub sources: usize,
}
impl Track {
    pub fn lyrics_query(&self) -> TrackQuery {
        clean_track_query(&self.app, &self.title, &self.artist, self.duration)
    }

    /// Stable across timeline, cover and playback-state notifications.
    pub fn song_key(&self) -> String {
        self.lyrics_query().cache_key
    }

    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() * self.rate } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && self.rate == o.rate
            && self.stopped == o.stopped
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek, self.sources)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek, o.sources)
            && (self.now() - o.now()).abs() < 0.25
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Speed,
    Next,
    Prev,
    Seek(f64),
    /// Follow the next app that has something to play.
    Other,
    Players,
    Preview(u64, Button),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

const TICKS: f64 = 1e7;

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = r.OpenReadAsync().ok()?.join().ok()?;
    let n = s.Size().ok()?;
    if n == 0 || n > 20_000_000 {
        return None;
    }
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    rd.LoadAsync(n as u32).ok()?.join().ok()?;
    let mut b = vec![0u8; n as usize];
    rd.ReadBytes(&mut b).ok()?;
    image::decode(&b, 400).ok()
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

#[derive(Default)]
struct Song {
    title: String,
    artist: String,
    cover: Option<Arc<Pixels>>,
    timeline: Option<(i64, i64, i64)>,
    stale: bool,
}

impl Song {
    fn update(&mut self, title: String, artist: String, image: Option<Pixels>) {
        if title.trim().is_empty() {
            return;
        }
        if self.title != title || self.artist != artist {
            self.stale |= self.timeline.is_some() && self.title != title;
            self.title = title;
            self.artist = artist;
            self.cover = image.map(Arc::new);
        } else if image.is_some() && self.cover.as_deref() != image.as_ref() {
            self.cover = image.map(Arc::new);
        }
    }

    // Some SMTC providers publish the new title with the previous song's entire
    // timeline. Don't send that duration to lyric matching while waiting for it.
    fn fresh(&mut self, stamp: i64, position: i64, duration: i64) -> bool {
        let current = (stamp, position, duration);
        if self.timeline != Some(current) {
            self.stale = false;
        }
        self.timeline = Some(current);
        !self.stale
    }
}

fn read(s: &Session, song: &mut Song, sources: usize) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let status = i.PlaybackStatus()?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let stopped = matches!(status, GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped | GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed);
    let rate = i.PlaybackRate().and_then(|r| r.Value()).ok().filter(|v| v.is_finite() && *v > 0.).unwrap_or(1.);
    let length = t.EndTime()?.Duration.saturating_sub(t.StartTime()?.Duration);
    let ticks = t.Position()?.Duration;
    let updated = t.LastUpdatedTime()?.UniversalTime;
    let fresh = song.fresh(updated, ticks, length);
    let end = if fresh { length as f64 / TICKS } else { 0.0 };
    // The position is as old as its timestamp says.
    let stamp = updated as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        rate,
        stopped,
        app: s.SourceAppUserModelId()?.to_string(),
        title: song.title.clone(),
        artist: song.artist.clone(),
        cover: song.cover.clone(),
        playing,
        position: if fresh { (ticks as f64 / TICKS + age * rate).max(0.0) } else { 0.0 },
        duration: end.max(0.0),
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
        sources,
    })
}

fn next_rate(rate: f64) -> f64 {
    [0.75, 1., 1.25, 1.5, 2.].into_iter().find(|r| *r > rate + 0.001).unwrap_or(0.75)
}
pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
    start_with_feedback(post, post_players, Arc::new(|_| {}))
}
pub fn start_with_feedback(post: Post<Option<Track>>, post_players: Post<Vec<Player>>, feedback: Post<Option<f64>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Ok(m) = Manager::RequestAsync().and_then(|a| a.join()) else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let mut watch: Option<Watch> = None;
        let mut picked: Option<String> = None;
        let mut song = Song::default();
        let mut retries = Vec::new();
        let mut retry = false;
        let mut last: Option<Track> = None;
        let mut cmd = Cmd::Sessions;
        let mut transports = Vec::new();
        let mut players = Vec::new();
        let mut sequence = 0;
        let mut all: Vec<Session> = vec![];
        loop {
            if cmd == Cmd::Sessions {
                all = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                // A stale preview click must never control a replacement session.
                transports = all
                    .iter()
                    .filter_map(|s| {
                        sequence += 1;
                        Transport::new(sequence, s.clone(), &own).ok()
                    })
                    .collect();
            }
            if let Cmd::Preview(key, button) = cmd {
                if let Some(p) = transports.iter().find(|p| p.key == key) {
                    let _ = p.press(button);
                }
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Players) {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let name = |s: &Session| s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            if cmd == Cmd::Other && all.len() > 1 {
                let at = watch.as_ref().and_then(|w| all.iter().position(|s| name(s) == name(&w.session))).unwrap_or(0);
                picked = Some(name(&all[(at + 1) % all.len()]));
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Other) || watch.is_none() {
                let chosen = picked.as_ref().and_then(|p| all.iter().find(|s| name(s) == *p).cloned()).or_else(|| m.GetCurrentSession().ok());
                let same = matches!((&watch, &chosen), (Some(w), Some(c)) if w.session == *c);
                if !same {
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    song = Song::default();
                    retries.clear();
                    cmd = Cmd::Song;
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                let _ = match cmd {
                    Cmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Cmd::Speed => {
                        let rate = next_rate(s.GetPlaybackInfo().and_then(|p| p.PlaybackRate()).and_then(|r| r.Value()).unwrap_or(1.));
                        let session = s.clone();
                        let done = feedback.clone();
                        let tx = own.clone();
                        crate::util::thread("playback-rate", move || {
                            let accepted = session.GetPlaybackInfo().and_then(|i| i.Controls()).and_then(|c| c.IsPlaybackRateEnabled()).unwrap_or(false)
                                && session.TryChangePlaybackRateAsync(rate).and_then(|op| op.join()).unwrap_or(false);
                            done(accepted.then_some(rate));
                            let _ = tx.send(Cmd::Changed);
                        });
                        Ok(())
                    }
                    Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                    Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                    Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t * TICKS) as i64).map(|_| ()),
                    _ => Ok(()),
                };
                if cmd == Cmd::Song {
                    // A bounded re-read catches late thumbnails/timelines even if
                    // the app sends no second event. Never block transport commands.
                    if !retry {
                        let now = Instant::now();
                        retries = [3500, 1200, 250].map(|ms| now + Duration::from_millis(ms)).to_vec();
                    }
                    if let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) {
                        let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                        let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                        let new = p.Thumbnail().ok().and_then(|t| cover(&t));
                        if title.trim().is_empty() && retry && retries.is_empty() {
                            song = Song::default();
                        } else {
                            song.update(title, artist, new);
                        }
                    }
                    if retry && retries.is_empty() {
                        // A seek or timeline event can also arrive *before* the
                        // new metadata. Never suppress an unchanged snapshot forever.
                        song.stale = false;
                    }
                }
            } else {
                song = Default::default();
            }
            let now = watch.as_ref().and_then(|w| read(&w.session, &mut song, all.len()).ok()).filter(|t| !t.title.is_empty());
            if now != last {
                last = now.clone();
                post(now);
            }
            retry = false;
            cmd = if let Some(&deadline) = retries.last() {
                match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        retries.pop();
                        retry = true;
                        Cmd::Song
                    }
                }
            } else {
                match rx.recv() {
                    Ok(c) => c,
                    Err(_) => break,
                }
            };
            // Players announce every change several times over.
            while cmd == Cmd::Changed {
                match rx.try_recv() {
                    Ok(c) => cmd = c,
                    Err(_) => break,
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speed_cycle() {
        assert_eq!([0.75, 1., 1.25, 1.5, 2.].map(next_rate), [1., 1.25, 1.5, 2., 0.75]);
    }
    #[test]
    fn late_timeline_and_cover() {
        let mut song = Song::default();
        let image = Pixels { w: 1, h: 1, bgra: vec![0, 0, 0, 255] };
        song.update("A".into(), "artist".into(), Some(image.clone()));
        assert!(song.fresh(10, 55, 180));
        song.update("B".into(), "artist".into(), None);
        assert!(song.cover.is_none());
        assert!(!song.fresh(10, 55, 180));
        song.update("B".into(), "artist".into(), Some(image.clone()));
        assert!(song.fresh(11, 0, 210));
        let cover = song.cover.clone().unwrap();
        song.update("B".into(), "artist".into(), None);
        assert!(Arc::ptr_eq(&cover, song.cover.as_ref().unwrap()));
        song.update("B".into(), "artist".into(), Some(image));
        assert!(Arc::ptr_eq(&cover, song.cover.as_ref().unwrap()));
    }
    #[test]
    fn late_duration_changes_track_but_not_lyrics_key() {
        let mut track = Track {
            rate: 1.,
            stopped: false,
            app: "SodaMusic".into(),
            title: "Demo - 甲 - 汽水音乐".into(),
            artist: String::new(),
            cover: None,
            playing: false,
            position: 0.0,
            duration: 0.0,
            at: Instant::now(),
            can_next: false,
            can_prev: false,
            can_seek: false,
            sources: 1,
        };
        let first = track.clone();
        track.duration = 180.0;
        assert_ne!(track, first);
        assert!(track.lyrics_query().is_qishui);
        assert_eq!(track.song_key(), first.song_key());
        track.app = "QQMusic".into();
        track.title = "Demo".into();
        track.artist = "甲".into();
        assert_eq!(track.song_key(), first.song_key());
    }
}
