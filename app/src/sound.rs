//! 알림 사운드 — 번들 WAV(akx/Notifications, CC0) 재생.
//!
//! 파일은 바이너리에 포함(`include_bytes!`)하고 첫 재생 때 캐시 폴더에 풀어
//! OS 플레이어로 재생한다(macOS `afplay`, Windows PowerShell SoundPlayer).
//! 인자는 배열로만 넘긴다(셸 문자열 없음). 재생은 비동기(spawn) — 알림
//! 발화 스레드를 막지 않는다.

use std::process::Command;
use std::sync::Mutex;

/// (id, 표기, 데이터). id는 settings `alertSound` 값.
pub const SOUNDS: [(&str, &str, &[u8]); 10] = [
    ("polite", "공손한 벨", include_bytes!("../assets/sounds/Polite.wav")),
    ("glass", "유리잔", include_bytes!("../assets/sounds/Glass.wav")),
    ("chord", "화음", include_bytes!("../assets/sounds/Chord.wav")),
    ("calm", "잔잔함", include_bytes!("../assets/sounds/Calm.wav")),
    ("glisten", "반짝임", include_bytes!("../assets/sounds/Glisten.wav")),
    ("whistle", "휘파람", include_bytes!("../assets/sounds/Whistleronic.wav")),
    ("beeper", "삐삐", include_bytes!("../assets/sounds/Beeper.wav")),
    ("alarmed", "경보", include_bytes!("../assets/sounds/Alarmed.wav")),
    ("sharp", "짧은 톡", include_bytes!("../assets/sounds/Sharp.wav")),
    ("taptap", "톡톡", include_bytes!("../assets/sounds/Taptap.wav")),
];

/// 설정 선택지 — (id, 표기). `default`=시스템 기본, `none`=무음.
pub fn options() -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("default", "시스템 기본"), ("none", "무음")];
    v.extend(SOUNDS.iter().map(|(id, name, _)| (*id, *name)));
    v
}

static CURRENT: Mutex<Option<String>> = Mutex::new(None);
static LAST_PLAYED: Mutex<Option<String>> = Mutex::new(None);

/// 설정값 반영(하이드레이트·저장 시).
pub fn set_current(id: &str) {
    if let Ok(mut g) = CURRENT.lock() {
        *g = Some(id.to_string());
    }
}

/// 알림 발화 시 현재 사운드 재생.
pub fn play_current() {
    let id = CURRENT.lock().ok().and_then(|g| g.clone()).unwrap_or_else(|| "default".into());
    play(&id);
}

#[cfg_attr(not(feature = "uitest"), allow(dead_code))]
pub fn last_played() -> Option<String> {
    LAST_PLAYED.lock().ok().and_then(|g| g.clone())
}

/// id 재생. 알 수 없는 id는 시스템 기본. 실패는 로그만.
pub fn play(id: &str) {
    if let Ok(mut g) = LAST_PLAYED.lock() {
        *g = Some(id.to_string());
    }
    if id == "none" || cfg!(feature = "uitest") {
        return; // 무음 / 검증 빌드(스피커 미사용)
    }
    let path = match SOUNDS.iter().find(|(sid, _, _)| *sid == id) {
        Some((sid, _, data)) => match cached(sid, data) {
            Ok(p) => p,
            Err(e) => {
                crate::context::log(&format!("SOUND_CACHE_ERR {e}"));
                return;
            }
        },
        None => system_default(),
    };
    #[cfg(target_os = "macos")]
    let r = Command::new("afplay").arg(&path).spawn();
    #[cfg(windows)]
    let r = Command::new("powershell")
        .args(["-NoProfile", "-Command", "(New-Object Media.SoundPlayer $args[0]).PlaySync()"])
        .arg(&path)
        .spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let r = Command::new("paplay").arg(&path).spawn();
    if let Err(e) = r {
        crate::context::log(&format!("SOUND_PLAY_ERR {e}"));
    }
}

fn cached(id: &str, data: &[u8]) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join("calendar-sounds");
    std::fs::create_dir_all(&dir)?;
    let p = dir.join(format!("{id}.wav"));
    if std::fs::metadata(&p).map(|m| m.len() as usize) .ok() != Some(data.len()) {
        std::fs::write(&p, data)?;
    }
    Ok(p)
}

fn system_default() -> std::path::PathBuf {
    #[cfg(target_os = "macos")]
    return "/System/Library/Sounds/Glass.aiff".into();
    #[cfg(windows)]
    return r"C:\Windows\Media\Windows Notify Calendar.wav".into();
    #[allow(unreachable_code)]
    "/usr/share/sounds/freedesktop/stereo/message.oga".into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn bundled_sounds_are_wav() {
        for (id, _, data) in super::SOUNDS {
            assert!(data.len() > 1000 && &data[..4] == b"RIFF" && &data[8..12] == b"WAVE", "{id}");
        }
        let ids: Vec<_> = super::options().into_iter().map(|o| o.0).collect();
        assert_eq!(&ids[..2], ["default", "none"]);
        assert_eq!(ids.len(), 12);
    }
}
