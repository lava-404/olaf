use jobpilot_core::job::AtsKind;
use jobpilot_discovery::detect::*;
use jobpilot_discovery::html::html_to_text;
use jobpilot_discovery::http::guard_public_url;

#[test]
fn detects_from_urls() {
    let d = |u| detect_from_url(u).map(|x| (x.kind, x.token));
    assert_eq!(d("https://boards.greenhouse.io/stripe"), Some((AtsKind::Greenhouse, "stripe".into())));
    assert_eq!(d("https://job-boards.greenhouse.io/figma/jobs/123"), Some((AtsKind::Greenhouse, "figma".into())));
    assert_eq!(d("https://boards.greenhouse.io/embed/job_board?for=acme"), Some((AtsKind::Greenhouse, "acme".into())));
    assert_eq!(d("https://jobs.lever.co/spotify/abc-123"), Some((AtsKind::Lever, "spotify".into())));
    assert_eq!(d("https://jobs.ashbyhq.com/ramp"), Some((AtsKind::Ashby, "ramp".into())));
    assert_eq!(d("https://jobs.smartrecruiters.com/Visa/74399-x"), Some((AtsKind::SmartRecruiters, "Visa".into())));
    assert_eq!(d("https://example.com/careers"), None);
    assert_eq!(d("not a url"), None);
}

#[test]
fn detects_from_html() {
    let h = r#"<html><script src="https://boards.greenhouse.io/embed/job_board/js?for=acme"></script></html>"#;
    assert_eq!(detect_from_html(h).unwrap().token, "acme");
    let h2 = r#"<a href="https://jobs.lever.co/zeta">Jobs</a>"#;
    assert_eq!(detect_from_html(h2).unwrap().kind, AtsKind::Lever);
    assert!(detect_from_html("<p>no ats here</p>").is_none());
}

#[test]
fn ssrf_guard() {
    for bad in ["http://localhost/x", "http://127.0.0.1/", "http://10.0.0.5/", "http://192.168.1.1/", "http://169.254.169.254/latest", "http://[::1]/", "file:///etc/passwd", "ftp://x.test/", "http://printer.local/"] {
        assert!(guard_public_url(bad).is_err(), "{bad} must be rejected");
    }
    assert!(guard_public_url("https://example.com/careers").is_ok());
}

#[test]
fn html_to_text_strips_scripts_and_decodes() {
    let t = html_to_text("<p>Hello&nbsp;<b>World</b></p><script>alert(1)</script><style>p{}</style><ul><li>A</li><li>B &amp; C</li></ul>&#8211;", false);
    assert!(t.contains("Hello World"), "{t}");
    assert!(!t.contains("alert") && !t.contains("p{}"));
    assert!(t.contains("- A") && t.contains("- B & C"));
    assert!(t.contains('\u{2013}'));
}
