// Builds the page the window shows: the shared Resources/index.html with Windows wording,
// plus the two bridge scripts and the saved data.
use std::collections::BTreeMap;

const INDEX: &str = include_str!("../../Resources/index.html");
const BRIDGE: &str = include_str!("../../Resources/bridge.js");
const WINDOWS: &str = include_str!("windows.js");

// Mac wording in index.html, and what Windows shows instead. `cargo test` fails if one of
// these is no longer in the page, so a change to the page cannot quietly bring "Mac" back.
pub const WORDS: &[(&str, &str)] = &[
    ("Hide (it stays in the menu bar)", "Hide (it stays by the clock in the taskbar)"),
    ("<h3>Mac app</h3>", "<h3>Windows app</h3>"),
    ("saved on this Mac only.", "saved on this PC only."),
    ("Paused while your Mac was asleep.", "Paused while your PC was asleep."),
    (" is not installed on this Mac.", " is not installed on this PC."),
    (
        "Works in Safari, Chrome, Edge, Brave, Arc, Vivaldi and Opera. Not in Firefox.",
        "Works in Chrome, Edge, Brave and Firefox. It checks the tab you have open in each window.",
    ),
    ("'menu-bar':'menu bar countdown'", "'menu-bar':'taskbar countdown'"),
    ("Glass widget, menu bar countdown, alerts", "Glass widget, taskbar countdown, alerts"),
    (">Change permissions<", ">Notification settings<"),
    ("'⌥ ⇧ P'", "'Alt + Shift + P'"),
    ("'⌥ ⇧ T'", "'Alt + Shift + T'"),
];

pub fn html(saved: &BTreeMap<String, String>) -> String {
    let mut page = INDEX.to_string();
    for (mac, windows) in WORDS {
        page = page.replace(mac, windows);
    }
    // "</script>" inside someone's task name must not end the script early.
    let data = serde_json::to_string(saved).unwrap_or_else(|_| "{}".into()).replace('<', "\\u003c");
    let scripts = format!("<head><script>window.__saved = {data};\n{WINDOWS}\n{BRIDGE}</script>");
    page.replacen("<head>", &scripts, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mac_phrase_is_still_in_the_page() {
        for (mac, _) in WORDS {
            assert!(INDEX.contains(mac), "index.html changed, update WORDS in page.rs: {mac}");
        }
        assert_eq!(INDEX.matches("<head>").count(), 1);
    }

    #[test]
    fn saved_text_cannot_break_out_of_the_script() {
        let saved = BTreeMap::from([("tomato-data".to_string(), "</script><b>".to_string())]);
        assert!(!html(&saved).contains("</script><b>"));
    }
}
