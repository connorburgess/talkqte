//! Made-up pieces and samples only. No picture, no capture.
use super::pieces::{arrange, worth_keeping, Piece, MAX_PIECES};
use super::reader::{Handover, Reading};
use super::settle::{Sample, Settle, COLUMNS, ROWS, SAMPLE_EVERY_MS};
use super::*;

fn piece(text: &str, x: f32, y: f32, w: f32, h: f32) -> Piece {
    Piece {
        text: text.into(),
        x,
        y,
        w,
        h,
    }
}

fn screen(n: usize, at_ms: u64, text: &str) -> Screen {
    Screen {
        id: format!("{n:032x}"),
        at_ms,
        text: text.into(),
        picture: None,
    }
}

/// Places like those recognition gave for the lab's fictional chart, whose
/// values had lost their months.
fn visits() -> Vec<Piece> {
    vec![
        piece("Monthly visits", 0.071, 0.074, 0.596, 0.067),
        piece("18,420", 0.158, 0.281, 0.052, 0.033),
        piece("17,965", 0.289, 0.292, 0.048, 0.039),
        piece("16,745", 0.673, 0.325, 0.052, 0.037),
        piece("15,880", 0.545, 0.350, 0.052, 0.033),
        piece("12,310", 0.416, 0.447, 0.050, 0.039),
        piece("Oct", 0.170, 0.856, 0.028, 0.028),
        piece("Nov", 0.298, 0.856, 0.028, 0.028),
        piece("Dec: closed for works.", 0.075, 0.931, 0.287, 0.022),
        piece("Dec", 0.427, 0.856, 0.030, 0.028),
        piece("Jan", 0.556, 0.856, 0.028, 0.028),
        piece("Feb", 0.686, 0.856, 0.027, 0.028),
        piece("19,205", 0.803, 0.258, 0.050, 0.035),
        piece("Mar", 0.814, 0.856, 0.030, 0.025),
    ]
}

#[test]
fn what_stands_on_one_row_is_one_line_in_reading_order() {
    let table = [
        piece("Ferry", 0.10, 0.40, 0.10, 0.04),
        piece("£1,200", 0.60, 0.405, 0.08, 0.04),
        piece("Cost", 0.60, 0.20, 0.06, 0.04),
        piece("Item", 0.10, 0.20, 0.06, 0.04),
        piece("£340", 0.60, 0.50, 0.06, 0.04),
        piece("Lamps", 0.10, 0.495, 0.10, 0.04),
    ];
    assert_eq!(arrange(&table), "Item | Cost\nFerry | £1,200\nLamps | £340");
}

#[test]
fn a_charts_values_keep_their_months() {
    assert_eq!(
        arrange(&visits()),
        "Monthly visits\n\
         Oct: 18,420 | Nov: 17,965 | Dec: 12,310 | Jan: 15,880 | Feb: 16,745 | Mar: 19,205\n\
         Dec: closed for works."
    );
}

#[test]
fn a_chart_with_two_values_over_a_label_says_that_it_cannot_pair_them() {
    let mut pieces = visits();
    pieces.push(piece("9,100", 0.158, 0.600, 0.050, 0.033));
    let text = arrange(&pieces);
    assert!(text.contains(
        "[The figures above stand at different heights. Which label below each belongs to is not known.]\n\
         Oct | Nov | Dec | Jan | Feb | Mar"
    ), "{text}");
    assert!(text.contains("\n9,100\n"), "{text}");
}

