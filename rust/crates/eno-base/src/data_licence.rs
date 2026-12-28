//! `src/lib/data-licence.ts`; unit `shared:lib#8`, note `shared-lib-8.md`.

pub const DATA_LICENCE_URL: &str = "https://creativecommons.org/licenses/by/4.0/";
pub const DATA_LICENCE_NAME: &str = "CC BY 4.0";
pub const LICENCE_HTML: &str =
    r#"<a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>"#;
pub const LICENCE_TEXT: &str = "Licence: CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/).";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sentences_carry_the_name_and_the_address() {
        assert_eq!(
            LICENCE_HTML,
            format!(r#"<a href="{DATA_LICENCE_URL}">{DATA_LICENCE_NAME}</a>"#)
        );
        assert_eq!(
            LICENCE_TEXT,
            format!("Licence: {DATA_LICENCE_NAME} ({DATA_LICENCE_URL}).")
        );
    }
}
