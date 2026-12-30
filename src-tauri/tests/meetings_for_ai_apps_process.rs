//! `talkqte mcp` as an AI app starts it: the real executable, its standard
//! input and output as pipes, on a made-up data folder in a temporary place.
//!
//! This is the check that the mode is chosen before the app starts: the
//! process answers, writes nothing, and ends when its input closes. An app
//! that had started would do none of that.
//!
//! Debug builds only: the folder is named through a setting that a release
//! build ignores, and this must never read a person's own meetings.
#![cfg(debug_assertions)]

use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use talkqte_lib::{
    meeting_history::{Content, Line, Store},
    settings,
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "talkqte-ai-apps-process-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn snapshot(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        fn walk(folder: &Path, out: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    out.insert(path.clone(), None);
                    walk(&path, out);
                } else {
                    out.insert(path.clone(), Some(std::fs::read(&path).unwrap()));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.0, &mut out);
        out
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the process wrote for `input`, once it has ended by itself.
fn run(data: &Path, home: &Path, input: &str) -> (Vec<Value>, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_talkqte"));
    command
        .arg("mcp")
        .env("TALKQTE_DEV_MCP_DATA_DIR", data)
        // Nothing of the person's is in reach even if the setting above
        // were ignored.
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .current_dir(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("TALKQTE_") {
            command.env_remove(name);
        }
    }
    command.env("TALKQTE_DEV_MCP_DATA_DIR", data);
    let mut child = command.spawn().expect("the executable starts");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out = std::thread::spawn(move || {
        let mut text = String::new();
        stdout.read_to_string(&mut text).unwrap();
        text
    });
    let err = std::thread::spawn(move || {
        let mut text = String::new();
        stderr.read_to_string(&mut text).unwrap();
        text
    });
    stdin.write_all(input.as_bytes()).unwrap();
    // The client closes its end. Nothing else tells the process to stop.
    drop(stdin);
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the process did not end when its input closed");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status}");
    let replies = out
        .join()
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is one JSON message"))
        .collect();
    (replies, err.join().unwrap())
}

fn lines(requests: &[Value]) -> String {
    requests
        .iter()
        .map(|request| format!("{request}\n"))
        .collect()
}

#[test]
fn started_with_mcp_the_executable_answers_over_pipes_writes_nothing_and_ends_when_input_closes() {
    let folder = Folder::new("exchange");
    let data = folder.0.join("data-folder");
    let home = folder.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let app = Store::open(Some(data.join("meetings")), false);
    let content = |text: &str| Content {
        started_at_ms: 1_772_550_000_000,
        duration_ms: 600_000,
        transcript: vec![Line {
            at_ms: 4_000,
            end_ms: None,
            label: None,
            echo: false,
            marked: false,
            speaker_id: None,
            text: text.into(),
        }],
        ..Content::default()
    };
    let shared = app
        .keep("Supplier call", content("We go with Marlow Kitchen."))
        .unwrap()
        .id;
    app.set_shared_with_ai_apps(&shared, true).unwrap();
    let private = app
        .keep("Private review", content("Marlow is over budget."))
        .unwrap()
        .id;
    drop(app);

    let call = |id: u64, name: &str, arguments: Value| {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": { "name": name, "arguments": arguments } })
    };
    let input = lines(&[
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": { "protocolVersion": "2025-11-25", "capabilities": {},
                            "clientInfo": { "name": "FictionalClient", "version": "1.0.0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        call(1, "list_shared_meetings", json!({})),
        call(2, "read_shared_meeting", json!({ "id": shared })),
        call(3, "read_shared_meeting", json!({ "id": private })),
        call(4, "search_shared_meetings", json!({ "query": "marlow" })),
    ]);

    // Off, as it is until a person turns it on: one sentence, no meeting.
    let before = folder.snapshot();
    let (replies, stderr) = run(&data, &home, &input);
    assert_eq!(stderr, "", "nothing is written to standard error");
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[0]["result"]["capabilities"], json!({ "tools": {} }));
    for reply in &replies[1..] {
        assert_eq!(reply["result"]["isError"], true);
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("is off in TalkQTE"), "{text}");
        assert!(!reply.to_string().contains("Marlow") && !reply.to_string().contains("Supplier"));
    }
    assert_eq!(folder.snapshot(), before, "nothing was written or made");

    // Turned on: the shared meeting, and only it.
    settings::write(
        &data.join(settings::FILE_NAME),
        &settings::Settings {
            meetings_for_ai_apps: true,
            ..settings::Settings::default()
        },
    )
    .unwrap();
    let before = folder.snapshot();
    let (replies, stderr) = run(&data, &home, &input);
    assert_eq!(stderr, "");
    assert_eq!(replies.len(), 5);
    let text = |reply: &Value| -> Value {
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let list = text(&replies[1]);
    assert_eq!(list["total"], 1);
    assert_eq!(list["meetings"][0]["title"], "Supplier call");
    assert_eq!(
        text(&replies[2])["lines"][0]["text"],
        "We go with Marlow Kitchen."
    );
    assert_eq!(replies[3]["result"]["isError"], true);
    assert_eq!(text(&replies[4])["hits"].as_array().unwrap().len(), 1);
    for reply in &replies {
        assert!(!reply.to_string().contains("over budget"));
        assert!(!reply.to_string().contains("Private review"));
    }
    assert_eq!(folder.snapshot(), before, "nothing was written or made");

    // Input that closes at once: it ends, having said nothing.
    let (replies, stderr) = run(&data, &home, "");
    assert!(replies.is_empty() && stderr.is_empty());
    assert_eq!(folder.snapshot(), before);
}

