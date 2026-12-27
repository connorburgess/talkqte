//! Apple's recognition on made-up slides, read from memory: no window, no
//! capture and no permission. `fixtures/slides.swift` drew them.
use super::*;
use crate::screen_text::pieces;
use objc2_core_foundation::CFData;
use objc2_core_graphics::{CGColorRenderingIntent, CGDataProvider};

const BUDGET: &[u8] = include_bytes!("fixtures/budget.png");
const TIMELINE: &[u8] = include_bytes!("fixtures/timeline.png");
const BROWSER: &[u8] = include_bytes!("fixtures/browser.png");
const GALLERY: &[u8] = include_bytes!("fixtures/gallery.png");

fn picture(png: &[u8]) -> Picture {
    let data = CFData::from_bytes(png);
    let source = CGDataProvider::with_cf_data(Some(&data));
    // SAFETY: no decode array.
    let image = unsafe {
        CGImage::with_png_data_provider(
            source.as_deref(),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    };
    Picture(image.unwrap())
}

/// What is read, or none on a CI machine that can't run the recognition.
fn read(name: &str, png: &[u8]) -> Option<Vec<Piece>> {
    let started = Instant::now();
    let found = autoreleasepool(|_| text_in(&picture(png).0));
    let took = started.elapsed().as_millis();
    if found.is_err() && std::env::var_os("CI").is_some() {
        eprintln!("{name}: this CI machine can't recognise text; not checked");
        return None;
    }
    let found = found.unwrap();
    println!("{name}: {took} ms\n{}\n", pieces::arrange(&found));
    Some(found)
}

#[test]
fn a_table_keeps_each_figure_on_the_line_of_its_label() {
    let Some(found) = read("budget", BUDGET) else {
        return;
    };
    assert!(pieces::worth_keeping(&found, &[]));
    let text = pieces::arrange(&found);
    assert!(text.starts_with("Harbour Street library refit: budget"));
    for row in [
        "Shelving | £48,000 | Ordered",
        "Lighting | £31,500 | Quote due 6 May",
        "Contingency | £10,225 | 10%",
    ] {
        assert!(text.contains(row), "{row}");
    }
}

#[test]
fn light_type_on_a_dark_slide_and_a_small_note_are_read_in_order() {
    let Some(found) = read("timeline", TIMELINE) else {
        return;
    };
    let text = pieces::arrange(&found);
    let at = |words: &str| text.find(words).unwrap_or_else(|| panic!("{words}"));
    assert!(at("Timeline") < at("3 March"));
    assert!(at("3 March") < at("Tender opens 21 April"));
    assert!(at("Works from 9 June") < at("asbestos report"));
}

#[test]
fn of_a_browsers_window_only_the_page_is_kept() {
    let Some(found) = read("browser", BROWSER) else {
        return;
    };
    let window = Window {
        id: 1,
        pid: 1,
        owner: "com.google.Chrome".into(),
        title: None,
        on_screen: true,
        ordinary: true,
        size: (1_280, 720),
    };
    let kept = crate::screen_reader::page::text(&window, found).unwrap();
    assert_eq!(
        pieces::arrange(&kept),
        "Garden plan for the spring\nPlant the hedge before the first of March\n\
         Order gravel for both paths\nAda Park"
    );
}

#[test]
fn a_gallery_of_faces_is_not_worth_keeping() {
    let Some(found) = read("gallery", GALLERY) else {
        return;
    };
    assert!(!pieces::worth_keeping(&found, &[]));
}

#[test]
fn a_sample_is_as_coarse_as_said_and_tells_one_slide_from_another() {
    let sample = |png| grey(&picture(png).0).unwrap();
    let (budget, timeline) = (sample(BUDGET), sample(TIMELINE));
    // White paper, dark paper.
    assert!(budget.0[COLUMNS * ROWS - 1] > 250 && timeline.0[COLUMNS * ROWS - 1] < 60);
    assert!(budget.agrees(&sample(BUDGET)));
    assert!(!budget.agrees(&timeline) && !budget.resembles(&timeline));
    // The heading is dark on white, near the top: the first row is the top.
    assert!(budget.0[4 * COLUMNS + 10] < 230 && budget.0[31 * COLUMNS + 10] > 250);
}

#[test]
fn a_small_picture_of_a_slide_resembles_the_full_one() {
    let full = picture(BUDGET);
    // As ScreenCaptureKit makes one: 128 by 72, by a quicker method.
    let (wide, high) = (128, 72);
    let space = CGColorSpace::new_device_rgb();
    // SAFETY: Core Graphics makes and owns the pixels.
    let context = unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            wide,
            high,
            8,
            0,
            space.as_deref(),
            CGImageAlphaInfo::NoneSkipLast.0,
        )
    }
    .unwrap();
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::None);
    let all = CGRect::new(
        CGPoint::new(0.0, 0.0),
        CGSize::new(wide as f64, high as f64),
    );
    CGContext::draw_image(Some(&context), all, Some(&full.0));
    let small = objc2_core_graphics::CGBitmapContextCreateImage(Some(&context)).unwrap();
    let (small, full) = (grey(&small).unwrap(), grey(&full.0).unwrap());
    assert!(small.resembles(&full));
}

#[test]
fn pictures_are_sized_by_the_window() {
    let window = CGSize::new(1_440.0, 900.0);
    let size = |size: CGSize| (size.width as u32, size.height as u32);
    assert_eq!(size(full(window, 2.0)), (2_880, 1_800));
    assert_eq!(
        size(full(CGSize::new(3_000.0, 1_000.0), 2.0)),
        (3_840, 1_280)
    );
    // As the window is shaped, and at least 128 by 72.
    assert_eq!(size(small(window, 2.0)), (128, 80));
    assert_eq!(size(small(CGSize::new(600.0, 1_200.0), 2.0)), (128, 256));
}
