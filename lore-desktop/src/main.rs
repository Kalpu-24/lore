// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! `lore-desktop [INSTANCE_PATH]`: opens the desktop client, on the instance at the path if given.

// A release build on Windows opens no console window beside the client's own. Its startup errors
// then go nowhere; a debug build keeps the console to show them.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use lore_desktop::app::LoreDesktop;
use lore_desktop::app::remembered_instances;
use lore_desktop::app::remembered_library;

fn main() -> ExitCode {
    match lore::load_auth_settings() {
        Ok(settings) => {
            for (name, value) in settings.variables() {
                if std::env::var_os(name).is_none_or(|set| set.is_empty()) {
                    // SAFETY: no other thread exists yet.
                    unsafe { std::env::set_var(name, value) };
                }
            }
        }
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::FAILURE;
        }
    }

    // This process relays its calls to the service when one is in use, as the CLI does.
    lore::size_threads_for_relaying();

    let instance_path = std::env::args().nth(1);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Lore")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Lore",
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            lore_desktop::theme::apply(&cc.egui_ctx);
            let mut app = LoreDesktop::new(remembered_instances(cc.storage), instance_path)
                .with_library(remembered_library(cc.storage));
            app.refresh_all(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    );

    lore::shutdown();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::FAILURE
        }
    }
}
