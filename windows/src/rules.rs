// What to block. The same rules as Resources/blocker.js, for addresses read from the address bar.

pub struct Rules {
    pub on: bool,
    pub sites: Vec<String>,
    pub extra: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct Verdict {
    pub name: String,
    pub to: &'static str,
}

enum Path {
    Any,
    Part(&'static [&'static str]),  // a folder with this name anywhere in the path
    First(&'static str),            // only the first folder
}

struct Site {
    key: &'static str,
    name: &'static str,
    hosts: &'static [&'static str],
    path: Path,
    to: &'static str,
}

const REELS: Path = Path::Part(&["reel", "reels"]);
const SITES: &[Site] = &[
    // Only the short videos. Instagram chats and YouTube itself stay open.
    Site { key: "reels", name: "Instagram Reels", hosts: &["instagram.com"], path: REELS, to: "https://www.instagram.com/direct/inbox/" },
    Site { key: "shorts", name: "YouTube Shorts", hosts: &["youtube.com"], path: Path::First("shorts"), to: "https://www.youtube.com/" },
    Site { key: "more", name: "Facebook Reels", hosts: &["facebook.com"], path: REELS, to: "https://www.facebook.com/messages/" },
    Site { key: "more", name: "Snapchat Spotlight", hosts: &["snapchat.com"], path: Path::First("spotlight"), to: "https://www.snapchat.com/web" },
    Site { key: "more", name: "TikTok", hosts: &["tiktok.com"], path: Path::Any, to: "about:blank" },
    Site { key: "netflix", name: "Netflix", hosts: &["netflix.com"], path: Path::Any, to: "about:blank" },
    Site { key: "prime", name: "Prime Video", hosts: &["primevideo.com"], path: Path::Any, to: "about:blank" },
    Site { key: "hotstar", name: "JioHotstar", hosts: &["hotstar.com", "jiohotstar.com"], path: Path::Any, to: "about:blank" },
];
const AMAZON_VIDEO: &[&str] = &["/gp/video", "/amazon-video", "/prime-video"]; // shopping stays open

// Browsers often hide "https://" and "www.", so both forms are accepted.
fn parse(text: &str) -> Option<(String, String)> {
    let text = text.trim().to_lowercase();
    let rest = match text.find("://") {
        Some(i) if matches!(&text[..i], "http" | "https") => &text[i + 3..],
        Some(_) => return None,
        None => &text[..],
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next()?.split(':').next()?;
    if !host.contains('.') || host.contains(char::is_whitespace) {
        return None; // a search, not an address
    }
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    Some((host.to_string(), path.to_string()))
}

fn under(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|h| h.ends_with('.'))
}

pub fn verdict(address: &str, rules: &Rules) -> Option<Verdict> {
    let (host, path) = parse(address)?;
    let on = |key: &str| rules.sites.iter().any(|s| s == key);
    for s in SITES.iter().filter(|s| on(s.key)) {
        let mut parts = path.split('/').skip(1);
        let hit = match &s.path {
            Path::Any => true,
            Path::Part(names) => parts.any(|p| names.contains(&p)),
            Path::First(name) => parts.next() == Some(name),
        };
        if hit && s.hosts.iter().any(|h| under(&host, h)) {
            return Some(Verdict { name: s.name.into(), to: s.to });
        }
    }
    let amazon = host.starts_with("amazon.") || host.contains(".amazon.");
    if on("prime") && amazon && AMAZON_VIDEO.iter().any(|p| path.contains(p)) {
        return Some(Verdict { name: "Prime Video".into(), to: "about:blank" });
    }
    let site = rules.extra.iter().find(|s| under(&host, s))?;
    Some(Verdict { name: site.clone(), to: "about:blank" })
}

// Windows apps of the streaming sites, by window title.
pub fn blocked_app(title: &str, rules: &Rules) -> Option<&'static str> {
    const APPS: &[(&str, &str, &[&str])] = &[
        ("prime", "Prime Video", &["prime video", "amazon prime video", "prime video for windows", "amazon prime video for windows"]),
        ("netflix", "Netflix", &["netflix"]),
        ("hotstar", "JioHotstar", &["hotstar", "jiohotstar", "disney+ hotstar"]),
    ];
    let title = title.trim().to_lowercase();
    APPS.iter().find(|(key, _, names)| rules.sites.iter().any(|s| s == key) && names.contains(&title.as_str())).map(|a| a.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        let sites = ["reels", "shorts", "more", "prime", "netflix", "hotstar"];
        Rules { on: true, sites: sites.map(String::from).to_vec(), extra: vec!["x.com".into()] }
    }
    fn name(url: &str) -> Option<String> {
        verdict(url, &rules()).map(|v| v.name)
    }

    #[test]
    fn blocks_what_it_should() {
        for (url, site) in [
            ("instagram.com/reels/abc", "Instagram Reels"),
            ("https://www.instagram.com/someone/reel/xyz/?igsh=1", "Instagram Reels"),
            ("youtube.com/shorts/abc", "YouTube Shorts"),
            ("m.youtube.com/shorts", "YouTube Shorts"),
            ("facebook.com/reel/123", "Facebook Reels"),
            ("snapchat.com/spotlight/a", "Snapchat Spotlight"),
            ("www.tiktok.com", "TikTok"),
            ("https://www.netflix.com/watch/1", "Netflix"),
            ("amazon.in/gp/video/detail/1", "Prime Video"),
            ("https://www.amazon.co.uk/Amazon-Video/b", "Prime Video"),
            ("primevideo.com/region/eu", "Prime Video"),
            ("www.hotstar.com/in", "JioHotstar"),
            ("x.com/home", "x.com"),
        ] {
            assert_eq!(name(url).as_deref(), Some(site), "{url}");
        }
    }

    #[test]
    fn leaves_the_rest_alone() {
        for url in [
            "", "netflix", "netflix.com reviews", "how to quit instagram reels", "instagram.com/direct/inbox", "instagram.com/reelsfan",
            "instagram.com", "youtube.com/watch?v=shorts", "youtube.com/@shorts", "amazon.in/dp/B0", "notnetflix.com", "netflix.com.example.org",
            "google.com/search?q=netflix.com/reels", "about:blank", "chrome://settings", "file:///c:/x.com/a", "box.com", "edge://newtab",
        ] {
            assert_eq!(name(url), None, "{url}");
        }
    }

    #[test]
    fn follows_the_switches() {
        let off = Rules { on: true, sites: vec!["shorts".into()], extra: vec![] };
        assert!(verdict("netflix.com", &off).is_none());
        assert!(verdict("youtube.com/shorts/1", &off).is_some());
        assert_eq!(blocked_app("Netflix", &rules()), Some("Netflix"));
        assert_eq!(blocked_app("Netflix", &off), None);
        assert_eq!(blocked_app("Netflix notes.docx - Word", &rules()), None);
    }

    // A page we send someone to must not be blocked itself, or the tab would loop.
    #[test]
    fn never_sends_to_a_blocked_page() {
        for s in SITES {
            assert!(verdict(s.to, &rules()).is_none(), "{}", s.name);
        }
    }
}
