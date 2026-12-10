pub mod commands;
pub mod db;
pub mod images;
pub mod models;
pub mod state;

use rusqlite::Connection;
use tauri::Manager;

use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let root = app.path().app_data_dir()?;
            std::fs::create_dir_all(&root)?;
            let conn = Connection::open(root.join("cards.db"))?;
            db::init_db(&conn)?;
            app.manage(AppState {
                db: std::sync::Mutex::new(conn),
                root,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_sets,
            commands::create_set,
            commands::rename_set,
            commands::delete_set,
            commands::list_cards,
            commands::create_card,
            commands::update_card,
            commands::set_card_image,
            commands::remove_card_image,
            commands::delete_card,
            commands::set_known,
            commands::reset_progress,
            commands::read_image
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