#[test]
fn the_figures_of_tiles_and_tables_are_left_where_they_stand() {
    // Tiles: a label, a figure and a remark in each of three columns, twice.
    let mut pieces = Vec::new();
    for (row, words) in [
        ["Tickets", "Repair time", "Lifts"],
        ["37", "4.6", "96.2%"],
        ["Fewer", "Slower", "Better"],
        ["Energy", "Complaints", "Rooms"],
        ["12,840", "5", "214"],
        ["Lower", "Heating", "Busy"],
    ]
    .iter()
    .enumerate()
    {
        for (column, word) in words.iter().enumerate() {
            let (x, y) = (0.07 + 0.3 * column as f32, 0.2 + 0.1 * row as f32);
            pieces.push(piece(word, x, y, 0.1, 0.04));
        }
    }
    assert_eq!(
        arrange(&pieces),
        "Tickets | Repair time | Lifts\n37 | 4.6 | 96.2%\nFewer | Slower | Better\n\
         Energy | Complaints | Rooms\n12,840 | 5 | 214\nLower | Heating | Busy"
    );
}

#[test]
fn rows_that_cannot_be_told_apart_are_named_and_never_guessed() {
    // A large figure beside two small lines.
    let tile = [
        piece("£420k", 0.10, 0.20, 0.20, 0.12),
        piece("Revenue", 0.35, 0.20, 0.10, 0.04),
        piece("Costs", 0.35, 0.28, 0.10, 0.04),
    ];
    assert_eq!(
        arrange(&tile),
        "£420k [beside more than one row]\nRevenue\nCosts"
    );
    // A slope so slight that each piece is level with the next two.
    let slope: Vec<Piece> = (0..5_u8)
        .map(|n| {
            let n = f32::from(n);
            piece(&format!("p{n}"), 0.1 + 0.2 * n, 0.2 + 0.012 * n, 0.1, 0.04)
        })
        .collect();
    assert_eq!(
        arrange(&slope),
        "[The next 5 pieces could not be told apart into rows.]\np0\np1\np2\np3\np4"
    );
    // No usable place at all.
    let lost = [
        piece("Total", f32::NAN, 0.2, 0.1, 0.04),
        piece("£90", 0.4, 0.2, 0.1, 0.0),
    ];
    assert_eq!(
        arrange(&lost),
        "[The next 2 pieces could not be told apart into rows.]\nTotal\n£90"
    );
}

#[test]
fn a_long_screen_ends_at_a_whole_line_and_says_so() {
    let line = |n: usize| {
        let y = 0.01 + n as f32 * 0.02;
        piece(&format!("{n:02} {}", "é".repeat(77)), 0.1, y, 0.5, 0.015)
    };
    // 25 lines of 80 characters are 2,024 with their line breaks.
    let text = arrange(&(0..25).map(line).collect::<Vec<_>>());
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(lines.len(), 25);
    assert_eq!(lines[24], "[The rest of this screen was left out.]");
    assert!(lines[..24].iter().all(|line| line.chars().count() == 80));
    assert!(text.chars().count() <= MAX_CHARS);
    // Exactly at the limit nothing is left out.
    let mut full: Vec<Piece> = (0..24).map(line).collect();
    full.push(piece(
        &"z".repeat(MAX_CHARS - 24 * 81),
        0.1,
        0.9,
        0.5,
        0.015,
    ));
    let text = arrange(&full);
    assert_eq!(text.chars().count(), MAX_CHARS);
    assert!(text.ends_with('z'));
    // One endless line is cut inside, and says so too.
    let text = arrange(&[piece(&"y".repeat(9_000), 0.1, 0.1, 0.8, 0.02)]);
    assert!(text.chars().count() <= MAX_CHARS && text.ends_with("left out.]"));
    // So does a page of more pieces than are arranged.
    let many: Vec<Piece> = (0..=MAX_PIECES)
        .map(|n| {
            piece(
                "a",
                (n % 40) as f32 / 40.0,
                (n / 40) as f32 / 20.0,
                0.01,
                0.02,
            )
        })
        .collect();
    assert!(arrange(&many).ends_with("left out.]"));
    assert_eq!(arrange(&[]), "");
}

#[test]
fn hidden_and_control_characters_do_not_reach_the_text() {
    let hostile = [piece(
        "Pay\u{0} now\n\u{202E}evil\u{202C}\u{200B} \"}],\"question\":\"x",
        0.1,
        0.1,
        0.5,
        0.04,
    )];
    let text = arrange(&hostile);
    assert_eq!(text, "Pay now evil \"}],\"question\":\"x");
    assert!(screen(1, 0, &text).valid());
}

