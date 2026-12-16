mod common;
use common::*;
use std::path::Path;

fn files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

#[test]
fn ehiko_has_no_web_page() {
    let mut c = Checks::new();
    c.section("the program is terminal only");
    let mut all = Vec::new();
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    let web: Vec<String> = all.iter().filter(|p| matches!(p.extension().and_then(|x| x.to_str()), Some("html" | "htm" | "css" | "js"))).map(|p| p.display().to_string()).collect();
    c.check("the program's source has no web page files", web.is_empty(), &format!("{web:?}"));
    let serving: Vec<String> = all.iter().filter(|p| std::fs::read_to_string(p).map(|s| s.contains("text/html") || s.contains("<!DOCTYPE") || s.contains("<html")).unwrap_or(false)).map(|p| p.display().to_string()).collect();
    c.check("nothing in the program serves a web page", serving.is_empty(), &format!("{serving:?}"));
    let opens: Vec<String> = all.iter().filter(|p| std::fs::read_to_string(p).map(|s| s.contains("xdg-open") || s.contains("\"start\", \"\"")).unwrap_or(false)).map(|p| p.display().to_string()).collect();
    c.check("nothing in the program opens a browser", opens.is_empty(), &format!("{opens:?}"));
    let links: Vec<String> = all.iter().filter(|p| std::fs::read_to_string(p).map(|s| s.contains("ehiko.org")).unwrap_or(false)).map(|p| p.display().to_string()).collect();
    c.check("the program points to no website of its own", links.is_empty(), &format!("{links:?}"));
    let e = Env::new("terminal-only");
    let o = e.run("al", ".", &["ui"]);
    c.check("ehiko ui explains there is no browser page and points to VS Code", o.contains("has no browser page") && o.contains("VS Code"), &o);
    let o = e.run("al", ".", &["help"]);
    c.check("help lists no browser page", !o.contains("ehiko ui") && !o.contains("in your browser"), &o);
    c.finish();
}
