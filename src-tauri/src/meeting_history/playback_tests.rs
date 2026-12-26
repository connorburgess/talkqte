//! Actual Store with owned fictional metadata/empty track placeholders only.
//! No codec, native opener, output, app or owner history access.
use super::{catalog_adapter::CatalogAdapter, *};
use crate::{
    audio_recording::TrackInfo,
    meeting_history::{Content, Sources, INDEX},
    playback::{core, source::Catalog, source::Part, source::Ticket, Fault},
};
use std::{collections::BTreeMap, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "talkqte-catalog-fiction-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap(); // never reuse/remove a preexisting tree
        Self(path)
    }
    fn root(&self) -> PathBuf {
        self.0.join("meetings")
    }
    fn store(&self) -> Store {
        Store::open(Some(self.root()), false)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn content() -> Content {
    Content {
        recording_ids: Vec::new(),
        transcript_cut: None,
        cue_outcomes: None,
        cue_outcome_history: None,
        started_at_ms: 1000,
        duration_ms: 1000,
        sources: Sources::Both,
        application: None,
        transcribed_by: None,
        transcript: vec![],
        speaker_names: BTreeMap::new(),
        speaker_merges: BTreeMap::new(),
        notes: "Fictional orchard review.".into(),
        focus: vec![],
        cues: vec![],
        meeting_notes: None,
        meeting_notes_edit: None,
        meeting_notes_original_retained: false,
        meeting_notes_generation: None,
        ended_automatically: None,
        microphone: None,
        gaps: vec![],
        live_list: None,
        questions_asked: None,
        notes_revision: None,
        commitments: Vec::new(),
        screens: Vec::new(),
    }
}
fn keep(store: &Store) -> String {
    store.keep("Fictional orchard", content()).unwrap().id
}
fn manifest(offset_ms: u64, lanes: &[Track]) -> Manifest {
    Manifest {
        version: 1,
        format: "aac-adts".into(),
        sample_rate: SAMPLE_RATE,
        channels: 1,
        offset_ms,
        tracks: lanes
            .iter()
            .map(|track| {
                (
                    *track,
                    TrackInfo {
                        file: track.file().into(),
                        duration_ms: 1000,
                    },
                )
            })
            .collect(),
    }
}
fn recording(store: &Store, lanes: &[Track]) -> PathBuf {
    let dir = store.new_recording_dir().unwrap();
    manifest(0, lanes).write(&dir).unwrap();
    for track in lanes {
        fs::write(dir.join(track.file()), []).unwrap();
    }
    dir
}
fn attach(store: &Store, id: &str, offset: u64, lanes: &[Track]) {
    let dir = recording(store, lanes);
    store.attach_audio(id, &dir, offset).unwrap();
    assert!(!dir.exists());
}
fn part(f: &Fixture, id: &str, physical: usize) -> PathBuf {
    f.root().join(id).join(AUDIO).join(physical.to_string())
}
fn poison_registration(store: &Store) {
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _held = store.audio_metadata.registration.lock().unwrap();
        panic!("fictional registration poison");
    }))
    .is_err());
}

