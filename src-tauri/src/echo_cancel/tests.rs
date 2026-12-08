//! Synthetic and fictional signals only: a speech-like far end played into a
//! fictional room at a fixed delay, a near-end talker, and microphone noise.

use super::{
    link::{Microphone, Ready, Reference, Writer, CALL_RETRY, HOLD, QUIET},
    Canceller, State, RATE,
};
use std::time::{Duration, Instant};

/// A deadline far past anything the code under test should wait for. A wait
/// it ends early is the behaviour; [`slow`] only catches one that ran to it,
/// so a slow, shared CI runner cannot fail the test.
const DEADLINE: Duration = Duration::from_secs(5);

/// Whether `took` ran to (half of) [`DEADLINE`] instead of ending early.
fn slow(took: Duration) -> bool {
    took >= DEADLINE / 2
}

/// A deadline short of [`HOLD`]: a release before it can only come from the
/// call side, never from the hold, so the released samples are the proof and
/// no wall-clock upper bound is needed.
const BEFORE_HOLD: Duration = Duration::from_millis(250);
const _: () = assert!(BEFORE_HOLD.as_millis() < HOLD.as_millis());

struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f32 {
        // xorshift64*, mapped to [-1, 1).
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let value = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        value as f32 / (1u64 << 23) as f32 - 1.0
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (self.next() + 1.0) * 0.5 * (high - low)
    }
}

/// Speech-like audio: band-limited noise with a voiced buzz, shaped into
/// syllables of 120 to 380 ms with short gaps, inside `spans` (seconds).
fn talker(seed: u64, seconds: usize, spans: &[(f32, f32)], level: f32) -> Vec<f32> {
    let mut noise = Noise(seed);
    let n = seconds * RATE;
    let mut out = vec![0.0f32; n];
    let (mut low, mut high, mut phase) = (0.0f32, 0.0f32, 0.0f32);
    let mut i = 0;
    while i < n {
        let syllable = (noise.range(0.12, 0.38) * RATE as f32) as usize;
        let gap = (noise.range(0.03, 0.2) * RATE as f32) as usize;
        let pitch = noise.range(90.0, 220.0);
        let loudness = noise.range(0.5, 1.0);
        for j in 0..syllable.min(n - i) {
            let t = (i + j) as f32 / RATE as f32;
            let inside = spans.iter().any(|(a, b)| t >= *a && t < *b);
            let envelope = (std::f32::consts::PI * j as f32 / syllable as f32).sin();
            phase += pitch / RATE as f32;
            if phase >= 1.0 {
                phase -= 1.0;
            }
            let buzz = (2.0 * std::f32::consts::PI * phase).sin()
                + 0.5 * (4.0 * std::f32::consts::PI * phase).sin();
            let raw = noise.next() + buzz;
            low += 0.35 * (raw - low);
            high = 0.95 * (high + low) - 0.95 * high;
            let band = low - 0.6 * high;
            if inside {
                out[i + j] = level * loudness * envelope * band;
            }
        }
        i += syllable + gap;
    }
    out
}

/// A fictional room: a direct path and a decaying tail of 60 ms, scaled to
/// `gain_db` overall, after `delay` samples.
fn room(seed: u64, delay: usize, gain_db: f32) -> Vec<f32> {
    let mut noise = Noise(seed);
    let tail = 60 * RATE / 1_000;
    let mut response = vec![0.0f32; delay + tail];
    response[delay] = 1.0;
    for k in 1..tail {
        response[delay + k] = 0.5 * noise.next() * (-(k as f32) / (0.012 * RATE as f32)).exp();
    }
    let norm = response.iter().map(|x| x * x).sum::<f32>().sqrt();
    let gain = 10f32.powf(gain_db / 20.0) / norm;
    response.iter().map(|x| x * gain).collect()
}

fn convolve(signal: &[f32], response: &[f32]) -> Vec<f32> {
    let first = response.iter().position(|x| *x != 0.0).unwrap_or(0);
    let mut out = vec![0.0f32; signal.len()];
    for (k, &h) in response.iter().enumerate().skip(first) {
        if h == 0.0 {
            continue;
        }
        for (n, slot) in out.iter_mut().enumerate().skip(k) {
            *slot += h * signal[n - k];
        }
    }
    out
}

struct Scene {
    far: Vec<f32>,
    near: Vec<f32>,
    echo: Vec<f32>,
    mic: Vec<f32>,
}

fn scene(
    seconds: usize,
    delay_ms: usize,
    gain_db: f32,
    far: &[(f32, f32)],
    near: &[(f32, f32)],
) -> Scene {
    let far = talker(11, seconds, far, 0.25);
    let near = talker(29, seconds, near, 0.12);
    let echo = convolve(&far, &room(5, delay_ms * RATE / 1_000, gain_db));
    let mut hiss = Noise(97);
    let mic = (0..far.len())
        .map(|i| echo[i] + near[i] + 0.0005 * hiss.next())
        .collect();
    Scene {
        far,
        near,
        echo,
        mic,
    }
}

/// Runs the canceller in 100 ms chunks, as the feeds deliver them.
fn run(canceller: &mut Canceller, mic: &[f32], far: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(mic.len());
    for (m, f) in mic.chunks(RATE / 10).zip(far.chunks(RATE / 10)) {
        canceller.process(m, f, &mut out);
    }
    canceller.flush(&mut out);
    assert_eq!(out.len(), mic.len());
    out
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32 + 1e-12
}

fn db(ratio: f32) -> f32 {
    10.0 * ratio.log10()
}

fn second(samples: &[f32], s: usize) -> &[f32] {
    &samples[s * RATE..(s + 1) * RATE]
}