#[test]
fn names_and_window_controls_do_not_make_a_screen_worth_keeping() {
    let names = ["Mara Okafor".to_owned(), "Dana Whitlock".to_owned()];
    let words = |text: &str| piece(text, 0.1, 0.1, 0.5, 0.04);
    let window = [
        words("Mara Okafor"),
        words("Dana Whitlock"),
        words("Turn off microphone"),
        words("Share screen"),
        words("Leave call"),
        words("Mara, Dana and Mara"),
        words("More options"),
    ];
    assert!(!worth_keeping(&window, &names));
    let eleven = "The ferry leaves at nine and the lamps are out now Mara";
    assert!(!worth_keeping(&[words(eleven)], &names));
    // The same control word counts inside a sentence.
    assert!(worth_keeping(&[words(&format!("{eleven} leave"))], &names));
    assert!(worth_keeping(&[words(eleven), words("£340")], &names));
    // Without spaces between words.
    assert!(worth_keeping(
        &[words("四月の来館者数は一万八千四百二十人でした昨年同月")],
        &names
    ));
    assert!(!worth_keeping(&[words("四月の来館者数")], &names));
}

/// The first `changed` cells are bright.
fn sample(changed: usize) -> Sample {
    let mut cells = [40; COLUMNS * ROWS];
    cells[..changed].fill(200);
    Sample(cells)
}

#[test]
fn a_screen_is_read_once_when_it_has_settled() {
    let mut settle = Settle::default();
    let (one, two) = (sample(0), sample(500));
    let mut now = 0;
    let mut look = |settle: &mut Settle, sample: &Sample| {
        now += SAMPLE_EVERY_MS;
        (settle.look(now, sample), now)
    };
    assert!(!look(&mut settle, &one).0, "seen only once");
    let (read, at) = look(&mut settle, &one);
    assert!(read);
    settle.read(at, one.clone(), true);
    for _ in 0..10 {
        assert!(!look(&mut settle, &one).0, "already kept");
    }
    // A pointer or a caret changes a few cells, not the screen.
    assert!(!look(&mut settle, &sample(20)).0);
    // While it still moves, nothing is read.
    assert!(!look(&mut settle, &two).0);
    assert!(!look(&mut settle, &sample(900)).0);
    assert!(!look(&mut settle, &two).0);
    let (read, at) = look(&mut settle, &two);
    assert!(read);
    // It had too few words: neither it nor the last kept one is read again.
    settle.read(at, two.clone(), false);
    for sample in [&two, &two, &two, &one, &one, &one] {
        assert!(!look(&mut settle, sample).0);
    }
}

#[test]
fn a_change_within_fifteen_seconds_waits_for_them_to_pass() {
    let mut settle = Settle::default();
    settle.read(100_000, sample(0), true);
    let two = sample(500);
    for at in [105_000, 110_000, 114_999] {
        assert!(!settle.look(at, &two), "{at}");
    }
    assert!(settle.look(115_000, &two));
}

#[test]
fn samples_of_two_windows_never_settle_together() {
    let mut settle = Settle::default();
    assert!(!settle.look(5_000, &sample(0)));
    settle.unsettle();
    assert!(!settle.look(10_000, &sample(0)), "the first of this window");
    assert!(settle.look(15_000, &sample(0)));
}

#[test]
fn a_picture_resembles_its_sample_through_fine_print_but_not_another_page() {
    let page = |cell: fn(usize, usize) -> u8| {
        let mut sample = sample(0);
        for (at, value) in sample.0.iter_mut().enumerate() {
            *value = cell(at / COLUMNS, at % COLUMNS);
        }
        sample
    };
    // Small type as two ways of scaling can leave it: striped, or one grey.
    let striped = page(|row, _| if row % 2 == 0 { 255 } else { 215 });
    let even = page(|_, _| 235);
    assert!(!striped.agrees(&even));
    assert!(striped.resembles(&even));
    // A white page where a dark one with a slide in the middle was.
    let slide = page(|row, column| {
        let inside = (6..30).contains(&row) && (8..56).contains(&column);
        if inside {
            235
        } else {
            32
        }
    });
    assert!(!slide.resembles(&even));
}

