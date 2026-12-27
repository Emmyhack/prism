//! `import-timeline` and `export-timeline` through the executable.

use std::{fs, process::Command};
use uuid::Uuid;

#[test]
fn imports_and_exports_timelines_by_extension() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join(format!("prism-cli-timeline-{}", Uuid::new_v4()));
    fs::create_dir(&folder)?;
    let project = folder.join("edit.prism");
    let binary = env!("CARGO_BIN_EXE_prism-cli");
    let run = |arguments: &[&std::ffi::OsStr]| Command::new(binary).args(arguments).output();
    let created = run(&[
        "create-project".as_ref(),
        "--project".as_ref(),
        project.as_os_str(),
        "--name".as_ref(),
        "Interchange".as_ref(),
    ])?;
    assert!(created.status.success());

    let source = folder.join("from final cut.fcpxml");
    fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/interchange/final_cut.fcpxml"
        ),
        &source,
    )?;
    let imported = run(&[
        "import-timeline".as_ref(),
        "--project".as_ref(),
        project.as_os_str(),
        "--input".as_ref(),
        source.as_os_str(),
    ])?;
    assert!(
        imported.status.success(),
        "{}",
        String::from_utf8_lossy(&imported.stderr)
    );
    let said = String::from_utf8(imported.stdout)?;
    assert!(said.contains("imported sequence"), "{said}");
    assert!(
        said.contains("  1 clip with no media file was left as a gap"),
        "{said}"
    );
    let sequence_id = said
        .split("imported sequence ")
        .nth(1)
        .and_then(|rest| rest.lines().next())
        .ok_or("no sequence ID")?
        .to_owned();

    let inspected = run(&[
        "inspect".as_ref(),
        "--project".as_ref(),
        project.as_os_str(),
    ])?;
    let json: serde_json::Value = serde_json::from_slice(&inspected.stdout)?;
    assert_eq!(json["sequences"][0]["name"], "Interview cut");
    assert_eq!(json["revision"], 1);

    for name in ["again.otio", "again.fcpxml", "again.xml", "again.edl"] {
        let output = folder.join(name);
        let arguments = [
            "export-timeline".as_ref(),
            "--project".as_ref(),
            project.as_os_str(),
            "--sequence".as_ref(),
            sequence_id.as_ref(),
            "--output".as_ref(),
            output.as_os_str(),
        ];
        let exported = run(&arguments)?;
        assert!(
            exported.status.success(),
            "{}",
            String::from_utf8_lossy(&exported.stderr)
        );
        assert!(output.is_file());
        // The file is never replaced.
        let again = run(&arguments)?;
        assert!(!again.status.success());
        assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    }
    let edl = fs::read_to_string(folder.join("again.edl"))?;
    assert!(edl.starts_with("TITLE: Interview cut\n"));
    let refused = run(&[
        "import-timeline".as_ref(),
        "--project".as_ref(),
        project.as_os_str(),
        "--input".as_ref(),
        folder.join("again.edl").as_os_str(),
    ])?;
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("cannot import them"));
    fs::remove_dir_all(&folder)?;
    Ok(())
}
