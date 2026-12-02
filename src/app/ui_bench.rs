//! Automated UI metrics for the migration gate (`docs/hayro-migration.md`).
//!
//! Set `DDPDF_UI_BENCH` to an output file path and start DDpdf with a PDF:
//!
//! ```text
//! DDPDF_UI_BENCH=metrics.txt ddpdf document.pdf
//! ```
//!
//! The app then measures cold start, the time until the first page is on
//! screen, and a burst of continuous scrolling, writes `key=value` lines to
//! the file and closes itself. Optional tuning variables:
//! `DDPDF_UI_BENCH_FRAMES` (scroll frames, default 600),
//! `DDPDF_UI_BENCH_STEP` (points scrolled per frame, default 40) and
//! `DDPDF_UI_BENCH_ZOOM` (zoom factor, default unchanged).
//!
//! Ordinary use is unaffected: without the variable no `UiBench` exists.

use eframe::egui::{Context, Vec2, ViewportCommand};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// Called first thing in `main`, so start-up is measured from process entry.
pub fn mark_process_start() {
    let _ = PROCESS_START.set(Instant::now());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Waiting for the first page raster to arrive.
    WaitingForPage,
    /// Scrolling; the number is how many frames have been driven.
    Scrolling(u32),
    Finished,
}

pub(in crate::app) struct UiBench {
    output: PathBuf,
    frames: u32,
    step: f32,
    pub zoom: Option<f32>,
    stage: Stage,
    first_frame: Option<Duration>,
    first_page: Option<Duration>,
    /// CPU time of each `update` call while scrolling, in milliseconds.
    update_ms: Vec<f32>,
    /// Time between the starts of consecutive frames while scrolling.
    interval_ms: Vec<f32>,
    last_frame_start: Option<Instant>,
    peak_memory_kib: u64,
    system: sysinfo::System,
}

impl UiBench {
    pub(in crate::app) fn from_environment() -> Option<Self> {
        let output = PathBuf::from(std::env::var_os("DDPDF_UI_BENCH")?);
        let number = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|value| value.parse::<f32>().ok())
        };
        Some(Self {
            output,
            frames: number("DDPDF_UI_BENCH_FRAMES").map_or(600, |frames| frames as u32),
            step: number("DDPDF_UI_BENCH_STEP").unwrap_or(40.0),
            zoom: number("DDPDF_UI_BENCH_ZOOM"),
            stage: Stage::WaitingForPage,
            first_frame: None,
            first_page: None,
            update_ms: Vec::new(),
            interval_ms: Vec::new(),
            last_frame_start: None,
            peak_memory_kib: 0,
            system: sysinfo::System::new(),
        })
    }

    fn since_start() -> Duration {
        PROCESS_START.get().map_or(Duration::ZERO, Instant::elapsed)
    }

    /// The first page raster of the document reached the UI.
    pub(in crate::app) fn page_rendered(&mut self) {
        if self.first_page.is_none() {
            self.first_page = Some(Self::since_start());
        }
    }

    /// Called at the start of every frame; returns the pan to apply this frame.
    pub(in crate::app) fn begin_frame(&mut self) -> Vec2 {
        if self.first_frame.is_none() {
            self.first_frame = Some(Self::since_start());
        }
        let now = Instant::now();
        let interval = self.last_frame_start.replace(now).map(|last| now - last);
        match self.stage {
            Stage::WaitingForPage if self.first_page.is_some() => {
                self.stage = Stage::Scrolling(0);
                self.last_frame_start = Some(now);
            }
            Stage::Scrolling(_) => {
                if let Some(interval) = interval {
                    self.interval_ms.push(interval.as_secs_f32() * 1000.0);
                }
            }
            _ => {}
        }
        match self.stage {
            // Negative: the document follows the (virtual) pointer upwards.
            Stage::Scrolling(_) => Vec2::new(0.0, -self.step),
            _ => Vec2::ZERO,
        }
    }

    /// Called at the end of every frame with how long `update` ran.
    pub(in crate::app) fn end_frame(&mut self, ctx: &Context, update_took: Duration) {
        let Stage::Scrolling(driven) = self.stage else {
            return;
        };
        self.update_ms.push(update_took.as_secs_f32() * 1000.0);
        if driven % 20 == 0 {
            self.sample_memory();
        }
        if driven + 1 >= self.frames {
            self.stage = Stage::Finished;
            self.sample_memory();
            self.write_report();
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.stage = Stage::Scrolling(driven + 1);
            // Drive the next frame immediately instead of waiting for input.
            ctx.request_repaint();
        }
    }

    fn sample_memory(&mut self) {
        let Ok(pid) = sysinfo::get_current_pid() else {
            return;
        };
        self.system
            .refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
        if let Some(process) = self.system.process(pid) {
            self.peak_memory_kib = self.peak_memory_kib.max(process.memory() / 1024);
        }
    }

    fn write_report(&mut self) {
        let mut text = String::new();
        let line = |text: &mut String, key: &str, value: String| {
            text.push_str(&format!("{key}={value}\n"));
        };
        let ms = |duration: Option<Duration>| {
            duration.map_or("none".to_owned(), |d| {
                format!("{:.1}", d.as_secs_f64() * 1000.0)
            })
        };
        line(&mut text, "first_frame_ms", ms(self.first_frame));
        line(&mut text, "first_page_ms", ms(self.first_page));
        line(&mut text, "scroll_frames", self.update_ms.len().to_string());
        for (label, values) in [
            ("update", &mut self.update_ms),
            ("interval", &mut self.interval_ms),
        ] {
            values.sort_by(f32::total_cmp);
            for (name, fraction) in [("p50", 0.50), ("p95", 0.95), ("p99", 0.99), ("max", 1.0)] {
                line(
                    &mut text,
                    &format!("{label}_{name}_ms"),
                    format!("{:.2}", percentile(values, fraction)),
                );
            }
        }
        let over_20 = self.interval_ms.iter().filter(|ms| **ms > 20.0).count();
        let over_33 = self.interval_ms.iter().filter(|ms| **ms > 33.4).count();
        line(&mut text, "frames_over_20ms", over_20.to_string());
        line(&mut text, "frames_over_33.4ms", over_33.to_string());
        line(
            &mut text,
            "peak_memory_mib",
            format!("{:.1}", self.peak_memory_kib as f64 / 1024.0),
        );
        let _ = std::fs::write(&self.output, text);
    }
}

