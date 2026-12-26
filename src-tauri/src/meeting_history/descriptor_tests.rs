//! Authored D1 tests. Owned fictional Store/bytes only, never AAC/device output.
use super::*;
use crate::{
    audio_recording::{Manifest, TrackInfo, SAMPLE_RATE},
    meeting_history::{Content, Sources},
    playback::{
        core,
        owner::{Fixture as OwnerFixture, ProcessOwner, Status},
        Fault,
    },
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
};

pub(super) struct Seed {
    pub(super) base: PathBuf,
    pub(super) store: Arc<Store>,
    pub(super) id: String,
}
impl Seed {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let base = std::env::temp_dir().join(format!(
            "talkqte-descriptor-fiction-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&base).unwrap(); // never adopt a preexisting tree
        let store = Arc::new(Store::open(Some(base.join("meetings")), false));
        let content = Content {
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
            notes: "Fictional orchard reader fixture.".into(),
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
        };
        let id = store.keep("Fictional orchard", content).unwrap().id;
        Self { base, store, id }
    }
    pub(super) fn part(&self, physical: u32) -> PathBuf {
        self.base
            .join("meetings")
            .join(&self.id)
            .join(AUDIO)
            .join(physical.to_string())
    }
    pub(super) fn add(&self, offset: u64, selected: &[Track]) {
        let folder = self.store.new_recording_dir().unwrap();
        let manifest = Manifest {
            version: 1,
            format: "aac-adts".into(),
            sample_rate: SAMPLE_RATE,
            channels: 1,
            offset_ms: offset,
            tracks: selected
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
        };
        manifest.write(&folder).unwrap();
        for track in selected {
            // Deliberately NOT encoded media: D1 exercises positional bytes,
            // metadata and ownership. No decoder is called by these cases.
            fs::write(
                folder.join(track.file()),
                match track {
                    Track::Microphone => b"fictional microphone".as_slice(),
                    Track::Call => b"fictional call".as_slice(),
                },
            )
            .unwrap();
        }
        self.store.attach_audio(&self.id, &folder, offset).unwrap();
    }
    pub(super) fn grant(&self) -> PreparedGrant {
        self.store.prepare_audio_metadata(&self.id).unwrap()
    }
    fn live(&self, selected: &[Track]) -> Live {
        let (owner, fixture, mut bundle, binding) = construction();
        let control = bundle
            .admit_fixture(&self.store, &self.base, self.grant(), binding, 0, selected)
            .unwrap();
        fixture.activate().unwrap();
        fixture.arm_for_test(1).unwrap();
        Live {
            owner,
            fixture: Arc::new(fixture),
            bundle,
            control,
        }
    }
}
impl Drop for Seed {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.base).unwrap();
    }
}
fn construction() -> (
    Arc<ProcessOwner>,
    OwnerFixture,
    DescriptorPreparation,
    BindingPermit,
) {
    let owner = Arc::new(ProcessOwner::isolated());
    let mut fixture = owner.fixture().unwrap();
    let mut permit = fixture.decoder().unwrap();
    let binding = permit.take_binding().unwrap();
    (owner, fixture, DescriptorPreparation::new(permit), binding)
}
struct Live {
    owner: Arc<ProcessOwner>,
    fixture: Arc<OwnerFixture>,
    bundle: DescriptorPreparation,
    control: Control,
}
impl Live {
    fn finish(mut self) {
        self.bundle.close().unwrap();
        assert_eq!(self.bundle.count(), 0);
        drop(self.bundle);
        drop(self.control);
        Arc::try_unwrap(self.fixture)
            .ok()
            .unwrap()
            .finish()
            .unwrap();
        assert_eq!(self.owner.status(), Status::Idle);
    }
}
fn close_failed(mut bundle: DescriptorPreparation, fixture: OwnerFixture) {
    bundle.close().unwrap();
    assert_eq!(bundle.count(), 0);
    drop(bundle);
    drop(fixture); // unresolved construction has no retirement receipt
}

