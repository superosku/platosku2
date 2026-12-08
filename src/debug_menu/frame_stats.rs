//! Frame-time overlay: how long each frame took and where the time went, to
//! spot lag spikes and see how much of the frame budget the game uses.
//!
//! Timing is wall-clock and lives only in the binary's main loop; the game
//! state never sees it (see Determinism in CLAUDE.md).

use std::collections::VecDeque;

/// One game tick. The game runs at a fixed 60 ticks per second, so this is
/// also the time a frame has on a 60 Hz display.
pub const BUDGET: f64 = 1.0 / 60.0;

/// A frame this much over budget is a visible hitch (on a 60 Hz display it
/// means a missed vsync), and is drawn red. A small margin keeps vsync jitter
/// from counting.
const LONG_FRAME: f64 = BUDGET * 1.5;

/// About four seconds at 60 FPS.
const HISTORY: usize = 240;

const GRAPH_MAX_MS: f32 = 2.0 * BUDGET as f32 * 1000.0;

/// Times in seconds.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct FrameSample {
    /// Game logic: every tick run this frame.
    pub update: f64,
    /// Our renderer, CPU side (the GPU works later; its time is in `other`).
    pub draw: f64,
    /// The debug UI's own code: what the windows hold and where it goes.
    pub egui_ui: f64,
    /// Handing the debug UI to GL. On macOS this is mostly waiting: egui-miniquad
    /// reuses one vertex buffer for every batch (one per clip rect and per image),
    /// and the driver blocks until the GPU has drawn the previous batch.
    pub egui_draw: f64,
    /// From this frame's start to the next one's.
    pub total: f64,
    pub ticks: u32,
}

impl FrameSample {
    pub fn work(&self) -> f64 {
        self.update + self.draw + self.egui_ui + self.egui_draw
    }

    /// Vsync wait, the GPU, the OS: whatever the frame spent outside our code.
    pub fn other(&self) -> f64 {
        (self.total - self.work()).max(0.0)
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Part {
    pub avg: f64,
    pub max: f64,
}

/// The frames of the last second.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Summary {
    pub frames: usize,
    pub ticks: u32,
    pub update: Part,
    pub draw: Part,
    pub egui_ui: Part,
    pub egui_draw: Part,
    pub work: Part,
    pub total: Part,
}

pub struct FrameStats {
    pub visible: bool,
    samples: VecDeque<FrameSample>,
    current: FrameSample,
    frame_start: Option<f64>,
    /// Counted since the last reset, so a spike isn't missed when it has
    /// scrolled off the graph.
    long_frames: u32,
    /// Frames with no tick or several: the picture judders even when nothing
    /// is slow. No-tick frames are normal on a display above 60 Hz.
    ticks_histogram: [u32; 3],
}

impl Default for FrameStats {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameStats {
    pub fn new() -> FrameStats {
        FrameStats {
            visible: false,
            samples: VecDeque::with_capacity(HISTORY),
            current: FrameSample::default(),
            frame_start: None,
            long_frames: 0,
            ticks_histogram: [0; 3],
        }
    }

    /// Call at the very start of each frame: finishes the previous one.
    pub fn start_frame(&mut self, now: f64) {
        if let Some(start) = self.frame_start {
            self.current.total = now - start;
            self.push(self.current);
        }
        self.current = FrameSample::default();
        self.frame_start = Some(now);
    }

    pub fn add_update(&mut self, seconds: f64, ticks: u32) {
        self.current.update += seconds;
        self.current.ticks += ticks;
    }

    pub fn add_draw(&mut self, seconds: f64) {
        self.current.draw += seconds;
    }

    pub fn add_egui_ui(&mut self, seconds: f64) {
        self.current.egui_ui += seconds;
    }

    pub fn add_egui_draw(&mut self, seconds: f64) {
        self.current.egui_draw += seconds;
    }