fn percentile(sorted: &[f32], fraction: f64) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// Saves a picture of the window's contents and exits, for checking how a
/// page looks without involving the operating system's screen capture.
///
/// `DDPDF_UI_SHOT=<file.png>` starts it; `DDPDF_UI_SHOT_FRAMES` (default 60)
/// is how many frames to wait after everything has been drawn.
pub(in crate::app) struct UiShot {
    path: PathBuf,
    settle_frames: u32,
    quiet_frames: u32,
    requested: bool,
}

impl UiShot {
    pub(in crate::app) fn from_environment() -> Option<Self> {
        Some(Self {
            path: PathBuf::from(std::env::var_os("DDPDF_UI_SHOT")?),
            settle_frames: std::env::var("DDPDF_UI_SHOT_FRAMES")
                .ok()
                .and_then(|value| value.parse().ok())
                .unwrap_or(60),
            quiet_frames: 0,
            requested: false,
        })
    }

    /// Called every frame. `drawn` is true once the document is open and no
    /// rendering or analysis is outstanding.
    pub(in crate::app) fn frame(&mut self, ctx: &Context, drawn: bool) {
        let picture = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                eframe::egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = picture {
            let bytes: Vec<u8> = image
                .pixels
                .iter()
                .flat_map(|pixel| pixel.to_array())
                .collect();
            if let Some(buffer) =
                image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes)
            {
                let _ = buffer.save(&self.path);
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if !drawn {
            self.quiet_frames = 0;
        } else if !self.requested {
            self.quiet_frames += 1;
            if self.quiet_frames >= self.settle_frames {
                self.requested = true;
                ctx.send_viewport_cmd(ViewportCommand::Screenshot);
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_picks_the_nearest_rank_and_handles_empty_input() {
        let values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        assert_eq!(percentile(&values, 0.5), 6.0);
        assert_eq!(percentile(&values, 1.0), 10.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }
}