/// Median ERLE over seconds from `from` on where the far end plays and the
/// near end is silent.
fn erle(scene: &Scene, out: &[f32], from: usize) -> f32 {
    let mut values: Vec<f32> = (from..scene.mic.len() / RATE)
        .filter(|&s| power(second(&scene.near, s)) < 1e-9 && power(second(&scene.echo, s)) > 1e-6)
        .map(|s| db(power(second(&scene.mic, s)) / power(second(out, s))))
        .collect();
    assert!(values.len() >= 5, "echo-only seconds: {}", values.len());
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

/// Near-end level change and the change in near-end-to-rest ratio over the
/// samples where the near end talks between `from` and `to` seconds.
fn near_end(scene: &Scene, out: &[f32], from: usize, to: usize) -> (f32, f32) {
    let range = from * RATE..to * RATE;
    let near = &scene.near[range.clone()];
    let mic = &scene.mic[range.clone()];
    let out = &out[range];
    let along = near.iter().zip(out).map(|(n, o)| n * o).sum::<f32>();
    let level = 20.0 * (along / near.iter().map(|n| n * n).sum::<f32>()).log10();
    let rest_in: Vec<f32> = mic.iter().zip(near).map(|(m, n)| m - n).collect();
    let rest_out: Vec<f32> = out.iter().zip(near).map(|(o, n)| o - n).collect();
    let before = db(power(near) / power(&rest_in));
    let after = db(power(near) / power(&rest_out));
    (level, after - before)
}

const FAR: &[(f32, f32)] = &[(0.0, 55.0)];
const NEAR: &[(f32, f32)] = &[(30.0, 35.0), (45.0, 50.0), (56.0, 60.0)];

fn check(delay_ms: usize, gain_db: f32) {
    let scene = scene(60, delay_ms, gain_db, FAR, NEAR);
    let mut canceller = Canceller::new();
    let out = run(&mut canceller, &scene.mic, &scene.far);
    let lag = match canceller.state() {
        State::Cancelling { .. } => canceller.lag,
        State::Estimating => panic!("no delay found for {delay_ms} ms"),
    };
    assert!(
        lag.abs_diff(delay_ms * RATE / 1_000) <= 16,
        "lag {lag} for {delay_ms} ms"
    );
    let erle = erle(&scene, &out, 15);
    let (level_a, gain_a) = near_end(&scene, &out, 30, 35);
    let (level_b, gain_b) = near_end(&scene, &out, 45, 50);
    eprintln!(
        "{delay_ms} ms, {gain_db} dB: ERLE {erle:.1} dB; double talk near level {level_a:.2}/{level_b:.2} dB, near-to-rest {gain_a:+.1}/{gain_b:+.1} dB; {:?}",
        canceller.stats()
    );
    assert!(erle >= 10.0, "ERLE {erle:.1} dB");
    for (level, gain) in [(level_a, gain_a), (level_b, gain_b)] {
        assert!(level.abs() <= 0.5, "near-end level changed {level:.2} dB");
        assert!(gain >= -0.5, "near-end ratio fell {gain:.2} dB");
    }
    // Near end alone after the call stops: exactly as captured.
    let alone = 57 * RATE..60 * RATE;
    assert_eq!(&out[alone.clone()], &scene.mic[alone]);
}

#[test]
fn cancels_a_short_delay_echo_without_touching_the_near_end() {
    check(25, -12.0);
}

#[test]
fn cancels_a_long_delay_quiet_echo_without_touching_the_near_end() {
    check(382, -19.0);
}

#[test]
fn passes_through_when_the_call_is_silent() {
    let scene = scene(20, 25, -12.0, &[], &[(0.0, 20.0)]);
    let mut canceller = Canceller::new();
    let out = run(&mut canceller, &scene.mic, &scene.far);
    assert_eq!(out, scene.mic);
    assert_eq!(canceller.state(), State::Estimating);
}

#[test]
fn passes_through_on_headphones() {
    // The call plays but never reaches the microphone.
    let mut scene = scene(30, 25, -12.0, &[(0.0, 30.0)], &[(5.0, 9.0), (20.0, 26.0)]);
    scene.mic = scene
        .mic
        .iter()
        .zip(&scene.echo)
        .map(|(m, e)| m - e)
        .collect();
    let mut canceller = Canceller::new();
    let out = run(&mut canceller, &scene.mic, &scene.far);
    assert_eq!(out, scene.mic);
    assert_eq!(canceller.state(), State::Estimating);
    assert!(canceller.stats().no_echo >= 1);
}

#[test]
fn never_makes_the_microphone_louder_after_the_echo_path_goes() {
    // Speakers for 25 s, then headphones: the learned filter no longer
    // matches anything and must not add the call back in.
    let scene = scene(45, 25, -12.0, &[(0.0, 45.0)], &[(32.0, 38.0)]);
    let cut = 25 * RATE;
    let mic: Vec<f32> = scene
        .mic
        .iter()
        .zip(&scene.echo)
        .enumerate()
        .map(|(i, (m, e))| if i >= cut { m - e } else { *m })
        .collect();
    let mut canceller = Canceller::new();
    let out = run(&mut canceller, &mic, &scene.far);
    for s in 26..45 {
        let added = db(power(second(&out, s)) / power(second(&mic, s)));
        assert!(
            added <= 0.5,
            "second {s}: output {added:.2} dB above the microphone"
        );
    }
    let range = 32 * RATE..38 * RATE;
    let leaked: Vec<f32> = out[range.clone()]
        .iter()
        .zip(&scene.near[range.clone()])
        .map(|(o, n)| o - n)
        .collect();
    let ratio = db(power(&scene.near[range]) / power(&leaked));
    assert!(ratio > 25.0, "near end over what was added: {ratio:.1} dB");
}

#[test]
fn follows_a_delay_change_at_the_next_check() {
    // 25 ms for 40 s, then 60 ms (another output device).
    let seconds = 110;
    let far = talker(11, seconds, &[(0.0, 110.0)], 0.25);
    let first = convolve(&far, &room(5, 25 * RATE / 1_000, -12.0));
    let second_path = convolve(&far, &room(6, 60 * RATE / 1_000, -12.0));
    let cut = 40 * RATE;
    let mic: Vec<f32> = (0..far.len())
        .map(|i| if i < cut { first[i] } else { second_path[i] })
        .collect();
    let mut canceller = Canceller::new();
    let out = run(&mut canceller, &mic, &far);
    assert!(
        canceller.lag.abs_diff(60 * RATE / 1_000) <= 16,
        "lag {}",
        canceller.lag
    );
    assert!(canceller.stats().delay_changes >= 1);
    let tail = 100 * RATE..110 * RATE;
    let erle = db(power(&mic[tail.clone()]) / power(&out[tail]));
    assert!(erle >= 10.0, "ERLE after the change {erle:.1} dB");
}

#[test]
fn costs_little_cpu() {
    let scene = scene(30, 25, -12.0, &[(0.0, 30.0)], &[(10.0, 14.0)]);
    let mut canceller = Canceller::new();
    let started = Instant::now();
    let _ = run(&mut canceller, &scene.mic, &scene.far);
    let share = started.elapsed().as_secs_f32() / 30.0;
    // Printed for the record; an unoptimised test build is several times
    // slower than the app, so only a loose bound is asserted.
    eprintln!("processing took {:.2}% of real time", share * 100.0);
    assert!(share < 0.5);
}

fn samples(ready: &[Ready]) -> Vec<f32> {
    ready
        .iter()
        .flat_map(|r| r.samples.iter().copied())
        .collect()
}

#[test]
fn microphone_passes_straight_through_without_a_call_feed() {
    let mut microphone = Microphone::new(Reference::new());
    let now = Instant::now();
    let chunk: Vec<f32> = (0..1_600).map(|i| (i as f32 * 0.01).sin() * 0.1).collect();
    let ready = microphone.push(1_000, &chunk, now);
    assert_eq!(
        ready,
        vec![Ready {
            start_ms: 1_000,
            end_ms: 1_096,
            samples: chunk[..1_536].to_vec()
        }]
    );
    let rest = microphone.finish();
    assert_eq!(samples(&rest), chunk[1_536..].to_vec());
    assert_eq!((rest[0].start_ms, rest[0].end_ms), (1_096, 1_100));
}

#[test]
fn microphone_waits_for_the_call_then_for_at_most_the_hold() {
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let now = Instant::now();
    let chunk = vec![0.01f32; 1_600];
    assert!(microphone.push(0, &chunk, now).is_empty());
    writer.write(0, &[0.0; 800]);
    assert!(microphone.poll(now).is_empty(), "the call covers only half");
    writer.write(50, &[0.0; 800]);
    let ready = microphone.poll(now);
    assert_eq!(samples(&ready).len(), 1_536);
    // The call sends nothing for the next chunk (silence it skipped).
    assert!(microphone.push(100, &chunk, now).is_empty());
    assert!(microphone.poll(now + HOLD / 2).is_empty());
    let ready = microphone.poll(now + HOLD + Duration::from_millis(1));
    assert_eq!(ready.first().map(|r| r.start_ms), Some(96));
    // Without the call feed nothing waits.
    drop(writer);
    assert!(!microphone.push(200, &chunk, now).is_empty());
}

#[test]
fn microphone_keeps_times_across_gaps() {
    let mut microphone = Microphone::new(Reference::new());
    let now = Instant::now();
    let mut ready = microphone.push(0, &[0.1; 1_600], now);
    // A skipped silent chunk: the next starts 200 ms in.
    ready.extend(microphone.push(200, &[0.2; 1_600], now));
    ready.extend(microphone.finish());
    let spans: Vec<(u64, u64)> = ready.iter().map(|r| (r.start_ms, r.end_ms)).collect();
    assert_eq!(spans, vec![(0, 96), (96, 100), (200, 296), (296, 300)]);
    assert_eq!(samples(&ready).len(), 3_200);
}

#[test]
fn microphone_cancels_through_the_shared_reference() {
    let scene = scene(40, 25, -12.0, &[(0.0, 40.0)], &[]);
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let now = Instant::now();
    let mut ready = Vec::new();
    let chunk = RATE / 10;
    for (k, (m, f)) in scene
        .mic
        .chunks(chunk)
        .zip(scene.far.chunks(chunk))
        .enumerate()
    {
        let start_ms = k as u64 * 100;
        // The microphone's chunk often arrives before the call's.
        ready.extend(microphone.push(start_ms, m, now));
        writer.write(start_ms, f);
        ready.extend(microphone.poll(now));
    }
    ready.extend(microphone.finish());
    let out = samples(&ready);
    assert_eq!(out.len(), scene.mic.len());
    let tail = 30 * RATE..40 * RATE;
    let erle = db(power(&scene.mic[tail.clone()]) / power(&out[tail]));
    assert!(erle >= 10.0, "ERLE {erle:.1} dB");
}

/// Cancels `scene` in 100 ms chunks; `poll_after_call` releases on every
/// call write (the call-side release), otherwise only at the microphone's
/// own 250 ms drains (the schedule before it). No chunk times out.
fn cancel_on_schedule(scene: &Scene, poll_after_call: bool) -> Vec<Ready> {
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let now = Instant::now();
    let chunk = RATE / 10;
    let chunks = scene.mic.len() / chunk;
    let mut ready = Vec::new();
    let (mut mic_next, mut call_next) = (0, 0);
    // Session time in ms; the call drains 10 ms after the microphone.
    let mut t = 0;
    while mic_next < chunks || call_next < chunks {
        t += 5;
        if t % 250 == 0 {
            while mic_next < chunks && (mic_next + 1) * 100 <= t {
                let m = &scene.mic[mic_next * chunk..(mic_next + 1) * chunk];
                ready.extend(microphone.push(mic_next as u64 * 100, m, now));
                mic_next += 1;
            }
            ready.extend(microphone.poll(now));
        }
        if t % 250 == 10 || mic_next == chunks {
            while call_next < chunks && (call_next + 1) * 100 <= t.max(chunks * 100) {
                let f = &scene.far[call_next * chunk..(call_next + 1) * chunk];
                writer.write(call_next as u64 * 100, f);
                call_next += 1;
            }
            if poll_after_call {
                ready.extend(microphone.poll(now));
            }
        }
    }
    ready.extend(microphone.finish());
    ready
}

#[test]
fn releasing_from_the_call_side_cancels_exactly_as_before() {
    let scene = scene(20, 25, -12.0, &[(0.0, 20.0)], &[(5.0, 9.0), (14.0, 17.0)]);
    let before = cancel_on_schedule(&scene, false);
    let after = cancel_on_schedule(&scene, true);
    assert_eq!(samples(&before).len(), scene.mic.len());
    // Bit for bit: the same samples, and the same spans and times.
    let bits =
        |ready: &[Ready]| -> Vec<u32> { samples(ready).iter().map(|x| x.to_bits()).collect() };
    assert_eq!(bits(&before), bits(&after));
    let spans = |ready: &[Ready]| -> Vec<(u64, u64)> {
        ready.iter().map(|r| (r.start_ms, r.end_ms)).collect()
    };
    assert_eq!(spans(&before), spans(&after));
}

#[test]
fn a_waiting_microphone_is_released_when_the_call_writes() {
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let started = Instant::now();
    assert!(microphone.push(0, &[0.01; 1_600], started).is_empty());
    let call = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        writer.write(0, &[0.0; 1_600]);
        writer
    });
    let ready = microphone.wait(started + BEFORE_HOLD);
    let took = started.elapsed();
    // Released at all: the call side did it, the hold had not expired.
    assert_eq!(samples(&ready).len(), 1_536);
    assert!(took >= Duration::from_millis(30), "{took:?}");
    let _writer = call.join().unwrap();
}