    fn push(&mut self, sample: FrameSample) {
        if self.samples.len() == HISTORY {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        if sample.total > LONG_FRAME {
            self.long_frames += 1;
        }
        self.ticks_histogram[(sample.ticks as usize).min(2)] += 1;
    }

    pub fn reset_counters(&mut self) {
        self.long_frames = 0;
        self.ticks_histogram = [0; 3];
    }

    pub fn summary(&self) -> Summary {
        let mut recent = Vec::new();
        let mut time = 0.0;
        for sample in self.samples.iter().rev() {
            if time >= 1.0 {
                break;
            }
            time += sample.total;
            recent.push(*sample);
        }
        let part = |value: fn(&FrameSample) -> f64| {
            let sum: f64 = recent.iter().map(value).sum();
            Part {
                avg: sum / recent.len().max(1) as f64,
                max: recent.iter().map(value).fold(0.0, f64::max),
            }
        };
        Summary {
            frames: recent.len(),
            ticks: recent.iter().map(|s| s.ticks).sum(),
            update: part(|s| s.update),
            draw: part(|s| s.draw),
            egui_ui: part(|s| s.egui_ui),
            egui_draw: part(|s| s.egui_draw),
            work: part(FrameSample::work),
            total: part(|s| s.total),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        let mut open = true;
        egui::Window::new("Frame times (F3)")
            .open(&mut open)
            .default_pos(egui::pos2(420.0, 10.0))
            .resizable(false)
            .show(ctx, |ui| self.ui(ui));
        self.visible = open;
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        self.graph(ui);

        let s = self.summary();
        let ms = |seconds: f64| seconds * 1000.0;
        let pct = |seconds: f64| seconds / BUDGET * 100.0;
        ui.label(format!(
            "{:.0} FPS, {} ticks/s  ({} build)",
            1.0 / s.total.avg.max(1e-9),
            s.ticks,
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        ));

        egui::Grid::new("frame_parts")
            .num_columns(4)
            .striped(true)
            .show(ui, |ui| {
                ui.label("last 1 s");
                ui.label("avg ms");
                ui.label("max ms");
                ui.label("avg budget");
                ui.end_row();
                for (name, color, part) in [
                    ("update", UPDATE, s.update),
                    ("draw", DRAW, s.draw),
                    ("egui UI", EGUI_UI, s.egui_ui),
                    ("egui draw", EGUI_DRAW, s.egui_draw),
                    ("all ours", ui.visuals().text_color(), s.work),
                ] {
                    ui.colored_label(color, name);
                    ui.monospace(format!("{:6.2}", ms(part.avg)));
                    ui.monospace(format!("{:6.2}", ms(part.max)));
                    ui.monospace(format!("{:5.1}%", pct(part.avg)));
                    ui.end_row();
                }
                let weak = ui.visuals().weak_text_color();
                ui.colored_label(weak, "whole frame");
                ui.colored_label(
                    weak,
                    egui::RichText::new(format!("{:6.2}", ms(s.total.avg))).monospace(),
                );
                ui.colored_label(
                    weak,
                    egui::RichText::new(format!("{:6.2}", ms(s.total.max))).monospace(),
                );
                ui.label("");
                ui.end_row();
            });

        ui.horizontal(|ui| {
            let [zero, one, more] = self.ticks_histogram;
            ui.colored_label(
                if self.long_frames > 0 {
                    LONG
                } else {
                    ui.visuals().text_color()
                },
                format!("long frames: {}", self.long_frames),
            );
            ui.label(format!("ticks per frame 0/1/2+: {zero}/{one}/{more}"));
            if ui.small_button("Reset").clicked() {
                self.reset_counters();
            }
        });
    }

    /// One bar per frame, newest on the right, split into update, draw, egui
    /// UI, egui draw and the rest. The line is the budget; the graph tops out at twice it.
    fn graph(&self, ui: &mut egui::Ui) {
        let bar_width = 1.5;
        let size = egui::vec2(HISTORY as f32 * bar_width, 100.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(160));

        let y_of = |ms: f32| rect.bottom() - (ms / GRAPH_MAX_MS).min(1.0) * rect.height();
        let first_x = rect.right() - self.samples.len() as f32 * bar_width;
        for (i, sample) in self.samples.iter().enumerate() {
            let x = first_x + i as f32 * bar_width;
            let mut bottom = 0.0;
            for (seconds, color) in [
                (sample.update, UPDATE),
                (sample.draw, DRAW),
                (sample.egui_ui, EGUI_UI),
                (sample.egui_draw, EGUI_DRAW),
                (sample.other(), OTHER),
            ] {
                let top = bottom + seconds as f32 * 1000.0;
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(x, y_of(top)),
                        egui::pos2(x + bar_width, y_of(bottom)),
                    ),
                    0.0,
                    color,
                );
                bottom = top;
            }
            if sample.total > LONG_FRAME {
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(x, rect.top()),
                        egui::pos2(x + bar_width, rect.top() + 4.0),
                    ),
                    0.0,
                    LONG,
                );
            }
            if sample.ticks >= 2 {
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(x, rect.bottom() - 3.0),
                        egui::pos2(x + bar_width, rect.bottom()),
                    ),
                    0.0,
                    MULTI_TICK,
                );
            }
        }

        let budget_y = y_of(BUDGET as f32 * 1000.0);
        painter.hline(
            rect.x_range(),
            budget_y,
            egui::Stroke::new(1.0_f32, egui::Color32::YELLOW),
        );
        painter.text(
            egui::pos2(rect.left() + 2.0, budget_y - 1.0),
            egui::Align2::LEFT_BOTTOM,
            "16.7 ms",
            egui::FontId::monospace(10.0),
            egui::Color32::YELLOW,
        );
    }
}

