//! Opt-in native source only. A separate reviewed wrapper must hash the two
//! existing short synthetic fixtures and authorize this exact test/context.
//! No encoder, original-PCM oracle, device, output, app or provider API here.
use super::*;
use playback::decoder::{FixtureOpener, MacDecoder};
use std::{env, fs, path::PathBuf};

const REFERENCE_LIMIT: usize = 200_000;
const CALL_LIMIT: usize = 1024;
struct Fixtures {
    directory: PathBuf,
}
impl Fixtures {
    fn supplied() -> Self {
        let directory = PathBuf::from(
            env::var_os("TALKQTE_PLAYBACK_DECODER_FIXTURES")
                .expect("explicit reviewed fixture directory required"),
        );
        assert!(directory.is_absolute());
        Self {
            directory: directory.canonicalize().expect("fixture directory"),
        }
    }
}
impl FixtureOpener for Fixtures {
    fn resolve(&mut self, ticket: &Ticket, part: u32, track: Track) -> Result<PathBuf, Fault> {
        if ticket.key() != Key::new(42, 1)? || ticket.stamp() != 7 || part != 9 {
            return Err(Fault::CatalogChanged);
        }
        let name = if track == Track::Microphone {
            "synthetic-0.aac"
        } else {
            "synthetic-1.aac"
        };
        let path = self.directory.join(name);
        let metadata = fs::symlink_metadata(&path).map_err(|_| Fault::MissingSource)?;
        if !metadata.file_type().is_file() || metadata.len() > 128 * 1024 {
            return Err(Fault::Invalid);
        }
        let resolved = path.canonicalize().map_err(|_| Fault::MissingSource)?;
        if resolved.parent() != Some(self.directory.as_path()) {
            return Err(Fault::CatalogChanged);
        }
        Ok(resolved)
    }
}
type Native = MacDecoder<Fixtures, Gate>;
fn seek(d: &mut Native, track: Track, at: u64) -> Result<(), Fault> {
    let result = d.begin(&ticket(), 9, &[track], at);
    println!(
        "fixture={track:?} begin={at} result={result:?} last={:?} first_error={:?}",
        d.last_status(),
        d.first_error()
    );
    result
}
fn reference(d: &mut Native, track: Track) -> Vec<f32> {
    seek(d, track, 0).unwrap();
    let mut values = Vec::with_capacity(REFERENCE_LIMIT);
    let mut ended = false;
    let mut calls = 0;
    for _ in 0..CALL_LIMIT {
        calls += 1;
        let mut block = [0.; MAX_READ];
        let first = values.len() as u64;
        let read = d.read(track, first, &mut block);
        if read.is_err() {
            println!(
                "fixture={track:?} read_at={first} result={read:?} last={:?} first_error={:?}",
                d.last_status(),
                d.first_error()
            );
        }
        let Read::Frames { count, eof } = read.unwrap() else {
            panic!("local synchronous decoder unexpectedly Pending")
        };
        assert!(values
            .len()
            .checked_add(count)
            .is_some_and(|n| n <= REFERENCE_LIMIT));
        values.extend_from_slice(&block[..count]);
        if eof {
            ended = true;
            break;
        }
        assert!(count > 0);
    }
    println!(
        "fixture={track:?} sequential_frames={} calls={calls} ended={ended} position={:?}",
        values.len(),
        d.next_frame(track)
    );
    assert!(ended && !values.is_empty());
    d.close().unwrap();
    values
}
fn window(d: &mut Native, track: Track, at: u64, count: usize) -> Vec<f32> {
    let mut result = Vec::with_capacity(MAX_READ);
    for _ in 0..MAX_READ {
        if result.len() == count {
            break;
        }
        let mut block = [0.; MAX_READ];
        let next = at + result.len() as u64;
        let read = d.read(track, next, &mut block[..count - result.len()]);
        if read.is_err() {
            println!(
                "fixture={track:?} read_at={next} result={read:?} last={:?}",
                d.last_status()
            );
        }
        let Read::Frames { count: got, eof } = read.unwrap() else {
            panic!("Pending")
        };
        result.extend_from_slice(&block[..got]);
        if eof {
            break;
        }
        assert!(got > 0);
    }
    assert_eq!(result.len(), count);
    result
}

#[test]
#[ignore = "separate exact-fixture/context and native execution approval required"]
fn native_fixture_decoded_indices_eof_rejection_and_two_read_handles() {
    fn assert_send<T: Send>() {}
    assert_send::<Native>(); // Explicit affinity/Send bridge requires independent review.
    let gate = Gate(Arc::new(AtomicU64::new(1)));
    let process = playback::owner::ProcessOwner::isolated();
    let mut reservation = process.fixture().unwrap();
    let mut d =
        MacDecoder::new(Fixtures::supplied(), gate, reservation.decoder().unwrap()).unwrap();
    reservation.activate().unwrap();
    let microphone = reference(&mut d, Track::Microphone);
    let call = reference(&mut d, Track::Call);
    // Both short decoded references together <=1.6MiB, never duration-sized
    // storage for arbitrary media. The wrapper pins the fixed4/6s fixtures.
    for (track, expected) in [(Track::Microphone, &microphone), (Track::Call, &call)] {
        let n = expected.len() as u64;
        for at in [17, 1023, 1024, 1025, n - 1] {
            seek(&mut d, track, at).unwrap();
            let count = MAX_READ.min(expected.len() - at as usize);
            let observed = window(&mut d, track, at, count);
            let equal = observed
                .iter()
                .zip(&expected[at as usize..at as usize + count])
                .all(|(a, b)| a.to_bits() == b.to_bits());
            println!(
                "fixture={track:?} seek={at} compared={count} exact_same_decoded_indices={equal}"
            );
            assert!(equal, "same decoded reference, no shift/trim/tolerance");
            d.close().unwrap();
        }
        for at in [n, n + 1] {
            assert_eq!(seek(&mut d, track, at), Err(Fault::Mapping));
        }
    }
    let result = d.begin(&ticket(), 9, &[Track::Microphone, Track::Call], 17);
    println!(
        "paired_begin={result:?} last={:?} first_error={:?}",
        d.last_status(),
        d.first_error()
    );
    result.unwrap();
    for (track, expected) in [(Track::Microphone, &microphone), (Track::Call, &call)] {
        let observed = window(&mut d, track, 17, MAX_READ);
        assert!(observed
            .iter()
            .zip(&expected[17..17 + MAX_READ])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }
    d.close().unwrap();
    assert!(!d.quarantined());
    drop(d);
    reservation.finish().unwrap();
}