#[test]
fn a_waiting_microphone_is_released_at_the_hold_without_call_audio() {
    let reference = Reference::new();
    let _writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let started = Instant::now();
    assert!(microphone.push(0, &[0.01; 1_600], started).is_empty());
    let ready = microphone.wait(started + DEADLINE);
    let took = started.elapsed();
    assert_eq!(samples(&ready).len(), 1_536);
    // Not before the hold, and at the hold rather than the deadline.
    assert!(took >= HOLD, "{took:?}");
    assert!(!slow(took), "{took:?}");
}

#[test]
fn a_drain_that_finds_the_call_silent_releases_what_was_held_before_it() {
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let chunk: Vec<f32> = (0..1_600).map(|i| (i as f32 * 0.01).sin() * 0.1).collect();
    // A silent drain before the chunk was held says nothing about it.
    writer.drained(false, at(0));
    assert!(microphone.push(0, &chunk, at(10)).is_empty());
    assert!(microphone.poll(at(10)).is_empty());
    // A drain that found audio: the call's chunk covering it is on its way.
    writer.drained(true, at(20));
    assert!(microphone.poll(at(20)).is_empty());
    // Found nothing, but the device delivered only just before: a gap
    // between two periods of a talking call.
    writer.drained(false, at(40));
    assert!(microphone.poll(at(40)).is_empty());
    // Nothing for QUIET: no call audio is coming for it.
    let quiet = at(20) + QUIET;
    writer.drained(false, quiet);
    let ready = microphone.poll(quiet);
    // What the wait's end releases today, bit for bit.
    let mut alone = Microphone::new(Reference::new());
    let expected = alone.push(0, &chunk, at(10));
    assert_eq!(ready, expected);
    assert_eq!(samples(&ready), chunk[..1_536].to_vec());
    // Later audio waits for the next drain.
    let later = quiet + Duration::from_millis(1);
    assert!(microphone.push(100, &chunk, later).is_empty());
    writer.drained(false, later + Duration::from_millis(20));
    assert!(!microphone.poll(later).is_empty());
}

