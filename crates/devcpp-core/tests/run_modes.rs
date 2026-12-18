//! Dev-C++ Execute-menu run modes.
//!
//! `Run` executes the already-built program, while `Compile & Run` rebuilds
//! first. Keeping these separate preserves the original F10/F11 muscle memory
//! and avoids surprising rebuilds.
use std::fs;

use devcpp_core::build::{self, BuildMessage, RunMode};
use devcpp_core::project::{Project, Unit};

fn hello_project() -> (tempfile::TempDir, Project) {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("main.cpp");
    fs::write(
        &source,
        "#include <cstdio>\nint main(){std::puts(\"hello\");return 0;}\n",
    )
    .expect("write source");

    let mut project = Project::new(dir.path().join("hello.dev"));
    project.units.push(Unit {
        file_name: "main.cpp".to_string(),
        compile_cpp: Some(true),
        ..Unit::default()
    });
    (dir, project)
}

fn wait_for_finish(job: &build::BuildJob) -> (bool, Vec<String>) {
    let mut lines = Vec::new();
    loop {
        match job.recv() {
            Ok(BuildMessage::Finished(ok)) => return (ok, lines),
            Ok(BuildMessage::Line(line)) => lines.push(line),
            Ok(_) => {}
            Err(error) => panic!("build channel closed: {error}"),
        }
    }
}

#[test]
fn run_mode_executes_existing_binary_without_rebuilding() {
    let (_dir, project) = hello_project();

    let build_job = build::start(&project, RunMode::BuildOnly).expect("start build");
    let (built, log) = wait_for_finish(&build_job);
    assert!(built, "initial build failed: {log:?}");

    let executable = project.executable_path();
    let stamp = fs::metadata(&executable)
        .expect("executable metadata")
        .modified()
        .expect("modified timestamp");

    let run_job = build::start(&project, RunMode::Run).expect("start run");
    let (ran, log) = wait_for_finish(&run_job);
    assert!(ran, "run failed: {log:?}");
    assert!(
        log.iter().any(|line| line.contains("hello")),
        "program output must be streamed: {log:?}"
    );

    let stamp_after = fs::metadata(&executable)
        .expect("executable metadata")
        .modified()
        .expect("modified timestamp");
    assert_eq!(stamp, stamp_after, "Run must not rebuild the executable");
}

#[test]
fn compile_run_mode_rebuilds_then_executes() {
    let (_dir, project) = hello_project();

    let job = build::start(&project, RunMode::CompileAndRun).expect("start compile and run");
    let (success, log) = wait_for_finish(&job);
    assert!(success, "compile and run failed: {log:?}");
    assert!(project.executable_path().exists());
    assert!(
        log.iter().any(|line| line.contains("hello")),
        "program output must be streamed: {log:?}"
    );
}
