use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rusqlite::Connection;
use tauri::State;

use crate::db::{self, DbError};
use crate::images;
use crate::models::{CardRow, SetSummary};
use crate::state::AppState;

fn err(error: DbError) -> String {
    error.to_string()
}

fn lock<'a>(
    state: &'a State<'_, AppState>,
) -> Result<std::sync::MutexGuard<'a, Connection>, String> {
    state
        .db
        .lock()
        .map_err(|_| "Внутренняя ошибка базы данных".to_string())
}

pub fn validate_card_text(term: &str, translation: &str) -> Result<(String, String), String> {
    db::validate_card_fields(term, translation).map_err(err)
}

pub fn decode_image_base64(data: &str) -> Result<Vec<u8>, String> {
    images::decode_base64(data)
}

#[tauri::command]
pub fn list_sets(state: State<'_, AppState>) -> Result<Vec<SetSummary>, String> {
    let db = lock(&state)?;
    db::list_sets(&db).map_err(err)
}

#[tauri::command]
pub fn create_set(state: State<'_, AppState>, title: String) -> Result<SetSummary, String> {
    let db = lock(&state)?;
    db::create_set(&db, &title).map_err(err)
}

#[tauri::command]
pub fn rename_set(state: State<'_, AppState>, id: String, title: String) -> Result<(), String> {
    let db = lock(&state)?;
    db::rename_set(&db, &id, &title).map_err(err)
}

#[tauri::command]
pub fn delete_set(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let paths = {
        let db = lock(&state)?;
        db::delete_set(&db, &id).map_err(err)?
    };
    for path in paths {
        images::delete_image(&state.root, &path);
    }
    Ok(())
}

#[tauri::command]
pub fn list_cards(state: State<'_, AppState>, set_id: String) -> Result<Vec<CardRow>, String> {
    let db = lock(&state)?;
    db::list_cards(&db, &set_id).map_err(err)
}

#[tauri::command]
pub fn create_card(
    state: State<'_, AppState>,
    set_id: String,
    term: String,
    translation: String,
    image_base64: Option<String>,
) -> Result<CardRow, String> {
    let (term, translation) = validate_card_text(&term, &translation)?;

    let mut saved_image: Option<String> = None;
    if let Some(data) = image_base64 {
        let bytes = decode_image_base64(&data)?;
        let rel = images::save_image(&state.root, &bytes)?;
        saved_image = Some(rel);
    }

    let db = lock(&state)?;
    match db::create_card(&db, &set_id, &term, &translation, saved_image.as_deref()) {
        Ok(card) => Ok(card),
        Err(error) => {
            if let Some(rel) = saved_image {
                images::delete_image(&state.root, &rel);
            }
            Err(err(error))
        }
    }
}

#[tauri::command]
pub fn update_card(
    state: State<'_, AppState>,
    id: String,
    term: String,
    translation: String,
) -> Result<(), String> {
    let (term, translation) = validate_card_text(&term, &translation)?;
    let db = lock(&state)?;
    db::update_card(&db, &id, &term, &translation).map_err(err)
}

#[tauri::command]
pub fn set_card_image(
    state: State<'_, AppState>,
    id: String,
    image_base64: String,
) -> Result<String, String> {
    let bytes = decode_image_base64(&image_base64)?;
    let rel = images::save_image(&state.root, &bytes)?;

    let old = {
        let db = lock(&state)?;
        match db::set_card_image(&db, &id, Some(&rel)) {
            Ok(old) => old,
            Err(error) => {
                images::delete_image(&state.root, &rel);
                return Err(err(error));
            }
        }
    };
    if let Some(old) = old {
        images::delete_image(&state.root, &old);
    }
    Ok(rel)
}

#[tauri::command]
pub fn remove_card_image(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let old = {
        let db = lock(&state)?;
        db::set_card_image(&db, &id, None).map_err(err)?
    };
    if let Some(old) = old {
        images::delete_image(&state.root, &old);
    }
    Ok(())
}

#[tauri::command]
pub fn delete_card(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let old = {
        let db = lock(&state)?;
        db::delete_card(&db, &id).map_err(err)?
    };
    if let Some(old) = old {
        images::delete_image(&state.root, &old);
    }
    Ok(())
}

#[tauri::command]
pub fn set_known(state: State<'_, AppState>, id: String, known: bool) -> Result<(), String> {
    let db = lock(&state)?;
    db::set_known(&db, &id, known).map_err(err)
}

#[tauri::command]
pub fn reset_progress(state: State<'_, AppState>, set_id: String) -> Result<(), String> {
    let db = lock(&state)?;
    db::reset_progress(&db, &set_id).map_err(err)
}

#[tauri::command]
pub fn read_image(state: State<'_, AppState>, rel: String) -> Result<String, String> {
    let bytes = images::read_file(&state.root, &rel)?;
    Ok(BASE64.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_card_text_trims_and_rejects_empty() {
        assert_eq!(
            validate_card_text(" apple ", " яблоко ").unwrap(),
            ("apple".to_string(), "яблоко".to_string())
        );
        assert_eq!(
            validate_card_text("   ", "яблоко").unwrap_err(),
            "Введи иностранное слово"
        );
        assert_eq!(
            validate_card_text("apple", "  ").unwrap_err(),
            "Введи перевод"
        );
    }

    #[test]
    fn decode_image_base64_rejects_garbage() {
        assert!(decode_image_base64("!!!").is_err());
    }

    #[test]
    fn decode_image_base64_accepts_data_url() {
        assert_eq!(
            decode_image_base64("data:image/png;base64,aGVsbG8=").unwrap(),
            b"hello"
        );
    }
}
