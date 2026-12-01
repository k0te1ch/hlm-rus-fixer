#![windows_subsystem = "windows"]

//! hlm-rus-fixer — фикс русского языка в Hotline Miami (обновлённый билд).
//!
//! Проблема: движок игры читает «Документы» через SHGetFolderPathA(CSIDL_PERSONAL)
//! и ломается, если в пути есть кириллица: русский язык выбран, логотип
//! русский, а весь текст — английский.
//!
//! Фикс (один байт): аргумент вызова меняется на CSIDL_APPDATA — игра хранит
//! конфиг и сейвы в %APPDATA%\My Games\HotlineMiami, локализация работает.

mod patch;

use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use patch::{game_state, set_csidl, State};
use std::path::PathBuf;

const ACCENT: Color32 = Color32::from_rgb(255, 60, 120); // неоново-розовый, как в игре
const BG: Color32 = Color32::from_rgb(18, 14, 24);
const PANEL: Color32 = Color32::from_rgb(28, 22, 38);
const GREEN: Color32 = Color32::from_rgb(80, 230, 130);
const RED: Color32 = Color32::from_rgb(255, 90, 90);
const DIM: Color32 = Color32::from_rgb(160, 150, 175);

#[derive(Clone)]
struct Line {
    text: String,
    color: Color32,
}

struct GameEntry {
    path: PathBuf,
    state: State,
}

struct App {
    games: Vec<GameEntry>,
    log: Vec<Line>,
    done: bool,
}

impl App {
    fn new() -> Self {
        let mut app = App {
            games: Vec::new(),
            log: Vec::new(),
            done: false,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        self.games = patch::find_all_game_exes()
            .into_iter()
            .map(|p| GameEntry {
                state: game_state(&p),
                path: p,
            })
            .collect();
        if self.games.is_empty() {
            self.info("HotlineGL.exe не найден ни в одной библиотеке Steam.");
            self.info("Положите hlm-rus-fixer.exe рядом с HotlineGL.exe и нажмите «Обновить».");
        } else if let Some(dir) = patch::save_dir_for(patch::target_csidl()) {
            self.info(&format!(
                "После патча настройки и сейвы будут лежать в {}",
                dir.display()
            ));
        }
    }

    fn info(&mut self, text: &str) {
        self.log.push(Line {
            text: text.into(),
            color: DIM,
        });
    }
    fn ok(&mut self, text: &str) {
        self.log.push(Line {
            text: text.into(),
            color: GREEN,
        });
    }
    fn err(&mut self, text: &str) {
        self.log.push(Line {
            text: text.into(),
            color: RED,
        });
    }

    fn apply(&mut self, restore: bool) {
        if self.games.is_empty() {
            self.err("Игра не найдена.");
            return;
        }
        let target = if restore {
            patch::CSIDL_PERSONAL
        } else {
            patch::target_csidl()
        };
        let mut need_admin = false;
        let mut ok_any = false;
        let paths: Vec<PathBuf> = self.games.iter().map(|g| g.path.clone()).collect();
        for path in &paths {
            match set_csidl(path, target) {
                Ok(msg) => {
                    self.ok(&format!("{} — {msg}", path.display()));
                    ok_any = true;
                }
                Err(e) => {
                    self.err(&format!("{} — {e}", path.display()));
                    if e.contains("нет прав") {
                        need_admin = true;
                    }
                }
            }
        }
        if need_admin {
            self.err("Перезапускаю с правами администратора...");
            relaunch_elevated();
            return;
        }
        if ok_any && !restore {
            match patch::migrate_saves(target) {
                Ok(msg) => self.ok(&msg),
                Err(e) => self.err(&format!("Сейвы не перенесены: {e}")),
            }
            self.ok("");
            self.ok("Всё готово! Запускайте игру и выбирайте русский язык.");
            self.done = true;
        }
        // Обновить статусы
        for g in &mut self.games {
            g.state = game_state(&g.path);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Стиль: тёмный неон
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BG;
        style.visuals.window_fill = BG;
        style.visuals.extreme_bg_color = PANEL;
        style.visuals.selection.bg_fill = ACCENT;
        style.visuals.widgets.inactive.bg_fill = PANEL;
        style.visuals.widgets.inactive.weak_bg_fill = PANEL;
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(60, 30, 60);
        style.visuals.widgets.active.bg_fill = ACCENT;
        ctx.set_style(style);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("HOTLINE MIAMI")
                        .size(28.0)
                        .strong()
                        .color(ACCENT),
                );
                ui.label(
                    RichText::new("фикс русского языка • обновлённый билд")
                        .size(13.0)
                        .color(DIM),
                );
            });
            ui.add_space(10.0);