const UPDATE: egui::Color32 = egui::Color32::from_rgb(90, 160, 255);
const DRAW: egui::Color32 = egui::Color32::from_rgb(90, 210, 110);
const EGUI_UI: egui::Color32 = egui::Color32::from_rgb(200, 120, 230);
const EGUI_DRAW: egui::Color32 = egui::Color32::from_rgb(130, 80, 160);
const OTHER: egui::Color32 = egui::Color32::from_gray(32);
const LONG: egui::Color32 = egui::Color32::from_rgb(255, 70, 70);
const MULTI_TICK: egui::Color32 = egui::Color32::from_rgb(255, 160, 40);

#[cfg(test)]
mod tests {
    use super::*;

    fn run_frame(stats: &mut FrameStats, now: &mut f64, update: f64, total: f64, ticks: u32) {
        stats.start_frame(*now);
        stats.add_update(update, ticks);
        *now += total;
    }

    #[test]
    fn a_frame_is_recorded_when_the_next_one_starts() {
        let mut stats = FrameStats::new();
        let mut now = 10.0;
        run_frame(&mut stats, &mut now, 0.002, 0.016, 1);
        assert!(stats.samples.is_empty());
        stats.start_frame(now);
        assert_eq!(stats.samples.len(), 1);
        assert!((stats.samples[0].total - 0.016).abs() < 1e-9);
        assert!((stats.samples[0].other() - 0.014).abs() < 1e-9);
    }

    #[test]
    fn summary_covers_about_the_last_second() {
        let mut stats = FrameStats::new();
        let mut now = 0.0;
        // An old spike that must have dropped out of the summary...
        run_frame(&mut stats, &mut now, 0.040, 0.050, 3);
        for _ in 0..120 {
            run_frame(&mut stats, &mut now, 0.001, BUDGET, 1);
        }
        stats.start_frame(now);
        let s = stats.summary();
        // Rounding can make 60 frames add up to just under a second.
        assert!((60..=61).contains(&s.frames), "{}", s.frames);
        assert_eq!(s.ticks as usize, s.frames);
        assert!((s.update.max - 0.001).abs() < 1e-9);
        // ...but still counted.
        assert_eq!(stats.long_frames, 1);
        assert_eq!(stats.ticks_histogram, [0, 120, 1]);
    }

    #[test]
    fn history_is_capped() {
        let mut stats = FrameStats::new();
        let mut now = 0.0;
        for _ in 0..HISTORY + 10 {
            run_frame(&mut stats, &mut now, 0.0, BUDGET, 1);
        }
        stats.start_frame(now);
        assert_eq!(stats.samples.len(), HISTORY);
    }
}
