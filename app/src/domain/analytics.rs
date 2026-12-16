use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopApplicationDto {
    pub application_id: String,
    pub launches: i64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStatsDto {
    pub tracking_enabled: bool,
    #[serde(rename = "launches30d")]
    pub launches_30d: i64,
    #[serde(rename = "activeMinutes30d")]
    pub active_minutes_30d: i64,
    pub top_applications: Vec<TopApplicationDto>,
}