            // Список найденных копий игры
            egui::Frame::default()
                .fill(PANEL)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 45, 80)))
                .corner_radius(6.0)
                .inner_margin(10.0)
                .show(ui, |ui| {
                    if self.games.is_empty() {
                        ui.label(RichText::new("Игра не найдена").color(RED));
                    } else {
                        for g in &self.games {
                            ui.horizontal(|ui| {
                                let (mark, label, color) = match g.state {
                                    State::Patched => ("✔", "пропатчено", GREEN),
                                    State::Original => ("●", "не пропатчено", Color32::from_rgb(255, 200, 80)),
                                    State::Unknown => ("?", "неизвестно", RED),
                                };
                                ui.label(RichText::new(mark).color(color));
                                ui.label(
                                    RichText::new(g.path.display().to_string())
                                        .monospace()
                                        .size(12.0),
                                );
                                ui.label(RichText::new(label).color(color).size(12.0));
                            });
                        }
                    }
                });
            ui.add_space(8.0);

            // Лог
            egui::Frame::default()
                .fill(Color32::from_rgb(12, 9, 17))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 45, 80)))
                .corner_radius(6.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_min_height(120.0);
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            for line in &self.log {
                                ui.label(
                                    RichText::new(&line.text)
                                        .monospace()
                                        .size(12.0)
                                        .color(line.color),
                                );
                            }
                        });
                });

            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    let total = 3.0 * 170.0 + 2.0 * 12.0;
                    ui.add_space((ui.available_width() - total).max(0.0) / 2.0);

                    let patch_btn = egui::Button::new(
                        RichText::new("▶  Пропатчить").size(15.0).strong().color(Color32::WHITE),
                    )
                    .fill(ACCENT)
                    .min_size(Vec2::new(170.0, 38.0))
                    .corner_radius(6.0);
                    if ui.add_enabled(!self.games.is_empty(), patch_btn).clicked() {
                        self.apply(false);
                    }

                    let restore_btn = egui::Button::new(
                        RichText::new("↺  Восстановить").size(15.0).color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(70, 55, 95))
                    .min_size(Vec2::new(170.0, 38.0))
                    .corner_radius(6.0);
                    if ui.add_enabled(!self.games.is_empty(), restore_btn).clicked() {
                        self.apply(true);
                    }

                    let refresh_btn = egui::Button::new(
                        RichText::new("⟳  Обновить").size(15.0).color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(70, 55, 95))
                    .min_size(Vec2::new(170.0, 38.0))
                    .corner_radius(6.0);
                    if ui.add(refresh_btn).clicked() {
                        self.refresh();
                    }
                });
            });
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("патчит 1 байт: игра хранит настройки в %APPDATA% (или %PROGRAMDATA%) вместо «Документов» • бэкап создаётся автоматически")
                        .size(11.0)
                        .color(Color32::from_rgb(110, 100, 130)),
                );
            });
        });
    }
}

fn relaunch_elevated() {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    if let Ok(exe) = std::env::current_exe() {
        let wide = |s: &std::ffi::OsStr| -> Vec<u16> {
            s.encode_wide().chain(std::iter::once(0)).collect()
        };
        unsafe {
            let r = ShellExecuteW(
                0,
                wide(std::ffi::OsStr::new("runas")).as_ptr(),
                wide(exe.as_os_str()).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            );
            if r > 32 {
                std::process::exit(0);
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let icon = egui::IconData {
        rgba: include_bytes!("../icon_rgba64.bin").to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([600.0, 380.0])
            .with_min_inner_size([560.0, 360.0])
            .with_icon(icon)
            .with_title("Русификатор Hotline Miami"),
        ..Default::default()
    };
    eframe::run_native(
        "hlm-rus-fixer",
        options,
        Box::new(|_cc| Ok(Box::new(App::new()))),
    )
}