#[test]
fn a_silent_drain_counts_only_with_one_call_feed() {
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let _other = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let t0 = Instant::now();
    assert!(microphone.push(0, &[0.01; 1_600], t0).is_empty());
    writer.drained(false, t0 + Duration::from_millis(10));
    assert!(microphone.poll(t0 + Duration::from_millis(10)).is_empty());
}

#[test]
fn a_waiting_microphone_is_released_when_the_call_drains_nothing() {
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let started = Instant::now();
    assert!(microphone.push(0, &[0.01; 1_600], started).is_empty());
    let call = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        writer.drained(false, Instant::now());
        writer
    });
    let ready = microphone.wait(started + BEFORE_HOLD);
    let took = started.elapsed();
    // Released at all: the call side did it, the hold had not expired.
    assert_eq!(samples(&ready).len(), 1_536);
    assert!(took >= Duration::from_millis(30), "{took:?}");
    let _writer = call.join().unwrap();
}

/// Cancels `scene` in 100 ms chunks on a timed schedule: the microphone
/// pushes at its 250 ms drains, the call drains 10 ms later. With
/// `skip_silent`, the call's all-zero chunks are never written (its tap
/// delivered nothing) and each drain is reported; otherwise every chunk is
/// written and no drain is reported. No chunk times out.
fn cancel_with_a_quiet_tap(scene: &Scene, skip_silent: bool) -> (Vec<Ready>, usize) {
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let t0 = Instant::now();
    let chunk = RATE / 10;
    let chunks = scene.mic.len() / chunk;
    let mut ready = Vec::new();
    let (mut mic_next, mut call_next, mut skipped) = (0, 0, 0);
    let mut t = 0;
    while mic_next < chunks || call_next < chunks {
        t += 5;
        let now = t0 + Duration::from_millis(t as u64);
        if t % 250 == 0 {
            while mic_next < chunks && (mic_next + 1) * 100 <= t {
                let m = &scene.mic[mic_next * chunk..(mic_next + 1) * chunk];
                ready.extend(microphone.push(mic_next as u64 * 100, m, now));
                mic_next += 1;
            }
            ready.extend(microphone.poll(now));
        }
        if t % 250 == 10 || mic_next == chunks {
            let mut delivered = false;
            while call_next < chunks && (call_next + 1) * 100 <= t.max(chunks * 100) {
                let f = &scene.far[call_next * chunk..(call_next + 1) * chunk];
                if skip_silent && f.iter().all(|x| *x == 0.0) {
                    skipped += 1;
                } else {
                    writer.write(call_next as u64 * 100, f);
                    delivered = true;
                }
                call_next += 1;
            }
            if skip_silent {
                writer.drained(delivered, now);
            }
            ready.extend(microphone.poll(now));
        }
    }
    ready.extend(microphone.finish());
    (ready, skipped)
}

#[test]
fn a_quiet_tap_cancels_exactly_as_a_tap_that_sends_its_silence() {
    let pauses = scene(
        20,
        25,
        -12.0,
        &[(0.0, 4.0), (8.0, 12.0), (15.0, 18.0)],
        &[(5.0, 9.0), (14.0, 17.0)],
    );
    let (written, _) = cancel_with_a_quiet_tap(&pauses, false);
    let (quiet, skipped) = cancel_with_a_quiet_tap(&pauses, true);
    assert!(skipped >= 50, "{skipped} silent call chunks");
    assert_eq!(samples(&written).len(), pauses.mic.len());
    let bits =
        |ready: &[Ready]| -> Vec<u32> { samples(ready).iter().map(|x| x.to_bits()).collect() };
    assert_eq!(bits(&written), bits(&quiet));
    let spans = |ready: &[Ready]| -> Vec<(u64, u64)> {
        ready.iter().map(|r| (r.start_ms, r.end_ms)).collect()
    };
    assert_eq!(spans(&written), spans(&quiet));
    // And as before this change with the call talking throughout.
    let talking = scene(20, 25, -12.0, &[(0.0, 20.0)], &[(5.0, 9.0), (14.0, 17.0)]);
    assert_eq!(
        bits(&cancel_on_schedule(&talking, true)),
        bits(&cancel_with_a_quiet_tap(&talking, true).0)
    );
}