#[test]
fn descriptor_actual_store_pair_has_checked_size_positional_reads_and_byte_eof() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone, Track::Call]);
    let mut live = seed.live(&[Track::Microphone, Track::Call]);
    let operation = live.bundle.operation().unwrap();
    assert_eq!(live.bundle.extent(&operation, Track::Microphone), Ok(20));
    let mut bytes = [0; 10];
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 10, &mut bytes),
        Ok(10)
    );
    assert_eq!(&bytes, b"microphone");
    assert_eq!(
        live.bundle.read_at(&operation, Track::Call, 0, &mut bytes),
        Ok(10)
    );
    assert_eq!(&bytes, b"fictional ");
    assert_eq!(
        live.bundle
            .validate_position(&operation, Track::Microphone, 20),
        Ok(())
    );
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 20, &mut bytes),
        Ok(0)
    );
    assert_eq!(bytes, [0; 10]);
    assert_eq!(
        live.bundle
            .validate_position(&operation, Track::Microphone, 21),
        Err(ReadError::Bounds)
    );
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, u64::MAX, &mut bytes),
        Err(ReadError::Bounds)
    );
    assert!(live.bundle.peak <= FD_SLOTS);
    drop(operation);
    live.finish();
}
#[test]
fn descriptor_transfer_limit_rejects_instead_of_inventing_eof() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let mut live = seed.live(&[Track::Microphone]);
    let operation = live.bundle.operation().unwrap();
    let mut bytes = vec![1; MAX_TRANSFER + 1];
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 0, &mut bytes),
        Err(ReadError::Bounds)
    );
    assert!(bytes.iter().all(|b| *b == 1)); // rejected capacity is not touched
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 0, &mut []),
        Ok(0)
    );
    drop(operation);
    live.finish();
}
#[test]
fn descriptor_selected_lane_cannot_read_an_unselected_sibling() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone, Track::Call]);
    let mut live = seed.live(&[Track::Call]);
    let operation = live.bundle.operation().unwrap();
    assert_eq!(live.bundle.count(), 2); // root + exactly one selected track
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 0, &mut [0; 1]),
        Err(ReadError::Missing)
    );
    assert_eq!(live.bundle.extent(&operation, Track::Call), Ok(14));
    drop(operation);
    live.finish();
}
#[test]
fn descriptor_uses_same_filtered_ordinal_mapping_and_keeps_empty_parts() {
    let seed = Seed::new();
    for offset in [0, 1000, 2000, 3000] {
        seed.add(offset, &[Track::Microphone]);
    }
    fs::write(seed.part(1).join(MANIFEST), b"invalid json").unwrap();
    fs::remove_file(seed.part(2).join(Track::Microphone.file())).unwrap();
    fs::write(
        seed.part(3).join(Track::Microphone.file()),
        b"last fictional part",
    )
    .unwrap();
    let mut live = seed.live(&[Track::Microphone]);
    let operation = live.bundle.operation().unwrap();
    assert_eq!(
        live.bundle.select_part(&operation, 1, &[Track::Microphone]),
        Err(ReadError::Missing)
    );
    // Ordinal1 is empty physical2, NOT a request to silently pick physical3.
    assert_eq!(
        live.bundle.select_part(&operation, 2, &[Track::Microphone]),
        Ok(())
    );
    let mut bytes = [0; 4];
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 0, &mut bytes),
        Ok(4)
    );
    assert_eq!(&bytes, b"last");
    drop(operation);
    live.finish();
}
#[test]
fn descriptor_root_identity_rejects_recreated_path_before_binding() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let grant = seed.grant();
    fs::rename(seed.base.join("meetings"), seed.base.join("old-root")).unwrap();
    fs::create_dir(seed.base.join("meetings")).unwrap();
    let (_, fixture, mut bundle, binding) = construction();
    assert!(matches!(
        bundle.admit_fixture(
            &seed.store,
            &seed.base,
            grant,
            binding,
            0,
            &[Track::Microphone]
        ),
        Err(Error::Revision)
    ));
    assert_eq!(bundle.acquisitions, 2);
    close_failed(bundle, fixture);
}
#[test]
fn descriptor_benign_index_replacement_does_not_require_directory_mtime_equality() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let grant = seed.grant();
    seed.store
        .rename(&seed.id, "Fictional renamed orchard")
        .unwrap();
    let (_, fixture, mut bundle, binding) = construction();
    let control = bundle
        .admit_fixture(
            &seed.store,
            &seed.base,
            grant,
            binding,
            0,
            &[Track::Microphone],
        )
        .unwrap();
    bundle.close().unwrap();
    drop(bundle);
    drop(control);
    drop(fixture);
}
#[test]
fn descriptor_foreign_store_same_root_cannot_adopt_grant() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let grant = seed.grant();
    let foreign = Store::open(Some(seed.base.join("meetings")), false);
    let (_, fixture, mut bundle, binding) = construction();
    assert!(matches!(
        bundle.admit_fixture(
            &foreign,
            &seed.base,
            grant,
            binding,
            0,
            &[Track::Microphone]
        ),
        Err(Error::Revision)
    ));
    assert_eq!(bundle.acquisitions, 0);
    close_failed(bundle, fixture);
}
#[test]
fn descriptor_foreign_session_same_numeric_generation_is_not_authority() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let (_, fixture_a, bundle_a, binding_a) = construction();
    let (_, fixture_b, mut bundle_b, binding_b) = construction();
    drop(binding_b);
    assert!(matches!(
        bundle_b.admit_fixture(
            &seed.store,
            &seed.base,
            seed.grant(),
            binding_a,
            0,
            &[Track::Microphone]
        ),
        Err(Error::Revision)
    ));
    assert_eq!(bundle_b.acquisitions, 0);
    close_failed(bundle_b, fixture_b);
    close_failed(bundle_a, fixture_a);
}
#[test]
fn descriptor_track_symlink_is_refused_without_following_it() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let grant = seed.grant();
    let track = seed.part(0).join(Track::Microphone.file());
    fs::remove_file(&track).unwrap();
    fs::write(seed.base.join("other-fiction"), b"must not read").unwrap();
    std::os::unix::fs::symlink(seed.base.join("other-fiction"), track).unwrap();
    let (_, fixture, mut bundle, binding) = construction();
    assert!(bundle
        .admit_fixture(
            &seed.store,
            &seed.base,
            grant,
            binding,
            0,
            &[Track::Microphone]
        )
        .is_err());
    close_failed(bundle, fixture);
}
#[test]
fn descriptor_intermediate_symlink_is_refused_without_claiming_captured_directory_ids() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let grant = seed.grant();
    fs::rename(seed.part(0), seed.base.join("moved-part")).unwrap();
    std::os::unix::fs::symlink(seed.base.join("moved-part"), seed.part(0)).unwrap();
    let (_, fixture, mut bundle, binding) = construction();
    assert!(bundle
        .admit_fixture(
            &seed.store,
            &seed.base,
            grant,
            binding,
            0,
            &[Track::Microphone]
        )
        .is_err());
    close_failed(bundle, fixture);
}
#[test]
fn descriptor_changed_manifest_or_track_observation_is_not_refreshed() {
    for change_manifest in [true, false] {
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone]);
        let grant = seed.grant();
        let name = if change_manifest {
            MANIFEST
        } else {
            Track::Microphone.file()
        };
        fs::write(seed.part(0).join(name), b"substituted fictional bytes").unwrap();
        let (_, fixture, mut bundle, binding) = construction();
        assert!(bundle
            .admit_fixture(
                &seed.store,
                &seed.base,
                grant,
                binding,
                0,
                &[Track::Microphone]
            )
            .is_err());
        close_failed(bundle, fixture);
    }
}
#[test]
fn descriptor_path_replacement_never_redirects_an_open_reader() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let mut live = seed.live(&[Track::Microphone]);
    let operation = live.bundle.operation().unwrap();
    let track = seed.part(0).join(Track::Microphone.file());
    fs::write(seed.part(0).join("replacement"), b"wrong new pathname").unwrap();
    fs::rename(seed.part(0).join("replacement"), track).unwrap();
    let mut bytes = [0; 8];
    match live
        .bundle
        .read_at(&operation, Track::Microphone, 0, &mut bytes)
    {
        Ok(8) => assert_eq!(&bytes, b"fictiona"), // original opened object only
        Err(ReadError::Stale) => assert_eq!(bytes, [0; 8]),
        result => panic!("unexpected read outcome: {result:?}"),
    }
    drop(operation);
    live.finish();
}
#[test]
fn descriptor_mid_read_modification_or_revocation_accepts_no_bytes() {
    for modification in [true, false] {
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone]);
        let mut live = seed.live(&[Track::Microphone]);
        let operation = live.bundle.operation().unwrap();
        let path = seed.part(0).join(Track::Microphone.file());
        let store = seed.store.clone();
        live.bundle.hooks.after_read = Some(Box::new(move || {
            if modification {
                fs::write(path, b"short").unwrap();
            } else {
                store.audio_metadata.revoke(None);
            }
        }));
        let mut bytes = [9; 4];
        assert_eq!(
            live.bundle
                .read_at(&operation, Track::Microphone, 0, &mut bytes),
            Err(ReadError::Stale)
        );
        assert_eq!(bytes, [0; 4]);
        drop(operation);
        live.finish();
    }
}
#[test]
fn descriptor_operation_replacement_during_read_cannot_adopt_new_revision() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let mut live = seed.live(&[Track::Microphone]);
    let old = live.bundle.operation().unwrap();
    let fixture = live.fixture.clone();
    live.bundle.hooks.after_read = Some(Box::new(move || fixture.arm_for_test(2).unwrap()));
    let mut bytes = [9; 4];
    assert_eq!(
        live.bundle.read_at(&old, Track::Microphone, 0, &mut bytes),
        Err(ReadError::Stale)
    );
    assert_eq!(bytes, [0; 4]);
    assert_eq!(
        live.bundle.read_at(&old, Track::Microphone, 0, &mut bytes),
        Err(ReadError::Stale)
    );
    let new = live.bundle.operation().unwrap();
    assert_eq!(
        live.bundle.read_at(&new, Track::Microphone, 0, &mut bytes),
        Ok(4)
    );
    drop(old);
    drop(new);
    live.finish();
}
#[test]
fn descriptor_operation_from_another_scope_cannot_read_even_with_same_revision() {
    let a = Seed::new();
    a.add(0, &[Track::Microphone]);
    let mut first = a.live(&[Track::Microphone]);
    let b = Seed::new();
    b.add(0, &[Track::Microphone]);
    let second = b.live(&[Track::Microphone]);
    let foreign = second.bundle.permit.operation_epoch().current().unwrap();
    let operation = first.bundle.operation().unwrap();
    assert_eq!(foreign, operation.revision);
    let mut second = second;
    assert_eq!(
        second
            .bundle
            .read_at(&operation, Track::Microphone, 0, &mut [0; 4]),
        Err(ReadError::Stale)
    );
    drop(operation);
    first.finish();
    second.finish();
}
#[test]
fn descriptor_rollover_remains_bounded_and_never_opens_a_third_track() {
    let seed = Seed::new();
    for offset in 0..20 {
        seed.add(offset * 1000, &[Track::Microphone, Track::Call]);
    }
    let mut live = seed.live(&[Track::Microphone, Track::Call]);
    let operation = live.bundle.operation().unwrap();
    for ordinal in 0..20 {
        live.bundle
            .select_part(&operation, ordinal, &[Track::Microphone, Track::Call])
            .unwrap();
        assert_eq!(live.bundle.count(), 3);
        assert!(live.bundle.peak <= FD_SLOTS);
        assert_eq!(live.bundle.tracks.iter().flatten().count(), 2);
    }
    drop(operation);
    live.finish();
}
#[test]
fn descriptor_temporary_close_failure_poison_is_published_outside_store_before_return() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let (owner, fixture, mut bundle, binding) = construction();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    bundle.hooks.close = Some(Box::new(move |raw| {
        close_fd(raw)?;
        if seen.fetch_add(1, Ordering::Relaxed) == 0 {
            Err(io::Error::from_raw_os_error(libc::EIO))
        } else {
            Ok(())
        }
    }));
    assert!(bundle
        .admit_fixture(
            &seed.store,
            &seed.base,
            seed.grant(),
            binding,
            0,
            &[Track::Microphone]
        )
        .is_err());
    assert_eq!(owner.status(), Status::Terminal);
    assert_eq!(bundle.acquisitions, 2); // no acquisition after ambiguous base close
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(bundle.close(), Err(ReadError::Cleanup)); // known root sibling still closes
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(bundle.close(), Err(ReadError::Cleanup));
    assert_eq!(calls.load(Ordering::Relaxed), 2); // no retry on recycled fd number
    drop(bundle);
    drop(fixture);
}
#[test]
fn descriptor_cleanup_uncertainty_poison_precedes_sibling_calls_and_never_holds_store() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone, Track::Call]);
    let mut live = seed.live(&[Track::Microphone, Track::Call]);
    let owner = live.owner.clone();
    let store = seed.store.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    live.bundle.hooks.close = Some(Box::new(move |raw| {
        assert!(store.lock.try_lock().is_ok());
        assert!(store.audio_metadata.registration.try_lock().is_ok());
        let at = seen.fetch_add(1, Ordering::Relaxed);
        if at != 0 {
            assert_eq!(owner.status(), Status::Terminal);
        }
        close_fd(raw)?;
        if at == 0 {
            Err(io::Error::from_raw_os_error(libc::EIO))
        } else {
            Ok(())
        }
    }));
    assert_eq!(live.bundle.close(), Err(ReadError::Cleanup));
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert_eq!(live.owner.status(), Status::Terminal);
    assert!(matches!(live.owner.fixture(), Err(Fault::Cleanup)));
    assert_eq!(live.bundle.close(), Err(ReadError::Cleanup));
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    drop(live);
}
#[test]
fn descriptor_foreign_thread_cleanup_calls_no_fd_api_and_can_return_for_owned_cleanup() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let mut live = seed.live(&[Track::Microphone]);
    let operation = live.bundle.operation().unwrap();
    drop(operation);
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    live.bundle.hooks.close = Some(Box::new(move |raw| {
        seen.fetch_add(1, Ordering::Relaxed);
        close_fd(raw)
    }));
    let mut live = std::thread::spawn(move || {
        assert_eq!(live.bundle.close(), Err(ReadError::Cleanup));
        live
    })
    .join()
    .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(live.owner.status(), Status::Terminal);
    assert_eq!(live.bundle.close(), Err(ReadError::Cleanup));
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    drop(live);
}
#[test]
fn descriptor_abandoned_unclosed_permit_is_terminal_even_before_first_acquisition() {
    let (owner, fixture, mut bundle, mut binding) = construction();
    let witness = binding.take_witness().unwrap();
    bundle.permit.prepare_descriptors(&witness).unwrap();
    assert_eq!(bundle.acquisitions, 0);
    drop(bundle);
    assert_eq!(owner.status(), Status::Terminal);
    assert!(matches!(fixture.activate(), Err(Fault::Cleanup)));
    drop(binding);
    drop(witness);
    drop(fixture);
}