#[test]
fn catalog_actual_store_maps_filtered_ordinals_and_preserves_empty_parts() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    for offset in [1000, 3000, 2000, 4000] {
        attach(&store, &id, offset, &[Track::Microphone, Track::Call]);
    }
    fs::write(part(&f, &id, 1).join(MANIFEST), b"not-json").unwrap();
    for track in [Track::Microphone, Track::Call] {
        fs::remove_file(part(&f, &id, 2).join(track.file())).unwrap();
    }
    let grant = store.prepare_audio_metadata(&id).unwrap();
    assert_eq!(
        grant
            .parts
            .iter()
            .map(|p| (p.ordinal, p.physical, p.offset_ms))
            .collect::<Vec<_>>(),
        vec![(0, 0, 1000), (1, 2, 2000), (2, 3, 4000)]
    );
    assert!(grant.parts[1].lanes.is_empty());
    assert_eq!(
        grant.parts[0]
            .lanes
            .iter()
            .map(|l| l.track)
            .collect::<Vec<_>>(),
        vec![Track::Microphone, Track::Call]
    );
    let mut catalog = CatalogAdapter::new(grant).unwrap();
    let ticket = catalog.resolve(catalog.key()).unwrap();
    assert!(ticket.parts()[1].tracks().is_empty());
    assert_eq!(
        core::plan_part(&ticket.planner(), 2500)
            .unwrap()
            .unwrap()
            .part,
        1
    );
    assert!(catalog.current(&ticket));
}
#[test]
fn catalog_missing_numbered_directory_stops_discovery_without_sorting_offsets() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    for offset in [2000, 1000, 5000] {
        attach(&store, &id, offset, &[Track::Microphone]);
    }
    fs::remove_dir_all(part(&f, &id, 2)).unwrap();
    fs::create_dir(part(&f, &id, 3)).unwrap();
    manifest(0, &[]).write(&part(&f, &id, 3)).unwrap();
    let grant = store.prepare_audio_metadata(&id).unwrap();
    assert_eq!(
        grant.parts.iter().map(|p| p.offset_ms).collect::<Vec<_>>(),
        vec![2000, 1000]
    );
    let mut catalog = CatalogAdapter::new(grant).unwrap();
    let ticket = catalog.resolve(catalog.key()).unwrap();
    assert_eq!(
        core::plan_part(&ticket.planner(), 2500)
            .unwrap()
            .unwrap()
            .part,
        1
    );
    assert_eq!(
        core::plan_part(&ticket.planner(), 0).unwrap().unwrap().part,
        0
    );
}
#[test]
fn catalog_fixed_names_ignore_untrusted_manifest_file_strings_and_never_decode() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[Track::Microphone]);
    let mut m = manifest(0, &[Track::Microphone]);
    m.tracks.get_mut(&Track::Microphone).unwrap().file = "../../fictional-other.aac".into();
    m.write(&part(&f, &id, 0)).unwrap();
    let grant = store.prepare_audio_metadata(&id).unwrap();
    assert_eq!(grant.parts[0].lanes[0].observation.bytes, 0);
    assert_eq!(grant.parts[0].lanes[0].duration_ms, 1000);
    assert!(grant.parts[0].manifest.bytes <= MAX_MANIFEST_BYTES);
    assert_eq!(
        grant.root_observation,
        Observation::of(&directory(&f.root()).unwrap())
    );
    fs::remove_file(part(&f, &id, 0).join(Track::Microphone.file())).unwrap();
    assert!(store.prepare_audio_metadata(&id).unwrap().parts[0]
        .lanes
        .is_empty());
}
#[test]
fn catalog_bad_audio_is_bounded_and_preserves_primary_meeting() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[Track::Microphone]);
    let before = store.open_meeting(&id).unwrap();
    for which in 0..5 {
        let mut m = manifest(0, &[Track::Microphone]);
        match which {
            0 => m.format = "other".into(),
            1 => m.sample_rate = 48000,
            2 => m.channels = 2,
            3 => m.offset_ms = u64::MAX,
            _ => m.tracks.get_mut(&Track::Microphone).unwrap().duration_ms = u64::MAX,
        }
        m.write(&part(&f, &id, 0)).unwrap();
        assert!(matches!(
            store.prepare_audio_metadata(&id),
            Err(Error::Unreadable)
        ));
        assert_eq!(store.open_meeting(&id).unwrap(), before);
    }
    fs::write(
        part(&f, &id, 0).join(MANIFEST),
        vec![b' '; MAX_MANIFEST_BYTES as usize + 1],
    )
    .unwrap();
    assert!(matches!(
        store.prepare_audio_metadata(&id),
        Err(Error::Unreadable)
    ));
    assert_eq!(store.open_meeting(&id).unwrap(), before);
    let biggest = manifest(u64::MAX, &[Track::Microphone, Track::Call]);
    assert!(serde_json::to_vec_pretty(&biggest).unwrap().len() < MAX_MANIFEST_BYTES as usize);
}
#[test]
fn catalog_actual_store_refuses_off_lab_newer_unlisted_and_invalid_ids() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    assert!(matches!(
        store.prepare_audio_metadata("../outside"),
        Err(Error::Missing)
    ));
    assert!(matches!(
        Store::open(None, false).prepare_audio_metadata(&id),
        Err(Error::Off)
    ));
    assert!(matches!(
        Store::open(Some(f.root()), true).prepare_audio_metadata(&id),
        Err(Error::Off)
    ));
    let index = fs::read(f.root().join(INDEX)).unwrap();
    fs::write(f.root().join(INDEX), br#"{"version":1,"meetings":[]}"#).unwrap();
    assert!(matches!(
        store.prepare_audio_metadata(&id),
        Err(Error::Missing)
    ));
    fs::write(f.root().join(INDEX), br#"{"version":2,"meetings":[]}"#).unwrap();
    assert!(matches!(
        store.prepare_audio_metadata(&id),
        Err(Error::Newer)
    ));
    fs::write(f.root().join(INDEX), index).unwrap();
}
#[test]
fn catalog_attach_revokes_only_matching_snapshot_and_keeps_resume_offset_once() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    let other = keep(&store);
    attach(&store, &id, 0, &[Track::Microphone]);
    let old = store.prepare_audio_metadata(&id).unwrap();
    let revision = store.open_meeting(&id).unwrap().revision;
    attach(&store, &other, 0, &[Track::Call]);
    assert!(old.current());
    attach(&store, &id, 720000, &[Track::Call]);
    assert!(!old.current());
    assert_eq!(store.open_meeting(&id).unwrap().revision, revision);
    let grant = store.prepare_audio_metadata(&id).unwrap();
    assert_eq!(grant.parts[1].offset_ms, 720000);
    let mut catalog = CatalogAdapter::new(grant).unwrap();
    let ticket = catalog.resolve(catalog.key()).unwrap();
    let target = core::plan_part(&ticket.planner(), 720017).unwrap().unwrap();
    assert_eq!(
        (target.part, target.offset_ms, target.frame),
        (1, 720000, 272)
    );
    assert_eq!(
        core::position_ms(target.offset_ms, target.frame).unwrap(),
        720017
    );
}
#[test]
fn catalog_metadata_edits_and_failed_early_attach_do_not_revoke_audio() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[Track::Call]);
    let grant = store.prepare_audio_metadata(&id).unwrap();
    store.rename(&id, "Fictional renamed orchard").unwrap();
    store.create_folder("Fictional folder").unwrap();
    store.set_folder(&id, Some("Fictional folder")).unwrap();
    store.set_archived(&id, true).unwrap();
    assert!(grant.current());
    let missing = f.0.join("not-a-recording");
    assert_eq!(store.attach_audio(&id, &missing, 0), Err(Error::Missing));
    assert!(grant.current());
    let bad = store.new_recording_dir().unwrap();
    assert_eq!(store.attach_audio(&id, &bad, 0), Err(Error::Unreadable));
    assert!(grant.current());
    assert!(bad.exists()); // Store caller retains its preexisting discard choice
}
#[test]
fn catalog_registration_replacement_and_numeric_tampering_cannot_adopt_scope() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[Track::Microphone]);
    let old = store.prepare_audio_metadata(&id).unwrap();
    let grant = store.prepare_audio_metadata(&id).unwrap();
    assert!(!old.current());
    let scope = grant.store.clone();
    let mut catalog = CatalogAdapter::new(grant).unwrap();
    let key = catalog.key();
    let ticket = catalog.resolve(key).unwrap();
    let changed = Ticket::validated(
        key,
        ticket.stamp(),
        vec![Part::new(77, 0, vec![core::Track::Call]).unwrap()],
    )
    .unwrap();
    assert!(!catalog.current(&changed));
    let reopened = f.store();
    let other = reopened.prepare_audio_metadata(&id).unwrap();
    assert!(!Arc::ptr_eq(&scope, &other.store));
    assert_ne!(key.id(), other.serial);
    let mut foreign = CatalogAdapter::new(other).unwrap();
    assert!(matches!(foreign.resolve(key), Err(Fault::CatalogChanged)));
    assert!(catalog.current(&ticket)); // separate Store instances are NOT coordinated
    store.delete(&id).unwrap();
    assert!(!catalog.current(&ticket));
}
#[test]
fn catalog_poison_observer_cannot_add_attachment_or_delete_errors() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let grant = store.prepare_audio_metadata(&id).unwrap();
    poison_registration(&store);
    let next = recording(&store, &[Track::Call]);
    assert_eq!(store.attach_audio(&id, &next, 1000), Ok(()));
    assert!(!next.exists());
    assert!(!grant.current());
    assert!(matches!(
        store.prepare_audio_metadata(&id),
        Err(Error::Unreadable)
    ));
    assert_eq!(store.delete(&id), Ok(()));
    assert!(!f.root().join(&id).exists());
}
#[test]
fn catalog_delete_failure_before_mutation_keeps_snapshot_and_content() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let grant = store.prepare_audio_metadata(&id).unwrap();
    let before = store.open_meeting(&id).unwrap();
    let blocker = f
        .root()
        .join(format!(".{INDEX}.{}.tmp", std::process::id()));
    fs::create_dir(&blocker).unwrap();
    assert_eq!(store.delete(&id), Err(Error::Write));
    assert!(grant.current());
    assert_eq!(store.open_meeting(&id).unwrap(), before);
    fs::remove_dir(blocker).unwrap();
    assert_eq!(store.delete(&id), Ok(()));
    assert!(!grant.current());
}
#[test]
fn catalog_failed_directory_delete_revokes_without_claiming_success() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let grant = store.prepare_audio_metadata(&id).unwrap();
    let before = fs::read(f.root().join(INDEX)).unwrap();
    fs::remove_dir_all(f.root().join(&id)).unwrap();
    fs::write(f.root().join(&id), b"fictional damaged directory").unwrap();
    assert_eq!(store.delete(&id), Err(Error::Write));
    assert!(!grant.current());
    assert_eq!(fs::read(f.root().join(INDEX)).unwrap(), before);
}
#[test]
fn catalog_delete_all_retains_newer_history_and_recovery_cleanup_semantics() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let grant = store.prepare_audio_metadata(&id).unwrap();
    let recording = recording(&store, &[]);
    fs::write(
        f.root().join("recovery.json"),
        b"fictional recovery placeholder",
    )
    .unwrap();
    poison_registration(&store);
    fs::write(f.root().join(INDEX), br#"{"version":2,"meetings":[]}"#).unwrap();
    assert_eq!(store.delete_all(), Ok(0));
    assert!(!grant.current());
    assert!(!recording.exists());
    assert!(!f.root().exists());
    let next = keep(&store);
    assert_ne!(id, next);
    attach(&store, &next, 0, &[]);
    assert!(matches!(
        store.prepare_audio_metadata(&next),
        Err(Error::Unreadable)
    ));
}
#[test]
fn catalog_checked_serial_exhaustion_never_wraps_or_resets() {
    let counter = AtomicU64::new(u64::MAX - 1);
    assert_eq!(issue_serial(&counter), Ok(u64::MAX - 1));
    assert_eq!(issue_serial(&counter), Err(Error::Unreadable));
    assert_eq!(counter.load(Ordering::Acquire), u64::MAX);
    assert_eq!(issue_serial(&AtomicU64::new(0)), Err(Error::Unreadable));
}
#[test]
fn catalog_part_limit_and_metadata_observations_stay_bounded() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    for i in 0..MAX_AUDIO_PARTS {
        attach(
            &store,
            &id,
            i as u64 * 1000,
            &[Track::Microphone, Track::Call],
        );
    }
    let grant = store.prepare_audio_metadata(&id).unwrap();
    assert_eq!(grant.parts.len(), 100);
    assert_eq!(
        grant.parts.iter().map(|p| p.lanes.len()).sum::<usize>(),
        200
    );
    let dir = recording(&store, &[]);
    assert_eq!(store.attach_audio(&id, &dir, 0), Err(Error::Full));
    assert!(grant.current());
    assert!(dir.exists());
    // Observations describe metadata, not the identity of a framework handle.
    let before = grant.parts[0].lanes[0].observation.clone();
    fs::write(
        part(&f, &id, 0).join(Track::Microphone.file()),
        b"fictional replacement bytes",
    )
    .unwrap();
    let after = store.prepare_audio_metadata(&id).unwrap();
    assert_ne!(before, after.parts[0].lanes[0].observation);
    assert!(!grant.current());
}
#[cfg(unix)]
#[test]
fn catalog_refuses_symlink_components_without_opening_track_payloads() {
    use std::os::unix::fs::symlink;
    for component in ["track", "manifest", "part", "audio", "meeting", "root"] {
        let f = Fixture::new();
        let store = f.store();
        let id = keep(&store);
        attach(&store, &id, 0, &[Track::Microphone]);
        let target = match component {
            "track" => part(&f, &id, 0).join(Track::Microphone.file()),
            "manifest" => part(&f, &id, 0).join(MANIFEST),
            "part" => part(&f, &id, 0),
            "audio" => f.root().join(&id).join(AUDIO),
            "meeting" => f.root().join(&id),
            _ => f.root(),
        };
        let moved = f.0.join("fictional-symlink-target");
        fs::rename(&target, &moved).unwrap();
        symlink(&moved, &target).unwrap();
        assert!(store.prepare_audio_metadata(&id).is_err(), "{component}");
    }
}

