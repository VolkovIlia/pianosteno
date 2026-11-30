//! Headless native render of every page at three target sizes. This proves the
//! real UI root draws shapes without panicking; it is not a screenshot.

use pianosteno_desktop::test_support::Harness;
use pianosteno_desktop::ui::shell::Page;

const SIZES: [(f32, f32); 3] = [(1000.0, 700.0), (1280.0, 800.0), (1920.0, 1080.0)];

#[test]
fn every_page_renders_at_every_target_size() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path().to_path_buf());
    for page in Page::ALL {
        h.set_page(*page);
        for (w, height) in SIZES {
            let output = h.render(w, height);
            assert!(
                !output.shapes.is_empty(),
                "page {} at {w}x{height} drew nothing",
                page.id()
            );
        }
    }
}

#[test]
fn responsive_switch_and_high_contrast_render() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path().to_path_buf());
    h.settings().high_contrast = true;
    h.settings().ui_scale = 1.25;
    h.set_page(Page::Learn);
    for width in [869.0, 870.0, 1100.0] {
        let output = h.render(width, 700.0);
        assert!(!output.shapes.is_empty(), "width {width}");
    }
    assert!(h.settings().high_contrast);
}

#[test]
fn all_pages_survive_two_consecutive_frames() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path().to_path_buf());
    for page in Page::ALL {
        h.set_page(*page);
        let first = h.render(1280.0, 800.0);
        let second = h.render(1280.0, 800.0);
        assert!(!first.shapes.is_empty());
        assert!(!second.shapes.is_empty());
    }
}
