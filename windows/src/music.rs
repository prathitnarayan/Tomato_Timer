// Reads and controls Spotify and Apple Music through the Windows media controls
// (the same ones the volume pop-up uses). It never launches a player by itself.
use base64::Engine;
use serde_json::{json, Value};
use windows::core::Result;
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

type Session = GlobalSystemMediaTransportControlsSession;
// The page's name, what the media session id contains, and the program's name.
const PLAYERS: &[(&str, &str, &str)] = &[("Spotify", "spotify", "spotify.exe"), ("Music", "applemusic", "applemusic.exe")];

#[derive(Default)]
pub struct Music {
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
    art_song: String,
    art: String,
}

impl Music {
    fn sessions(&mut self) -> Result<Vec<(&'static str, Session)>> {
        if self.manager.is_none() {
            self.manager = Some(GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?);
        }
        let mut found = vec![];
        for session in self.manager.as_ref().unwrap().GetSessions()? {
            let id = session.SourceAppUserModelId()?.to_string().to_lowercase();
            if let Some(p) = PLAYERS.iter().find(|p| id.contains(p.1)) {
                found.push((p.0, session));
            }
        }
        Ok(found)
    }

    pub fn read(&mut self) -> Value {
        let sessions = self.sessions().unwrap_or_default();
        let mut running = open_players();
        for (app, _) in &sessions {
            if !running.contains(app) {
                running.push(app);
            }
        }
        let players: Vec<Value> = sessions.iter().filter_map(|(app, s)| self.song(app, s).ok()).collect();
        json!({ "running": running, "players": players, "denied": [] })
    }

    fn song(&mut self, app: &str, session: &Session) -> Result<Value> {
        let info = session.TryGetMediaPropertiesAsync()?.join()?;
        let (title, artist) = (info.Title()?.to_string(), info.Artist()?.to_string());
        let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let time = session.GetTimelineProperties()?;
        let seconds = |t: i64| t as f64 / 1e7;
        let mut position = seconds(time.Position()?.Duration);
        if playing {
            // Players report the position only now and then, so add the time since.
            let now = unsafe { GetSystemTimeAsFileTime() };
            let now = ((now.dwHighDateTime as i64) << 32) | now.dwLowDateTime as i64;
            let since = seconds(now - time.LastUpdatedTime()?.UniversalTime);
            if (0.0..36000.0).contains(&since) {
                position += since;
            }
        }
        let song = format!("{app}{title}{artist}");
        if song != self.art_song || self.art.is_empty() {
            self.art = picture(&info).unwrap_or_default();
            self.art_song = song;
        }
        Ok(json!({
            "app": app, "state": if playing { "playing" } else { "paused" }, "title": title, "artist": artist,
            "art": self.art, "duration": seconds(time.EndTime()?.Duration), "position": position,
        }))
    }

    pub fn command(&mut self, app: &str, action: &str) -> Result<()> {
        for (name, s) in self.sessions()? {
            if name == app {
                match action {
                    "playpause" => s.TryTogglePlayPauseAsync()?.join()?,
                    "play" => s.TryPlayAsync()?.join()?,
                    "pause" => s.TryPauseAsync()?.join()?,
                    "next track" => s.TrySkipNextAsync()?.join()?,
                    "previous track" => s.TrySkipPreviousAsync()?.join()?,
                    _ => false,
                };
                break;
            }
        }
        Ok(())
    }
}

fn picture(info: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Result<String> {
    let stream = info.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    if size == 0 || size > 4_000_000 {
        return Ok(String::new());
    }
    let reader = DataReader::CreateDataReader(&stream)?;
    reader.LoadAsync(size as u32)?.join()?;
    let mut bytes = vec![0u8; reader.UnconsumedBufferLength()? as usize];
    reader.ReadBytes(&mut bytes)?;
    let kind = if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) { "png" } else { "jpeg" };
    Ok(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn open_players() -> Vec<&'static str> {
    let mut found = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
            if let Some(p) = PLAYERS.iter().find(|p| p.2 == name) {
                if !found.contains(&p.0) {
                    found.push(p.0);
                }
            }
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
    }
    found
}

pub fn open(bundle: &str) -> bool {
    match bundle {
        "com.spotify.client" => crate::system::open("spotify:"),
        "com.apple.Music" => crate::system::open(r"shell:AppsFolder\AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"),
        _ => false,
    }
}
