//! What the commands say.

use serde_json::json;
use steelmc_audio::cli::{Change, change, status};
use steelmc_audio::eq::{MIC_PRESETS, OUTPUT_PRESETS};
use steelmc_audio::settings::Settings;

#[test]
fn each_change_says_what_it_did() {
    let settings = Settings::default();
    let said = |c| change(&settings, c).1;
    assert_eq!(said(Change::Balance(-30)), "Balance: Game 100%, Chat 70%, when the headset has no dial to set it.");
    assert_eq!(said(Change::Eq(Some(OUTPUT_PRESETS[1].1))), "EQ: bass (6 5 4 2 0 0 0 0 0 0 dB).");
    assert_eq!(said(Change::MicEq(Some([1.5; 10]))), "Mic EQ: 1.5 1.5 1.5 1.5 1.5 1.5 1.5 1.5 1.5 1.5 dB.");
    assert_eq!(said(Change::Output(None)), "Output: the SteelSeries headset found.");
    let (new, _) = change(&settings, Change::Mic(Some("usb_mic".into())));
    assert_eq!((new.mic.as_deref(), new.mix), (Some("usb_mic"), true));
}

#[test]
fn status_says_where_it_plays_and_who_sets_the_mix() {
    let mut settings = Settings { on: true, mic_eq: Some(MIC_PRESETS[1].1), ..Settings::default() };
    let state = json!({"running": true, "output": "Arctis Nova 7", "mic": "Arctis Nova 7 mic", "mix": "dial", "game": 100, "chat": 40});
    let text = status(&settings, Some(7), Some(&state));
    assert!(text.starts_with("Running (process 7), playing to Arctis Nova 7.\n"), "{text}");
    assert!(text.contains("Game and Chat: on, set by the headset's dial: Game 100%, Chat 40%\n"));
    assert!(text.contains("Mic EQ: clear (-12 -9 -4 0 0 1 3 3 1 0 dB), on Arctis Nova 7 mic\n"));
    assert!(status(&settings, None, None).starts_with("On, but not running"));
    settings.on = false;
    settings.mix = false;
    let text = status(&settings, None, None);
    assert!(text.starts_with("Off.") && text.contains("Game and Chat: off\n"), "{text}");
    let waiting = json!({"running": false, "note": "No SteelSeries headset output is there now."});
    assert!(status(&settings, Some(7), Some(&waiting)).starts_with("Running (process 7), waiting: No SteelSeries"));
}