#[test]
fn catalog_poisoned_registration_invalidates_retained_view_before_another_mutation() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let grant = store.prepare_audio_metadata(&id).unwrap();
    poison_registration(&store);
    assert!(!grant.current());
    // A latched bookkeeping failure still adds no error to existing deletion.
    assert_eq!(store.delete_all(), Ok(1));
    assert!(!f.root().exists());
}

// Teardown-only fake adapters: actual Store binding + actual managed Worker,
// with no decoder begin, track read, renderer conversion or native output.
struct ReceiptCatalog;
impl crate::playback::source::Catalog for ReceiptCatalog {
    fn resolve(&mut self, _: crate::playback::source::Key) -> Result<Ticket, Fault> {
        Err(Fault::MissingSource)
    }
    fn current(&mut self, _: &Ticket) -> bool {
        false
    }
}
struct ReceiptDecoder(crate::playback::owner::DecoderPermit);
impl crate::playback::source::Decoder for ReceiptDecoder {
    fn begin(&mut self, _: &Ticket, _: u32, _: &[core::Track], _: u64) -> Result<(), Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn read(
        &mut self,
        _: core::Track,
        _: u64,
        _: &mut [f32],
    ) -> Result<crate::playback::source::Read, Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn close(&mut self) -> Result<(), Fault> {
        self.0.cleanup_thread()?;
        self.0.confirm_closed();
        Ok(())
    }
}
impl Drop for ReceiptDecoder {
    fn drop(&mut self) {
        if <Self as crate::playback::source::Decoder>::close(self).is_err() {
            self.0.poison();
        }
    }
}
struct ReceiptRenderer;
impl crate::playback::output::Renderer for ReceiptRenderer {
    fn begin(
        &mut self,
        _: crate::playback::output::RenderRequest,
    ) -> Result<crate::playback::output::Mapping, Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn process(
        &mut self,
        _: &[[f32; 2]],
        _: &mut [[f32; 2]],
    ) -> Result<crate::playback::output::Converted, Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn drain(
        &mut self,
        _: u64,
        _: core::End,
        _: &mut [[f32; 2]],
    ) -> Result<crate::playback::output::Drain, Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn close(&mut self) -> Result<(), Fault> {
        Ok(())
    }
}
struct ReceiptBackend;
impl crate::playback::output::Backend for ReceiptBackend {
    fn prepare(
        &mut self,
        _: crate::playback::output::Mapping,
    ) -> Result<crate::playback::output::Prepared, Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn stop(&mut self) -> crate::playback::output::Stopped {
        crate::playback::output::Stopped::Confirmed
    }
    fn retire(&mut self) -> crate::playback::output::Stopped {
        crate::playback::output::Stopped::Confirmed
    }
}
type ReceiptWorker = crate::playback::worker::Worker<
    ReceiptCatalog,
    ReceiptDecoder,
    ReceiptRenderer,
    ReceiptBackend,
