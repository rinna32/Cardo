use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetSummary {
    pub id: String,
    pub title: String,
    pub card_count: i64,
    pub known_count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardRow {
    pub id: String,
    pub set_id: String,
    pub term: String,
    pub translation: String,
    pub image_path: Option<String>,
    pub position: i64,
    pub known: bool,
}
