use super::*;
use windows::{
    core::{w, Result as WinResult},
    Win32::{
        Foundation::HWND,
        Media::MediaFoundation::*,
        System::Com::StructuredStorage::{PropVariantToInt64, PROPVARIANT},
        UI::{Input::KeyboardAndMouse::GetActiveWindow, WindowsAndMessaging::*},
    },
};
const TICKS: f64 = 10_000_000.;

struct Surface(HWND);
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
pub struct Player {
    engine: IMFPMediaPlayer,
    surface: Option<Surface>,
    bounds: [i32; 4],
    pub volume: f32,
    last_volume: f32,
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}

fn time(v: f64) -> String {
    let s = v.max(0.) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
impl Player {
    pub fn new(path: &Path, video: bool, volume: f32) -> Result<Self, String> {
        let parent = unsafe { GetActiveWindow() };
        if video && parent.0.is_null() {
            return Err("Select the File Xplorer window and try again.".into());
        }
        Self::create(path, video.then_some(parent), volume).map_err(|e| {
            format!("Windows could not play this file. Check the file and its codec. {e}")
        })
    }
    fn create(path: &Path, parent: Option<HWND>, volume: f32) -> WinResult<Self> {
        // The video renderer owns only the image area. egui draws the controls.
        unsafe {
            let surface = if let Some(hwnd) = parent {
                Some(Surface(CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    None,
                    WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
                    0,
                    0,
                    320,
                    180,
                    Some(hwnd),
                    None,
                    None,
                    None,
                )?))
            } else {
                None
            };
            let mut player = None;
            let url = ops::wide(path);
            MFPCreateMediaPlayer(
                PCWSTR(url.as_ptr()),
                false,
                MFP_CREATION_OPTIONS(0),
                None,
                surface.as_ref().map(|s| s.0),
                Some(&mut player),
            )?;
            let this = Self {
                engine: player.ok_or_else(windows::core::Error::empty)?,
                surface,
                bounds: [0; 4],
                volume,
                last_volume: 0.75,
            };
            let _ = this.engine.SetVolume(volume);
            this.engine.Play()?;
            Ok(this)
        }
    }
    fn seconds(&self, duration: bool) -> f64 {
        unsafe {
            let value = if duration {
                self.engine.GetDuration(&MFP_POSITIONTYPE_100NS)
            } else {
                self.engine.GetPosition(&MFP_POSITIONTYPE_100NS)
            };
            value
                .and_then(|v| PropVariantToInt64(&v))
                .unwrap_or(0)
                .max(0) as f64
                / TICKS
        }
    }
    fn seek(&self, seconds: f64) -> WinResult<()> {
        unsafe {
            self.engine.SetPosition(
                &MFP_POSITIONTYPE_100NS,
                &PROPVARIANT::from((seconds * TICKS) as i64),
            )
        }
    }
    fn video(&mut self, ui: &Ui, rect: Rect) {
        if let Some(s) = &self.surface {
            let scale = ui.ctx().pixels_per_point();
            let b = [rect.left(), rect.top(), rect.width(), rect.height()]
                .map(|n| (n * scale).round() as i32);
            if self.bounds != b {
                unsafe {
                    let _ = SetWindowPos(
                        s.0,
                        None,
                        b[0],
                        b[1],
                        b[2],
                        b[3],
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    let _ = self.engine.UpdateVideo();
                }
                self.bounds = b;
            }
        }
    }
    pub fn show(&mut self, ui: &mut Ui, name: &str) -> WinResult<()> {
        let playing = unsafe { self.engine.GetState()? == MFP_MEDIAPLAYER_STATE_PLAYING };
        let duration = self.seconds(true);
        let mut pos = self.seconds(false);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(125));
        let rect = ui
            .allocate_space(vec2(
                ui.available_width(),
                (ui.available_height() - 57.).max(1.),
            ))
            .1;
        if self.surface.is_some() {
            self.video(ui, rect);
        } else {
            let p = ui.painter().with_clip_rect(rect);
            p.circle_filled(rect.center() - vec2(0., 24.), 58., SEL);
            p.text(
                rect.center() - vec2(0., 24.),
                Align2::CENTER_CENTER,
                "\u{e8d6}",
                FontId::proportional(45.),
                ACC,
            );
            p.text(
                rect.center() + vec2(0., 62.),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(20.),
                FG,
            );
        }
        let mut toggle = ui.input(|i| i.key_pressed(Key::Space));
        let mut seek = None;
        let mut mute = ui.input(|i| i.key_pressed(Key::M));
        ui.horizontal_centered(|ui| {
            ui.add_space(12.);
            toggle |= icon(
                ui,
                if playing { "\u{e769}" } else { "\u{e768}" },
                "Play / pause   Space",
            );
            ui.label(time(pos));
            ui.spacing_mut().slider_width = (ui.available_width() - 235.).max(60.);
            ui.visuals_mut().selection.bg_fill = ACC;
            if ui
                .add_enabled(
                    duration > 0.,
                    Slider::new(&mut pos, 0.0..=duration)
                        .show_value(false)
                        .smart_aim(false)
                        .trailing_fill(true),
                )
                .changed()
            {
                seek = Some(pos)
            }
            ui.label(time(duration));
            ui.add_space(10.);
            mute |= icon(
                ui,
                if self.volume == 0. {
                    "\u{e74f}"
                } else {
                    "\u{e767}"
                },
                "Mute   M",
            );
            ui.spacing_mut().slider_width = 100.;
            ui.add(
                Slider::new(&mut self.volume, 0.0..=1.0)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .on_hover_text(format!("{}%", (self.volume * 100.).round()));
        });
        if mute {
            if self.volume > 0. {
                self.last_volume = self.volume;
                self.volume = 0.;
            } else {
                self.volume = self.last_volume;
            }
        }
        let jump = ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) {
                5.
            } else if i.key_pressed(Key::ArrowLeft) {
                -5.
            } else {
                0.
            }
        });
        if jump != 0. && duration > 0. {
            seek = Some((pos + jump).clamp(0., duration))
        }
        unsafe {
            if self
                .engine
                .GetVolume()
                .is_ok_and(|v| (v - self.volume).abs() > 0.001)
            {
                self.engine.SetVolume(self.volume)?;
            }
            if let Some(s) = seek {
                self.seek(s)?
            }
            if toggle {
                if playing {
                    self.engine.Pause()?
                } else {
                    if duration > 0. && pos >= duration - 0.05 {
                        self.seek(0.)?
                    }
                    self.engine.Play()?
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock() {
        assert_eq!(time(3661.9), "1:01:01");
        assert_eq!(time(18.), "0:18");
    }
    #[test]
    fn wav_decode_and_seek() {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        }
        let path = std::env::temp_dir().join(format!("xplorer-{}.wav", std::process::id()));
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(32036u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(16000u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend(32000u32.to_le_bytes());
        bytes.resize(32044, 0);
        fs::write(&path, bytes).unwrap();
        check_stream(&path, false).unwrap();
        if headless() {
            fs::remove_file(path).unwrap();
            return;
        }
        let p = Player::create(&path, None, 0.).unwrap();
        pump(600);
        assert!((p.seconds(true) - 2.).abs() < 0.05);
        assert!(p.seconds(false) > 0.);
        unsafe {
            p.engine.Pause().unwrap();
        }
        p.seek(1.).unwrap();
        drop(p);
        fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
fn headless() -> bool {
    std::env::var("XPLORER_HEADLESS").as_deref() == Ok("1")
}

// A hosted runner may have no audio endpoint or interactive video renderer.
// Exercise the Media Foundation decoders on both desktop and headless Windows.
#[cfg(test)]
fn check_stream(path: &Path, video: bool) -> WinResult<()> {
    struct Session;
    impl Drop for Session {
        fn drop(&mut self) {
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let _session = Session;
        let url = ops::wide(path);
        let reader = MFCreateSourceReaderFromURL(PCWSTR(url.as_ptr()), None)?;
        let (stream, major, format) = if video {
            (
                MF_SOURCE_READER_FIRST_VIDEO_STREAM,
                MFMediaType_Video,
                MFVideoFormat_NV12,
            )
        } else {
            (
                MF_SOURCE_READER_FIRST_AUDIO_STREAM,
                MFMediaType_Audio,
                MFAudioFormat_PCM,
            )
        };
        let stream = stream.0 as u32;
        let media = MFCreateMediaType()?;
        media.SetGUID(&MF_MT_MAJOR_TYPE, &major)?;
        media.SetGUID(&MF_MT_SUBTYPE, &format)?;
        reader.SetCurrentMediaType(stream, None, &media)?;
        let length = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
        let seconds = PropVariantToInt64(&length)? as f64 / TICKS;
        if video {
            assert!(seconds >= 2.99);
            let size = reader
                .GetCurrentMediaType(stream)?
                .GetUINT64(&MF_MT_FRAME_SIZE)?;
            assert_eq!((size >> 32, size as u32), (320, 180));
        } else {
            assert!((seconds - 2.).abs() < 0.05);
        }
        let read = || -> WinResult<i64> {
            for _ in 0..10 {
                let (mut flags, mut timestamp, mut sample) = (0, 0, None);
                reader.ReadSample(
                    stream,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp),
                    Some(&mut sample),
                )?;
                if let Some(sample) = sample {
                    assert!(sample.GetTotalLength()? > 0);
                    return Ok(timestamp);
                }
            }
            panic!("No decoded sample from {}", path.display());
        };
        let first = read()?;
        assert!(read()? > first);
        // Seeking backwards to zero is deterministic even with sparse video keyframes.
        reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &PROPVARIANT::from(0_i64))?;
        assert_eq!(read()?, first);
    }
    Ok(())
}

#[cfg(test)]
fn pump(ms: u64) {
    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < ms as u128 {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn video_decode_and_seek() {
    let file = std::env::var_os("XPLORER_TEST_VIDEO")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sample.mp4"));
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        check_stream(&file, true).unwrap();
        if headless() {
            return;
        }
        let host = Surface(
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
            .unwrap(),
        );
        let mut p = Player::create(Path::new(&file), Some(host.0), 0.).unwrap();
        let ctx = Context::default();
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| p.show(ui, "sample.mp4").unwrap());
        });
        pump(900);
        let mut size = windows::Win32::Foundation::SIZE::default();
        p.engine.GetNativeVideoSize(Some(&mut size), None).unwrap();
        assert_eq!((size.cx, size.cy), (320, 180));
        assert!(p.seconds(false) > 0.);
        p.engine.Pause().unwrap();
        pump(100);
        p.seek(1.5).unwrap();
        pump(200);
        assert!((p.seconds(false) - 1.5).abs() < 0.2);
    }
}
