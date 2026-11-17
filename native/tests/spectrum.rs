use reelume_native::spectrum::Analysis;
#[test]
fn spectrum_tracks_real_frequency_and_silence() {
    let silent = Analysis::from_samples(&vec![0.0; 8000], 0.0).at(0.5, 1.0);
    assert_eq!(silent.energy, 0.0);
    assert!(silent.bands.iter().all(|v| *v == 0.0));
    assert!(silent.events.is_empty());
    let samples: Vec<_> = (0..8000)
        .map(|i| (std::f64::consts::TAU * 440.0 * i as f64 / 8000.0).sin() * 0.2)
        .collect();
    let sound = Analysis::from_samples(&samples, 0.0).at(0.5, 1.0);
    assert!(sound.energy > 0.1);
    let peak = sound
        .bands
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap()
        .0;
    assert!(
        (15..=18).contains(&peak),
        "440Hz must occupy its logarithmic band, got {peak}"
    );
    assert!(sound.waveform.iter().any(|v| v.abs() > 0.1));
}