/// Writes three made-up data folders for trying a real MCP client by hand
/// against a debug build (`TALKQTE_DEV_MCP_DATA_DIR`): the feature off, on
/// with nothing shared, and on with one of two meetings shared. Run it with
/// `TALKQTE_CLIENT_CHECK_DIR` naming a folder that is empty or not there
/// yet: it refuses any other, so that it cannot write into a real one.
/// `docs/meetings-for-ai-apps.md` says how it was used.
#[test]
#[ignore = "writes made-up folders for a manual client check"]
fn write_made_up_folders_for_a_client_check() {
    let root = PathBuf::from(
        std::env::var_os("TALKQTE_CLIENT_CHECK_DIR").expect("TALKQTE_CLIENT_CHECK_DIR is set"),
    );
    std::fs::create_dir_all(&root).unwrap();
    assert!(
        std::fs::read_dir(&root).unwrap().next().is_none(),
        "{} is not empty",
        root.display()
    );
    let content = |started_at_ms: u64, lines: &[&str]| Content {
        started_at_ms,
        duration_ms: 600_000,
        notes: "Made-up notes for a client check.".into(),
        transcript: lines
            .iter()
            .enumerate()
            .map(|(index, text)| Line {
                at_ms: 4_000 * (index as u64 + 1),
                end_ms: None,
                label: None,
                echo: false,
                marked: index == 0,
                speaker_id: None,
                text: (*text).into(),
            })
            .collect(),
        ..Content::default()
    };
    for (name, on, share) in [
        ("off", false, false),
        ("on-none-shared", true, false),
        ("on-one-shared", true, true),
    ] {
        let data = root.join(name);
        std::fs::create_dir_all(&data).unwrap();
        let app = Store::open(Some(data.join("meetings")), false);
        let supplier = app
            .keep(
                "Supplier call",
                content(
                    1_772_550_000_000,
                    &["We go with Marlow Kitchen.", "Marlow ships on Thursday."],
                ),
            )
            .unwrap()
            .id;
        app.keep(
            "Private review",
            content(1_772_700_000_000, &["Marlow is over budget."]),
        )
        .unwrap();
        if share {
            app.set_shared_with_ai_apps(&supplier, true).unwrap();
        }
        if on {
            settings::write(
                &data.join(settings::FILE_NAME),
                &settings::Settings {
                    meetings_for_ai_apps: true,
                    ..settings::Settings::default()
                },
            )
            .unwrap();
        }
        // For the person running the check: the ID to ask for.
        println!("{name}: Supplier call is {supplier}");
    }
}