#[test]
fn the_call_side_drains_early_only_while_the_microphone_waits() {
    let reference = Reference::new();
    let mut writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    // Nothing waiting: the call side keeps its own pace.
    let started = Instant::now();
    writer.wait(started + Duration::from_millis(40));
    assert!(started.elapsed() >= Duration::from_millis(40));
    // The microphone holds a chunk the call has not covered: drain now.
    let started = Instant::now();
    assert!(microphone.push(0, &[0.01; 1_600], started).is_empty());
    writer.wait(started + DEADLINE);
    assert!(!slow(started.elapsed()), "{:?}", started.elapsed());
    // Still not covered: again, but not sooner than the retry.
    let again = Instant::now();
    writer.wait(again + DEADLINE);
    let took = again.elapsed();
    assert!(took >= CALL_RETRY / 2, "{took:?}");
    assert!(!slow(took), "{took:?}");
    // Covered: back to its own pace.
    writer.write(0, &[0.0; 1_600]);
    assert_eq!(samples(&microphone.poll(Instant::now())).len(), 1_536);
    let started = Instant::now();
    writer.wait(started + Duration::from_millis(40));
    assert!(started.elapsed() >= Duration::from_millis(40));
}

/// Two live loops on synthetic timing, 250 ms drains each, 100 ms
/// chunks: the microphone's from 0, the call's from `call_offset_ms`, the
/// call draining `call_phase_ms` after the microphone. Returns the ms each
/// microphone chunk waited between being pushed and being released.
fn added_latency(waits: bool, call_phase_ms: u64, call_offset_ms: u64) -> Vec<u64> {
    added_latency_with(waits, call_phase_ms, call_offset_ms, |_| false, false)
}

/// Like [`added_latency`], with the call's device delivering nothing (no
/// chunk written) in the ms for which `silent` is true; with `reports`, the
/// call side reports each drain as the tap loop does.
fn added_latency_with(
    waits: bool,
    call_phase_ms: u64,
    call_offset_ms: u64,
    silent: fn(u64) -> bool,
    reports: bool,
) -> Vec<u64> {
    const DRAIN: u64 = 250;
    const RUN: u64 = 3_000;
    let reference = Reference::new();
    let mut writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let t0 = Instant::now();
    let ms = move || t0.elapsed().as_millis() as u64;
    let at = move |ms: u64| t0 + Duration::from_millis(ms);
    let call = std::thread::spawn(move || {
        // Call chunks: [0, offset), then 100 ms each.
        let mut end = call_offset_ms;
        let mut next_drain = call_phase_ms;
        let mut drained_ms = 0;
        while end <= RUN {
            let wake = at(next_drain);
            if waits {
                writer.wait(wake);
            } else {
                std::thread::sleep(wake.saturating_duration_since(Instant::now()));
            }
            if Instant::now() >= wake {
                next_drain += DRAIN;
            }
            while end <= ms() && end <= RUN {
                let start = end.saturating_sub(if end == call_offset_ms { end } else { 100 });
                // A chunk with any audio the device delivered is cut and
                // written; one it delivered nothing for never exists.
                if (start..end).any(|ms| !silent(ms)) {
                    writer.write(start, &vec![0.0; ((end - start) * 16) as usize]);
                }
                end += 100;
            }
            if reports {
                let now = ms();
                let delivered = (drained_ms..now).any(|ms| !silent(ms));
                drained_ms = now;
                writer.drained(delivered, Instant::now());
            }
        }
        writer
    });
    let mut pushed = Vec::new();
    let mut added = Vec::new();
    let mut record = |ready: Vec<Ready>, pushed: &[Instant]| {
        let now = Instant::now();
        for r in ready {
            for idx in r.start_ms.div_ceil(100)..r.end_ms.div_ceil(100) {
                if let Some(p) = pushed.get(idx as usize) {
                    added.push(now.saturating_duration_since(*p).as_millis() as u64);
                }
            }
        }
    };
    let mut next_drain = DRAIN;
    while next_drain <= RUN {
        let wake = at(next_drain);
        if waits {
            loop {
                let ready = microphone.wait(wake);
                if ready.is_empty() {
                    break;
                }
                record(ready, &pushed);
            }
        } else {
            std::thread::sleep(wake.saturating_duration_since(Instant::now()));
        }
        next_drain += DRAIN;
        while ((pushed.len() as u64) + 1) * 100 <= ms() && (pushed.len() as u64) < RUN / 100 {
            let start = pushed.len() as u64 * 100;
            pushed.push(Instant::now());
            let ready = microphone.push(start, &[0.01; 1_600], Instant::now());
            record(ready, &pushed);
        }
        let ready = microphone.poll(Instant::now());
        record(ready, &pushed);
    }
    let _writer = call.join().unwrap();
    added
}

fn median_p95(mut values: Vec<u64>) -> (u64, u64) {
    values.sort_unstable();
    let pick = |q: f64| values[((values.len() - 1) as f64 * q) as usize];
    (pick(0.5), pick(0.95))
}

/// Added latency before and after the call-side release, measured on real
/// threads with synthetic timing. Runs on macOS, where the canceller runs.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "timing harness for macOS")]
fn the_call_side_release_cuts_the_added_latency() {
    let cases = [(10, 40), (130, 70), (200, 10)];
    let runs: Vec<_> = cases
        .iter()
        .flat_map(|&(phase, offset)| [false, true].map(|waits| (waits, phase, offset)))
        .map(|(waits, phase, offset)| {
            std::thread::spawn(move || (waits, phase, added_latency(waits, phase, offset)))
        })
        .collect();
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for run in runs {
        let (waits, phase, added) = run.join().unwrap();
        let (median, p95) = median_p95(added.clone());
        eprintln!(
            "call {phase} ms after the microphone, {}: median {median} ms, p95 {p95} ms over {} chunks",
            if waits { "call-side release" } else { "drain-paced (before)" },
            added.len()
        );
        assert!(added.len() >= 20);
        if waits {
            assert!(
                median < 60,
                "median {median} ms with the call {phase} ms after"
            );
            after.extend(added);
        } else {
            before.extend(added);
        }
    }
    let (before_median, before_p95) = median_p95(before);
    let (after_median, after_p95) = median_p95(after);
    eprintln!("all: before median {before_median} ms, p95 {before_p95} ms; after median {after_median} ms, p95 {after_p95} ms");
    assert!(after_median < 60, "median {after_median} ms");
    // Wall-clock timing on shared CI runners is noisy: the median must stay
    // far below the drain-paced 250 ms, and the p95 below the 250 ms the
    // median was before, with room for a slow runner. These bounds, with
    // each run's median above, are what fail if the release regresses to
    // drain pacing. The drain-paced runs are printed for comparison but not
    // asserted against: their pooled median depends on how the runner
    // schedules the threads (one phase can line up and wait 0 ms), and it
    // came out 0 ms on a slow runner.
    assert!(after_p95 < 200, "p95 {after_p95} ms");
}

