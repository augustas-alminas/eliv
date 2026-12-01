//! Veil never depends on an `eliv-*` crate: it is a UI system ELIV uses, not part of ELIV.

#[test]
fn veil_depends_on_no_eliv_crate() {
    let manifest =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    let offending: Vec<&str> = manifest
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("eliv") || line.contains("package = \"eliv"))
        .collect();
    assert!(
        offending.is_empty(),
        "veil-ui must not depend on ELIV crates: {offending:?}"
    );
}

#[test]
fn tokens_come_from_the_design_source() {
    use veil_ui::{Rgba8, tokens};
    // Spot checks against tokens.css: a dark colour, a translucent one, a size, a weight.
    assert_eq!(tokens::dark::GROUND, Rgba8::rgb(0x15, 0x14, 0x18));
    assert_eq!(tokens::dark::HOVER, Rgba8::rgba(233, 230, 238, 0.06));
    assert_eq!(tokens::px::SPACE_2, 8.0);
    assert_eq!(tokens::weight::BODY, 450.0);
}

#[test]
fn icons_come_from_the_glyph_table() {
    use gpui::AssetSource;
    use veil_ui::{Icon, assets::Assets};
    let branch = Icon::by_name("branch").expect("glyphs.ts has a branch icon");
    assert_eq!(branch.path(), "veil/icons/branch.svg");
    assert!(
        branch
            .svg()
            .contains(r#"<circle cx="6" cy="5.5" r="2.2"/>"#)
    );
    let served = Assets.load("veil/icons/branch.svg").unwrap().unwrap();
    assert_eq!(&*served, branch.svg().as_bytes());
    assert!(Assets.load("veil/icons/not-an-icon.svg").unwrap().is_none());
}
