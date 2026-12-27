//! `export-timeline` and `import-timeline`: `OpenTimelineIO`, FCPXML and EDL
//! (`docs/QUESTIONS.md`, "Timeline interchange (#506)").

use super::{
    CliError, CliOutcome, CommandEngine, OsString, PathBuf, SequenceId, load, parse_uuid,
    save_atomic,
};

/// `export-timeline --project P --sequence ID --output FILE`: writes the
/// sequence in the format the output's extension names.
pub(super) fn run_export_timeline(arguments: &[OsString]) -> Result<CliOutcome, CliError> {
    let [
        command,
        project_flag,
        project_path,
        sequence_flag,
        sequence_value,
        output_flag,
        output,
    ] = arguments
    else {
        return Err(CliError::Usage);
    };
    if command != "export-timeline"
        || project_flag != "--project"
        || sequence_flag != "--sequence"
        || output_flag != "--output"
    {
        return Err(CliError::Usage);
    }
    let sequence_id = SequenceId::from_uuid(parse_uuid(sequence_value.clone(), "--sequence")?);
    let project = load(&PathBuf::from(project_path))?;
    let path = PathBuf::from(output);
    let report = prism_interchange::export_timeline(&project, sequence_id, &path)
        .map_err(|error| CliError::Interchange(error.to_string()))?;
    Ok(CliOutcome::TimelineExported {
        path,
        report: report.lines().to_vec(),
    })
}

/// `import-timeline --project P --input FILE`: adds the `.otio`,
/// `.fcpxml` or `.xml` file's timeline to the project as a new sequence.
pub(super) fn run_import_timeline(arguments: &[OsString]) -> Result<CliOutcome, CliError> {
    let [command, project_flag, project_path, input_flag, input] = arguments else {
        return Err(CliError::Usage);
    };
    if command != "import-timeline" || project_flag != "--project" || input_flag != "--input" {
        return Err(CliError::Usage);
    }
    let project_path = PathBuf::from(project_path);
    let mut project = load(&project_path)?;
    let plan = prism_interchange::import_timeline(&project, &PathBuf::from(input))
        .map_err(|error| CliError::Interchange(error.to_string()))?;
    CommandEngine::execute_transaction(&mut project, "Import Timeline", plan.commands)
        .map_err(|error| CliError::Command(error.to_string()))?;
    save_atomic(&project, &project_path)?;
    Ok(CliOutcome::TimelineImported {
        path: project_path,
        sequence_id: plan.sequence_id.as_uuid().to_string(),
        report: plan.report.lines().to_vec(),
    })
}
