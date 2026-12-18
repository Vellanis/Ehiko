mod common;
use common::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[test]
fn saving_while_files_come_and_go() {
    let e = Env::new("busy-folder");
    let mut c = Checks::new();
    e.write("proj/keep.txt", "keep\n");
    e.run("al", "proj", &["start", "--preset", "just-me"]);
    let churn = e.path("proj/build");
    std::fs::create_dir_all(&churn).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = {
        let stop = stop.clone();
        let churn = churn.clone();
        std::thread::spawn(move || {
            let mut n = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let dir = churn.join(format!("step{}", n % 4));
                let _ = std::fs::create_dir_all(&dir);
                for i in 0..40 {
                    let _ = std::fs::write(dir.join(format!("f{i}.o")), vec![b'x'; 2048 + (n as usize % 7)]);
                }
                let _ = std::fs::remove_dir_all(churn.join(format!("step{}", (n + 2) % 4)));
                n += 1;
            }
        })
    };
    let mut failures = Vec::new();
    for i in 0..25 {
        e.write("proj/keep.txt", &format!("keep {i}\n"));
        let o = e.run("al", "proj", &["save", &format!("round {i}")]);
        if o.lines().any(|l| l.starts_with("ehiko: ")) || o.contains("panicked") {
            failures.push(o);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true, Ordering::Relaxed);
    worker.join().unwrap();
    c.check("saving works while a build adds and removes files", failures.is_empty(), &failures.join("\n---\n"));
    let o = e.run("al", "proj", &["history"]);
    c.check("every save made a version", o.contains("round 24"), &o);
    let o = e.run("al", "proj", &["save", "settled"]);
    c.check("a later save still works", !o.lines().any(|l| l.starts_with("ehiko: ")), &o);
    c.finish();
}
