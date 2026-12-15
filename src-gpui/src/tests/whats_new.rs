use super::*;

#[test]
fn release_tag_url_normalizes_leading_v_and_whitespace() {
    assert_eq!(
        release_tag_url("0.21.0"),
        "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0"
    );
    assert_eq!(
        release_tag_url("  v0.21.0  "),
        "https://github.com/vantoan1511/orbit/releases/tag/v0.21.0"
    );
}

#[test]
fn build_whats_new_subtitle_handles_previous_version_variants() {
    assert_eq!(
        build_whats_new_subtitle(Some("0.20.3")),
        "Updated from v0.20.3 · Release notes from GitHub Releases"
    );
    assert_eq!(
        build_whats_new_subtitle(Some("v0.20.3")),
        "Updated from v0.20.3 · Release notes from GitHub Releases"
    );
    assert_eq!(
        build_whats_new_subtitle(None),
        "Release notes from GitHub Releases"
    );
    assert_eq!(
        build_whats_new_subtitle(Some("   ")),
        "Release notes from GitHub Releases"
    );
}
