// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
mod files;
mod pages;
mod port;
mod prefs;
mod server;
mod state;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::Manager;

use crate::state::{State, View};

/// The first choice of port; others are tried when it is taken.
const PORT: u16 = 47810;

/// The files named on a command line, relative to the folder it was run from.
fn paths(args: &[String], folder: &Path) -> Vec<PathBuf> {
    args.iter().skip(1).filter(|a| !a.starts_with("--")).map(|a| folder.join(a)).collect()
}

fn random_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let mut prefs = prefs::Prefs::load(app.path().app_data_dir()?.join("settings.json"));
    if prefs.data.token.is_empty() {
        prefs.data.token = random_token()?;
    }
    // The port that worked last time, so an open browser page finds the app again.
    let listener = port::listen(if prefs.data.port == 0 { PORT } else { prefs.data.port })?;
    let port = listener.local_addr()?.port();
    prefs.data.port = port;
    prefs.save();

    let token = prefs.data.token.clone();
    let state = Arc::new(State::new(prefs));
    let mut server = server::Server {
        state: state.clone(),
        desktop: Box::new(desktop::Windows {
            app: app.handle().clone(),
            state: state.clone(),
            browser_url: String::new(),
        }),
        token,
        port,
    };
    let (app_url, browser_url) = (server.url(View::App), server.url(View::Browser));
    server.desktop = Box::new(desktop::Windows { app: app.handle().clone(), state: state.clone(), browser_url });
    println!("CSV Lite is at {app_url}");

    tauri::async_runtime::spawn(async move {
        if let Err(error) = server::serve(Arc::new(server), listener).await {
            eprintln!("Server stopped: {error}");
        }
    });
    let watched = state.clone();
    std::thread::spawn(move || watched.watch());

    let args: Vec<String> = std::env::args().collect();
    desktop::open_in_app(&state, paths(&args, &std::env::current_dir()?));
    desktop::create_window(app.handle(), &app_url, state.clone())?;
    app.manage(state);
    Ok(())
}

fn main() {
    tauri::Builder::default()
        // A second launch (double-clicking another file) adds a tab here instead.
        .plugin(tauri_plugin_single_instance::init(|app, args, folder| {
            if let Some(state) = app.try_state::<Arc<State>>() {
                desktop::open_in_app(&state, paths(&args, Path::new(&folder)));
            }
            desktop::focus(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(setup)
        .run(tauri::generate_context!())
        .expect("CSV Lite could not start");
}