// Teardown-only actual managed Worker, not another reader/transport algorithm.
struct Catalog;
impl crate::playback::source::Catalog for Catalog {
    fn resolve(
        &mut self,
        _: crate::playback::source::Key,
    ) -> Result<crate::playback::source::Ticket, Fault> {
        Err(Fault::NativeUnavailable)
    }
    fn current(&mut self, _: &crate::playback::source::Ticket) -> bool {
        false
    }
}
struct Decoder(DescriptorPreparation);
impl crate::playback::source::Decoder for Decoder {
    fn begin(
        &mut self,
        _: &crate::playback::source::Ticket,
        _: u32,
        _: &[core::Track],
        _: u64,
    ) -> Result<(), Fault> {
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
        self.0.close().map_err(|_| Fault::Cleanup)
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        if !self.0.confirmed {
            let _ = self.0.close();
        }
    }
}
struct Renderer;
impl crate::playback::output::Renderer for Renderer {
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
struct Backend;
impl crate::playback::output::Backend for Backend {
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
#[test]
fn descriptor_consuming_receipt_requires_actual_bundle_drop_and_successful_permit_finish() {
    for fail_close in [false, true] {
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone]);
        let owner = ProcessOwner::isolated();
        let mut association = None;
        let (control, mut worker, output) = owner
            .create(|mut permit| {
                let binding = permit.take_binding()?;
                let mut bundle = DescriptorPreparation::new(permit);
                let bound = bundle
                    .admit_fixture(
                        &seed.store,
                        &seed.base,
                        seed.grant(),
                        binding,
                        0,
                        &[Track::Microphone],
                    )
                    .map_err(|_| Fault::CatalogChanged)?;
                if fail_close {
                    let mut first = true;
                    bundle.hooks.close = Some(Box::new(move |raw| {
                        close_fd(raw)?;
                        if std::mem::take(&mut first) {
                            Err(io::Error::from_raw_os_error(libc::EIO))
                        } else {
                            Ok(())
                        }
                    }));
                }
                association = Some(bound);
                Ok((Catalog, Decoder(bundle), Renderer, Backend))
            })
            .unwrap();
        control.shutdown().unwrap();
        assert_eq!(worker.step(), crate::playback::worker::Step::Stopping);
        drop(output);
        assert_eq!(worker.step(), crate::playback::worker::Step::Retired);
        let result = worker.finish_retirement();
        if fail_close {
            assert!(matches!(result, Err(Fault::Cleanup)));
            assert_eq!(owner.status(), Status::Terminal);
        } else {
            let receipt = result.unwrap();
            assert_eq!(owner.status(), Status::Idle);
            assert_eq!(
                association.take().unwrap().confirm(&seed.store, receipt),
                Ok(())
            );
        }
    }
}