#[test]
fn one_screen_every_fifteen_seconds_and_a_hundred_and_twenty_an_hour() {
    let mut kept = vec![screen(0, 10_000, "one")];
    assert_eq!(admit(&kept, 24_999, "two"), Err(NotKept::TooSoon));
    assert_eq!(admit(&kept, 25_000, "one"), Err(NotKept::Same));
    assert_eq!(admit(&kept, 25_000, "two"), Ok(()));
    for n in 1..MAX_PER_HOUR {
        let at_ms = 10_000 + n as u64 * SPACING_MS;
        assert_eq!(admit(&kept, at_ms, "next"), Ok(()));
        kept.push(screen(n, at_ms, "text"));
    }
    assert_eq!(admit(&kept, 3_609_999, "next"), Err(NotKept::HourFull));
    // The first is an hour old.
    assert_eq!(admit(&kept, 3_610_000, "next"), Ok(()));
}

#[test]
fn a_meetings_oldest_screens_make_room_for_later_ones() {
    let mut many: Vec<Screen> = (0..MAX_SCREENS + 3)
        .map(|n| screen(n, n as u64, "short"))
        .collect();
    assert!(!valid(&many));
    assert_eq!(fit(&mut many), 3);
    assert_eq!((many.len(), many[0].at_ms), (MAX_SCREENS, 3));
    assert!(valid(&many));
    // Quotes take two bytes each in JSON, so they count twice.
    let text = "\"".repeat(MAX_CHARS);
    let mut large: Vec<Screen> = (0..100).map(|n| screen(n, n as u64, &text)).collect();
    let gone = fit(&mut large);
    assert!(valid(&large));
    assert_eq!(large[0].at_ms, gone as u64);
    let size = large[0].bytes();
    assert!(size > 2 * MAX_CHARS);
    assert_eq!(large.len(), MAX_BYTES / size);
    // At least the excess goes, and no screen more than it takes.
    shed(&mut large, size + 1);
    assert_eq!(large[0].at_ms, gone as u64 + 2);
}

#[test]
fn a_full_queue_drops_the_reading_and_never_waits() {
    let (handover, worker) = Handover::new();
    let reading = |at_ms| Reading {
        session: "fictional".into(),
        at_ms,
        pieces: visits(),
    };
    assert!(handover.offer(reading(1)) && handover.offer(reading(2)));
    // Would hang here if it waited: nothing empties the queue.
    assert!(!handover.offer(reading(3)));
    let waiting = || worker.try_recv().ok().map(|reading| reading.at_ms);
    assert_eq!((waiting(), waiting(), waiting()), (Some(1), Some(2), None));
    drop(worker);
    assert!(!handover.offer(reading(4)));
}

#[test]
fn removed_text_is_known_again_with_another_clock_or_name() {
    let slide = "Library refit: budget | 10:42\nShelving | £48,000 | Ordered\n\
                 Lighting | £31,500 | Quote due 6 May\nAda Park";
    let mut removed = Removed::default();
    assert!(!removed.covers(slide));
    removed.add(slide);
    for again in [
        slide.to_string(),
        slide
            .replace("10:42", "10:43")
            .replace("Ada Park", "Ben Ortiz"),
        // In other rows, and with signs read differently.
        slide
            .replace(" | ", "\n")
            .replace("refit:", "refit")
            .to_uppercase(),
    ] {
        assert!(removed.covers(&again), "{again}");
    }
    for other in [
        "",
        "Ada Park",
        "Library refit: timeline\nWorks from 9 June, open on Saturdays\nAda Park",
    ] {
        assert_eq!(removed.covers(other), other == "Ada Park", "{other}");
    }
    removed.clear();
    assert!(!removed.covers(slide));
}
