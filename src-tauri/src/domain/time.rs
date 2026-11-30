use chrono::DateTime;

pub fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn millis_to_iso(value: Option<i64>) -> Option<String> {
    value
        .and_then(DateTime::from_timestamp_millis)
        .map(|dt| dt.to_rfc3339())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_millis_to_iso() {
        assert_eq!(millis_to_iso(Some(0)).unwrap(), "1970-01-01T00:00:00+00:00");
        assert_eq!(millis_to_iso(None), None);
    }
}