#[test]
fn descriptor_failed_part_walk_cannot_deliver_partial_tracks_and_retires_temporaries() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    seed.add(1000, &[Track::Microphone]);
    let mut live = seed.live(&[Track::Microphone]);
    let operation = live.bundle.operation().unwrap();
    fs::write(seed.part(1).join(MANIFEST), b"changed after admission").unwrap();
    assert_eq!(
        live.bundle.select_part(&operation, 1, &[Track::Microphone]),
        Err(ReadError::Stale)
    );
    let mut bytes = [9; 4];
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 0, &mut bytes),
        Err(ReadError::Stale)
    );
    assert_eq!(bytes, [0; 4]);
    // Explicitly select the still-valid part; no implicit neighboring fallback.
    live.bundle
        .select_part(&operation, 0, &[Track::Microphone])
        .unwrap();
    assert!(live.bundle.peak <= FD_SLOTS);
    assert_eq!(live.bundle.count(), 2);
    assert_eq!(
        live.bundle
            .read_at(&operation, Track::Microphone, 0, &mut bytes),
        Ok(4)
    );
    drop(operation);
    live.finish();
}

#[test]
fn descriptor_stale_operation_or_terminal_owner_refuses_io_before_transfer() {
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let mut live = seed.live(&[Track::Microphone]);
    let old = live.bundle.operation().unwrap();
    live.fixture.arm_for_test(2).unwrap();
    let touched = Arc::new(AtomicUsize::new(0));
    let seen = touched.clone();
    live.bundle.hooks.after_read = Some(Box::new(move || {
        seen.fetch_add(1, Ordering::Relaxed);
    }));
    let mut bytes = [9; 4];
    assert_eq!(
        live.bundle.read_at(&old, Track::Microphone, 0, &mut bytes),
        Err(ReadError::Stale)
    );
    assert_eq!(bytes, [0; 4]);
    assert_eq!(touched.load(Ordering::Relaxed), 0);
    let new = live.bundle.operation().unwrap();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| live
            .owner
            .poison_mutex_for_test()))
        .is_err()
    );
    assert_eq!(
        live.bundle.read_at(&new, Track::Microphone, 0, &mut bytes),
        Err(ReadError::Cleanup)
    );
    assert_eq!(touched.load(Ordering::Relaxed), 0);
    live.bundle.close().unwrap();
    drop(old);
    drop(new);
    drop(live);
}

#[test]
fn descriptor_admission_bounds_and_selected_list_refuse_before_track_acquisition() {
    for selected in [vec![], vec![Track::Microphone, Track::Microphone]] {
        let seed = Seed::new();
        seed.add(0, &[Track::Microphone]);
        let (_, fixture, mut bundle, binding) = construction();
        assert!(bundle
            .admit_fixture(&seed.store, &seed.base, seed.grant(), binding, 0, &selected)
            .is_err());
        assert_eq!(bundle.acquisitions, 2); // base+root only, never a track
        close_failed(bundle, fixture);
    }
    let seed = Seed::new();
    seed.add(0, &[Track::Microphone]);
    let mut grant = seed.grant();
    // Private metadata fault injection, no large file or duration allocation.
    grant.parts[0].lanes[0].observation.bytes = MAX_TRACK_BYTES + 1;
    let (_, fixture, mut bundle, binding) = construction();
    assert!(bundle
        .admit_fixture(
            &seed.store,
            &seed.base,
            grant,
            binding,
            0,
            &[Track::Microphone]
        )
        .is_err());
    assert_eq!(bundle.tracks.iter().flatten().count(), 0);
    assert!(bundle.peak <= FD_SLOTS);
    close_failed(bundle, fixture);
}