>;
type ReceiptGraph = (
    crate::playback::owner::ProcessOwner,
    crate::playback::controller::Controller,
    ReceiptWorker,
    crate::playback::handoff::Output,
    BoundAssociation,
);
fn bound_graph(store: &Store, grant: PreparedGrant) -> ReceiptGraph {
    let owner = crate::playback::owner::ProcessOwner::isolated();
    let mut association = None;
    let (control, worker, output) = owner
        .create(|mut permit| {
            let binding = permit.take_binding()?; // owner lock is outside Store binder
            let bound = store
                .bind_audio_metadata(grant, binding)
                .map_err(|_| Fault::CatalogChanged)?;
            association = Some(bound); // publish to caller BEFORE factory returns/live()
            Ok((
                ReceiptCatalog,
                ReceiptDecoder(permit),
                ReceiptRenderer,
                ReceiptBackend,
            ))
        })
        .unwrap();
    (owner, control, worker, output, association.unwrap())
}
fn finish_graph(graph: ReceiptGraph) -> (BoundAssociation, RetirementReceipt) {
    let (owner, control, mut worker, output, association) = graph;
    assert_eq!(owner.status(), crate::playback::owner::Status::Live);
    control.shutdown().unwrap();
    assert_eq!(worker.step(), crate::playback::worker::Step::Stopping);
    drop(output);
    assert_eq!(worker.step(), crate::playback::worker::Step::Retired);
    let receipt = worker.finish_retirement().unwrap();
    assert_eq!(owner.status(), crate::playback::owner::Status::Idle);
    (association, receipt)
}
#[test]
fn binding_actual_store_prebuilt_association_accepts_only_consuming_graph_receipt() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let before = fs::read(f.root().join(INDEX)).unwrap();
    let graph = bound_graph(&store, store.prepare_audio_metadata(&id).unwrap());
    assert!(Arc::ptr_eq(&graph.4.grant.store, &store.audio_metadata));
    let (association, receipt) = finish_graph(graph);
    assert_eq!(association.confirm(&store, receipt), Ok(()));
    assert_eq!(fs::read(f.root().join(INDEX)).unwrap(), before);
    assert!(store.open_meeting(&id).is_ok()); // no Delete or reader activation
}
#[test]
fn binding_foreign_store_with_identical_root_path_cannot_adopt_grant_or_receipt() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let other = f.store();
    let owner = crate::playback::owner::ProcessOwner::isolated();
    let mut fixture = owner.fixture().unwrap();
    let mut decoder = fixture.decoder().unwrap();
    let grant = store.prepare_audio_metadata(&id).unwrap();
    let token = decoder.take_binding().unwrap();
    assert!(matches!(
        other.bind_audio_metadata(grant, token),
        Err(Error::Revision)
    ));
    assert!(matches!(decoder.take_binding(), Err(Fault::Busy))); // failure burns authority
    fixture.activate().unwrap();
    drop(decoder);
    fixture.finish().unwrap();
    let graph = bound_graph(&store, store.prepare_audio_metadata(&id).unwrap());
    let (association, receipt) = finish_graph(graph);
    assert_eq!(association.confirm(&other, receipt), Err(Error::Revision));
    assert!(other.open_meeting(&id).is_ok());
}
#[test]
fn binding_replaced_or_revoked_metadata_cannot_be_committed() {
    for replaced in [false, true] {
        let f = Fixture::new();
        let store = f.store();
        let id = keep(&store);
        attach(&store, &id, 0, &[]);
        let stale = store.prepare_audio_metadata(&id).unwrap();
        if replaced {
            drop(store.prepare_audio_metadata(&id).unwrap());
        } else {
            attach(&store, &id, 1000, &[]);
        }
        let owner = crate::playback::owner::ProcessOwner::isolated();
        let mut fixture = owner.fixture().unwrap();
        let mut decoder = fixture.decoder().unwrap();
        let token = decoder.take_binding().unwrap();
        assert!(matches!(
            store.bind_audio_metadata(stale, token),
            Err(Error::Revision)
        ));
        assert!(matches!(decoder.take_binding(), Err(Fault::Busy)));
        fixture.activate().unwrap();
        drop(decoder);
        fixture.finish().unwrap();
        assert!(store.open_meeting(&id).is_ok());
    }
}
#[test]
fn binding_wrong_session_receipt_cannot_confirm_current_association() {
    let a = Fixture::new();
    let b = Fixture::new();
    let sa = a.store();
    let sb = b.store();
    let ia = keep(&sa);
    let ib = keep(&sb);
    attach(&sa, &ia, 0, &[]);
    attach(&sb, &ib, 0, &[]);
    let ga = bound_graph(&sa, sa.prepare_audio_metadata(&ia).unwrap());
    let gb = bound_graph(&sb, sb.prepare_audio_metadata(&ib).unwrap());
    let (scope_a, receipt_a) = finish_graph(ga);
    let (scope_b, receipt_b) = finish_graph(gb);
    assert_eq!(scope_a.confirm(&sa, receipt_b), Err(Error::Revision));
    assert_eq!(scope_b.confirm(&sb, receipt_a), Err(Error::Revision));
    assert!(sa.open_meeting(&ia).is_ok() && sb.open_meeting(&ib).is_ok());
}
#[test]
fn binding_old_receipt_cannot_confirm_recreated_root_new_grant() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let old = bound_graph(&store, store.prepare_audio_metadata(&id).unwrap());
    assert_eq!(store.delete_all(), Ok(1)); // existing DeleteAll is NOT gated
    let next = keep(&store);
    attach(&store, &next, 0, &[]);
    let newer = bound_graph(&store, store.prepare_audio_metadata(&next).unwrap());
    let (old_scope, old_receipt) = finish_graph(old);
    let (new_scope, new_receipt) = finish_graph(newer);
    assert_eq!(new_scope.confirm(&store, old_receipt), Err(Error::Revision));
    assert_eq!(old_scope.confirm(&store, new_receipt), Err(Error::Revision));
    assert!(store.open_meeting(&next).is_ok());
}
#[test]
fn binding_receipt_drop_does_not_release_metadata_or_change_mutation_policy() {
    let f = Fixture::new();
    let store = f.store();
    let id = keep(&store);
    attach(&store, &id, 0, &[]);
    let graph = bound_graph(&store, store.prepare_audio_metadata(&id).unwrap());
    let (association, receipt) = finish_graph(graph);
    drop(receipt);
    assert!(association.grant.current());
    attach(&store, &id, 1000, &[]);
    assert!(!association.grant.current());
    drop(association);
    assert_eq!(store.delete(&id), Ok(()));
}
