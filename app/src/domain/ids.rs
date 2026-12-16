use uuid::Uuid;

pub type Id = String;

/// UUIDv7 keeps ids time-sortable, which helps stable ordering in the UI.
pub fn new_id() -> Id {
    Uuid::now_v7().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        assert_ne!(new_id(), new_id());
    }
}
