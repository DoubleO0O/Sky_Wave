/// Display name used by the initial project model.
pub const fn project_name() -> &'static str {
    "Maustudio"
}

#[cfg(test)]
mod tests {
    use super::project_name;

    #[test]
    fn smoke_project_core_has_expected_name() {
        assert_eq!(project_name(), "Maustudio");
    }
}
