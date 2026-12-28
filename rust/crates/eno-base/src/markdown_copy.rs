//! `src/lib/markdown-copy.ts`; unit `shared:lib#30`, note `shared-lib-30.md`.

/// The address of a page's markdown copy, for `<link rel="alternate" type="text/markdown">`. ⛔ Only guides and data pages, and only the
/// page at the plain address: a language folder has no copy of its own.
#[must_use]
pub fn markdown_copy(path: &str) -> String {
    format!("{path}.md")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_is_taken_as_it_is() {
        assert_eq!(markdown_copy("/expat-guides/a b"), "/expat-guides/a b.md");
        assert_eq!(markdown_copy(""), ".md");
    }
}