/// Added latency when the call is silent and its tap delivers nothing, and
/// when it talks, with the call side reporting its drains; measured on real
/// threads with synthetic timing. Runs on macOS, where the canceller runs.
#[test]
#[cfg_attr(not(target_os = "macos"), ignore = "timing harness for macOS")]
fn a_silent_call_does_not_hold_the_microphone() {
    fn nothing(_: u64) -> bool {
        true
    }
    fn talking(_: u64) -> bool {
        false
    }
    /// A second of talk, then a second in which the tap delivers nothing.
    fn alternating(ms: u64) -> bool {
        (ms / 1_000) % 2 == 1
    }
    /// Name, when the device delivers nothing, whether drains are reported.
    type Mode = (&'static str, fn(u64) -> bool, bool);
    let modes: [Mode; 4] = [
        ("silent call, drains not reported (before)", nothing, false),
        ("silent call", nothing, true),
        ("talking call", talking, true),
        ("call alternating talk and silence", alternating, true),
    ];
    let cases = [(10, 40), (130, 70), (200, 10)];
    let runs: Vec<_> = (0..modes.len())
        .flat_map(|mode| cases.map(|case| (mode, case)))
        .map(|(mode, (phase, offset))| {
            let (_, silent, reports) = modes[mode];
            std::thread::spawn(move || {
                let added = added_latency_with(true, phase, offset, silent, reports);
                (mode, phase, added)
            })
        })
        .collect();
    let mut all: Vec<Vec<u64>> = vec![Vec::new(); modes.len()];
    for run in runs {
        let (mode, phase, added) = run.join().unwrap();
        let (median, p95) = median_p95(added.clone());
        eprintln!(
            "{}, call {phase} ms after the microphone: median {median} ms, p95 {p95} ms over {} chunks",
            modes[mode].0,
            added.len()
        );
        assert!(added.len() >= 20);
        all[mode].extend(added);
    }
    let summary: Vec<(u64, u64)> = all.into_iter().map(median_p95).collect();
    for ((name, _, _), (median, p95)) in modes.iter().zip(&summary) {
        eprintln!("all, {name}: median {median} ms, p95 {p95} ms");
    }
    let [before, silent, talking, alternating] = summary[..] else {
        unreachable!()
    };
    assert!(before.0 + 20 >= HOLD.as_millis() as u64, "{before:?}");
    // Medians far below the 300 ms the silent call waited before; p95 below
    // it with room for a slow, shared CI runner (the figures are printed).
    for (median, p95) in [silent, talking, alternating] {
        assert!(median < 60 && p95 < 200, "median {median} ms, p95 {p95} ms");
    }
}

/// Replays a two-track recording through the microphone side as the live
/// feeds would, in 100 ms chunks with the call arriving after the
/// microphone. Inputs are raw 32-bit float, 16 kHz mono files named by
/// `TALKQTE_ECHO_REPLAY_MIC` and `TALKQTE_ECHO_REPLAY_CALL`; one row per
/// second (`second,call_db,mic_db,out_db`) goes to `TALKQTE_ECHO_REPLAY_OUT`,
/// with the canceller's final state and counts on the last line. Audio and
/// results stay on this Mac. Run with
/// `cargo test --release --lib echo_cancel::tests::replay -- --ignored`.
#[test]
#[ignore = "needs a two-track recording on this Mac"]
fn replay() {
    fn read(variable: &str) -> Vec<f32> {
        let path = std::env::var(variable).unwrap_or_else(|_| panic!("{variable} is not set"));
        std::fs::read(path)
            .expect("readable")
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    }
    let mic = read("TALKQTE_ECHO_REPLAY_MIC");
    let call = read("TALKQTE_ECHO_REPLAY_CALL");
    let n = mic.len().min(call.len());
    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let now = Instant::now();
    let chunk = RATE / 10;
    let mut out = Vec::with_capacity(n);
    let started = Instant::now();
    for (k, (m, c)) in mic[..n]
        .chunks(chunk)
        .zip(call[..n].chunks(chunk))
        .enumerate()
    {
        let start_ms = k as u64 * 100;
        out.extend(samples(&microphone.push(start_ms, m, now)));
        writer.write(start_ms, c);
        out.extend(samples(&microphone.poll(now)));
    }
    out.extend(samples(&microphone.finish()));
    let took = started.elapsed().as_secs_f32();
    assert_eq!(out.len(), n);
    let level = |x: &[f32]| db(power(x));
    let mut rows = String::from("second,call_db,mic_db,out_db\n");
    for s in 0..n / RATE {
        rows.push_str(&format!(
            "{s},{:.2},{:.2},{:.2}\n",
            level(second(&call, s)),
            level(second(&mic, s)),
            level(second(&out, s))
        ));
    }
    rows.push_str(&format!(
        "# state {:?}; {:?}; {:.3}% of one core\n",
        microphone.state(),
        microphone.stats(),
        100.0 * took / (n as f32 / RATE as f32)
    ));
    std::fs::write(
        std::env::var("TALKQTE_ECHO_REPLAY_OUT").expect("out path"),
        rows,
    )
    .expect("written");
}

#[test]
fn the_microphone_cancels_on_both_call_feed_platforms_only_when_switched_on() {
    assert_eq!(
        super::link::CALL_FEED,
        cfg!(any(target_os = "macos", windows))
    );
    assert!(super::link::switched_on(Some("on")));
    assert!(!super::link::switched_on(None));
    assert!(!super::link::switched_on(Some("")));
    assert!(!super::link::switched_on(Some("off")));
    assert!(!super::link::switched_on(Some("anything else")));
}

/// `samples` at 16 kHz raised to `rate` by linear interpolation.
fn upsampled(samples: &[f32], rate: usize) -> Vec<f32> {
    let n = samples.len() * rate / RATE;
    (0..n)
        .map(|j| {
            let at = j as f64 * RATE as f64 / rate as f64;
            let i = at as usize;
            let x = samples[i];
            let next = samples.get(i + 1).copied().unwrap_or(x);
            x + (next - x) * (at - i as f64) as f32
        })
        .collect()
}

/// Feeds interleaved device audio through the capture conversion both
/// Windows feeds use (`audio_tap::tap`, 100 ms chunks), 10 ms per device
/// read as the loopback client polls, and returns the 16 kHz chunks.
fn through_tap(
    rate: usize,
    channels: usize,
    interleaved: &[f32],
) -> Vec<crate::transcription::AudioChunk> {
    let (mut input, mut chunker) = crate::audio_tap::tap(rate as u32, channels as u16, 100);
    let mut chunks = Vec::new();
    for read in interleaved.chunks(rate / 100 * channels) {
        input.push_interleaved(read.iter().copied());
        chunks.extend(chunker.drain(0));
    }
    chunks.extend(chunker.finish(0));
    assert_eq!(chunker.overruns(), 0);
    chunks
}

/// Windows call audio arrives from process loopback as the 16-bit stereo at
/// 44.1 kHz the client asks for, and the cpal microphone typically at 48 kHz
/// in its device's channels; each goes through the tap's downmix and its own
/// resampler before the feeds. The echo stays aligned through those two
/// conversions, so the canceller removes it as on macOS.
#[test]
fn windows_device_formats_cancel_through_the_shared_reference() {
    let scene = scene(40, 25, -12.0, &[(0.0, 40.0)], &[]);
    // Loopback: 16-bit stereo whose downmix is the far end.
    let call: Vec<f32> = upsampled(&scene.far, 44_100)
        .into_iter()
        .flat_map(|x| {
            let quantised = |v: f32| (v * 32_768.0).round() / 32_768.0;
            [quantised(1.5 * x), quantised(0.5 * x)]
        })
        .collect();
    // A stereo USB microphone repeating one capsule on both channels.
    let mic: Vec<f32> = upsampled(&scene.mic, 48_000)
        .into_iter()
        .flat_map(|x| [x, x])
        .collect();
    let call = through_tap(44_100, 2, &call);
    let mic = through_tap(48_000, 2, &mic);

    let reference = Reference::new();
    let writer = Writer::new(reference.clone());
    let mut microphone = Microphone::new(reference);
    let now = Instant::now();
    let mut ready = Vec::new();
    for (k, m) in mic.iter().enumerate() {
        ready.extend(microphone.push(m.start_ms, &m.samples, now));
        if let Some(c) = call.get(k) {
            writer.write(c.start_ms, &c.samples);
        }
        ready.extend(microphone.poll(now));
    }
    ready.extend(microphone.finish());
    let captured: Vec<f32> = mic.iter().flat_map(|m| m.samples.iter().copied()).collect();
    let out = samples(&ready);
    assert_eq!(out.len(), captured.len());
    assert!(matches!(microphone.state(), State::Cancelling { .. }));
    let tail = 30 * RATE..39 * RATE;
    let erle = db(power(&captured[tail.clone()]) / power(&out[tail]));
    eprintln!("Windows formats: ERLE {erle:.1} dB");
    assert!(erle >= 10.0, "ERLE {erle:.1} dB");
}

/// Windows live sessions hand the microphone the session's call reference
/// when cancellation is switched on.
#[cfg(windows)]
#[test]
fn windows_sessions_cancel_the_microphone_when_switched_on() {
    const { assert!(super::link::CALL_FEED) };
    let reference = super::link::microphone_reference_for(u64::MAX - 7);
    assert_eq!(reference.is_some(), super::link::enabled());
}

/// The scene's echo through a loudspeaker that distorts: a soft clip the
/// linear filter cannot model, so a residual is left for the suppressor.
fn distorted(scene: &mut Scene) {
    let peak = scene.echo.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let drive = 3.0 / peak.max(1e-6);
    for i in 0..scene.echo.len() {
        let e = scene.echo[i];
        let clipped = (e * drive).tanh() / drive;
        scene.mic[i] += clipped - e;
        scene.echo[i] = clipped;
    }
}

fn run_suppressed(mic: &[f32], far: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let plain = run(&mut Canceller::new(), mic, far);
    let suppressed = run(
        &mut Canceller::with_suppressor(super::suppress::Params::default()),
        mic,
        far,
    );
    (plain, suppressed)
}

#[test]
fn the_suppressor_alone_passes_audio_through_without_an_echo_estimate() {
    let input = talker(41, 3, &[(0.0, 3.0)], 0.2);
    let mut suppressor = super::suppress::Suppressor::new(super::suppress::Params::default());
    let mut out = Vec::new();
    let zeros = [0.0f32; super::filter::BLOCK];
    for block in input.chunks_exact(super::filter::BLOCK) {
        suppressor.process(block.try_into().unwrap(), &zeros, &mut out);
    }
    suppressor.drain(&mut out);
    // One block later, otherwise as given.
    let lag = super::filter::BLOCK;
    let whole = input.len() / lag * lag;
    assert_eq!(out.len(), whole + lag);
    assert!(out[..lag].iter().all(|x| x.abs() < 1e-6));
    for (o, i) in out[lag..].iter().zip(&input[..whole]) {
        assert!((o - i).abs() < 1e-5, "{o} against {i}");
    }
}

#[test]
fn suppression_removes_far_more_of_a_distorted_echo_and_spares_the_near_end() {
    let mut scene = scene(60, 25, -12.0, FAR, NEAR);
    distorted(&mut scene);
    let (plain, suppressed) = run_suppressed(&scene.mic, &scene.far);
    let erle_plain = erle(&scene, &plain, 15);
    let erle_suppressed = erle(&scene, &suppressed, 15);
    let (level_plain, _) = near_end(&scene, &plain, 45, 50);
    let (level_suppressed, _) = near_end(&scene, &suppressed, 45, 50);
    let alone = 57 * RATE..60 * RATE;
    let alone_change = db(power(&suppressed[alone.clone()]) / power(&scene.mic[alone.clone()]));
    eprintln!(
        "ERLE {erle_plain:.1} -> {erle_suppressed:.1} dB; double-talk near level {level_plain:.2} -> {level_suppressed:.2} dB; near alone {alone_change:+.2} dB"
    );
    assert!(
        erle_suppressed >= erle_plain + 10.0,
        "ERLE {erle_plain:.1} -> {erle_suppressed:.1} dB"
    );
    // Near end alone, after the call stops: unchanged within 0.1 dB.
    assert!(
        alone_change.abs() <= 0.1,
        "near end alone {alone_change:+.2} dB"
    );
    // Speaking over the call costs the near end a little, not most of it.
    assert!(
        level_suppressed >= -4.0,
        "double-talk near level {level_suppressed:.2} dB"
    );
}

#[test]
fn the_suppressor_changes_nothing_when_the_call_is_silent() {
    let scene = scene(20, 25, -12.0, &[], &[(0.0, 20.0)]);
    let (_, suppressed) = run_suppressed(&scene.mic, &scene.far);
    let worst = suppressed
        .iter()
        .zip(&scene.mic)
        .map(|(o, m)| (o - m).abs())
        .fold(0.0f32, f32::max);
    assert!(worst < 1e-5, "largest change {worst}");
}

#[test]
fn the_suppressor_keeps_every_sample_across_partial_blocks_and_gaps() {
    let scene = scene(12, 25, -12.0, &[(0.0, 12.0)], &[(6.0, 9.0)]);
    let mut canceller = Canceller::with_suppressor(super::suppress::Params::default());
    let mut out = Vec::new();
    let mut given = 0;
    for (k, size) in [700usize, 1_600, 33, 4_000, 255, 1]
        .iter()
        .cycle()
        .take(200)
        .enumerate()
    {
        let end = (given + size).min(scene.mic.len());
        canceller.process(&scene.mic[given..end], &scene.far[given..end], &mut out);
        given = end;
        if k % 37 == 36 {
            canceller.flush(&mut out);
            assert_eq!(out.len(), given, "after a flush, everything given is out");
        }
        if given == scene.mic.len() {
            break;
        }
    }
    canceller.flush(&mut out);
    assert_eq!(out.len(), given);
}

#[test]
fn the_residual_suppressor_is_off_unless_switched_on() {
    assert!(!super::link::suppressor_switched_on(None));
    assert!(!super::link::suppressor_switched_on(Some("")));
    assert!(!super::link::suppressor_switched_on(Some("off")));
    assert!(super::link::suppressor_switched_on(Some("on")));
}

/// Offline comparison on a recording (lab use, not run by CI): writes the
/// canceller's output alone and with the residual suppressor, as raw f32.
/// Env: `TALKQTE_ECHO_REPLAY_MIC`, `TALKQTE_ECHO_REPLAY_CALL`,
/// `TALKQTE_RES_OUT_AEC` (skipped when unset), `TALKQTE_RES_OUT`, and
/// optionally `TALKQTE_RES_PARAMS` = over,floor,tail,down,up,release.
#[test]
#[ignore = "needs a two-track recording on this Mac"]
fn suppress_replay() {
    fn read(variable: &str) -> Vec<f32> {
        let path = std::env::var(variable).unwrap_or_else(|_| panic!("{variable} is not set"));
        std::fs::read(path)
            .expect("readable")
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    }
    fn write(variable: &str, samples: &[f32]) {
        let bytes: Vec<u8> = samples.iter().flat_map(|x| x.to_le_bytes()).collect();
        std::fs::write(std::env::var(variable).expect("out path"), bytes).expect("written");
    }
    let mic = read("TALKQTE_ECHO_REPLAY_MIC");
    let call = read("TALKQTE_ECHO_REPLAY_CALL");
    let n = mic.len().min(call.len());
    let mut params = super::suppress::Params::default();
    if let Ok(text) = std::env::var("TALKQTE_RES_PARAMS") {
        let v: Vec<f32> = text
            .split(',')
            .map(|x| x.trim().parse().expect("number"))
            .collect();
        params = super::suppress::Params {
            over: v[0],
            floor: v[1],
            tail: v[2],
            ratio_down: v[3],
            ratio_up: v[4],
            release: v[5],
        };
    }
    let go = |canceller: &mut Canceller| {
        let mut out = Vec::with_capacity(n);
        for (m, c) in mic[..n].chunks(RATE / 10).zip(call[..n].chunks(RATE / 10)) {
            canceller.process(m, c, &mut out);
        }
        canceller.flush(&mut out);
        assert_eq!(out.len(), n);
        out
    };
    if std::env::var("TALKQTE_RES_OUT_AEC").is_ok() {
        write("TALKQTE_RES_OUT_AEC", &go(&mut Canceller::new()));
    }
    let started = Instant::now();
    let mut canceller = Canceller::with_suppressor(params);
    let out = go(&mut canceller);
    eprintln!(
        "suppressed {:.1} s in {:.2} s; {:?}; state {:?}",
        n as f32 / RATE as f32,
        started.elapsed().as_secs_f32(),
        params,
        canceller.state()
    );
    write("TALKQTE_RES_OUT", &out);
}

#[test]
fn non_finite_samples_in_filter_reset_cleanly_without_poisoning_later_blocks() {
    use super::filter::{Filter, BLOCK};

    let mut filter = Filter::new(super::PARTITIONS);
    let reference = vec![0.25f32; 2 * BLOCK];
    let normal_mic = vec![0.1f32; BLOCK];
    let mut out = Vec::new();

    // Prime the filter's partition history with finite reference frames.
    for _ in 0..super::PARTITIONS {
        out.clear();
        filter.process(&normal_mic, &reference, &mut out);
        assert!(out.iter().all(|s| s.is_finite()));
    }

    // Feed a microphone block ending with NaN so `emit` sees a non-finite tail.
    let mut bad_mic = vec![0.1f32; BLOCK];
    bad_mic[BLOCK - 1] = f32::NAN;
    out.clear();
    filter.process(&bad_mic, &reference, &mut out);
    assert_eq!(filter.counts.resets, 1);

    // Subsequent finite blocks must remain finite and never inherit NaN via `last_out`.
    for _ in 0..(super::PARTITIONS + 2) {
        out.clear();
        filter.process(&normal_mic, &reference, &mut out);
        assert_eq!(out.len(), BLOCK);
        assert!(
            out.iter().all(|s| s.is_finite()),
            "filter output poisoned after NaN reset"
        );
    }
}

#[test]
fn delay_estimator_ignores_non_finite_reference_frames() {
    use super::delay::{DelayEstimator, Outcome, FRAME};

    let mut estimator = DelayEstimator::new();
    let mic = vec![0.1f32; FRAME];
    let mut bad_ref = vec![0.2f32; FRAME];
    bad_ref[0] = f32::NAN;

    // Even after more than MAX_FRAMES of NaN-tainted reference frames, the
    // estimator must stay Pending rather than treating NaN RMS as active audio.
    for _ in 0..25 {
        assert_eq!(estimator.push(&mic, &bad_ref), Outcome::Pending);
    }
}
