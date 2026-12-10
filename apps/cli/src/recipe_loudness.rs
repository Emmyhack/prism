//! Loudness targets on recipe exports (`docs/QUESTIONS.md`, "Loudness in
//! scripts"): `"web"`, `"broadcast"`, or `{"lufs", "truePeakDbtp"}`.

use super::CliError;
use prism_export::LoudnessTarget;
use serde::Deserialize;

/// A recipe export's `loudness` field.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub(super) enum RecipeLoudness {
    /// `"web"` (-14 LUFS) or `"broadcast"` (-23 LUFS), both -1 dBTP.
    Named(String),
    /// A custom target.
    Custom {
        /// Integrated loudness, -40 to -5 LUFS.
        lufs: f32,
        /// True-peak ceiling, -12 to 0 dBTP (default -1).
        #[serde(rename = "truePeakDbtp", default = "default_ceiling")]
        true_peak_dbtp: f32,
    },
}

const fn default_ceiling() -> f32 {
    -1.0
}

impl RecipeLoudness {
    /// The target export normalises to.
    pub(super) fn target(&self) -> Result<LoudnessTarget, CliError> {
        let target = match self {
            Self::Named(name) => match name.as_str() {
                "web" => LoudnessTarget::WEB,
                "broadcast" => LoudnessTarget::BROADCAST,
                other => {
                    return Err(CliError::Command(format!(
                        "unknown loudness target {other:?}; use \"web\", \"broadcast\" or {{\"lufs\": …}}"
                    )));
                }
            },
            Self::Custom {
                lufs,
                true_peak_dbtp,
            } => LoudnessTarget {
                lufs: *lufs,
                true_peak_ceiling_dbtp: *true_peak_dbtp,
            },
        };
        if !target.is_valid() {
            return Err(CliError::Command(
                "a loudness target needs -40 to -5 LUFS and a true-peak ceiling of -12 to 0 dBTP"
                    .to_owned(),
            ));
        }
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::RecipeLoudness;
    use prism_export::LoudnessTarget;

    fn parse(json: &str) -> Result<RecipeLoudness, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn named_and_custom_targets_parse_and_validate() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(parse("\"web\"")?.target()?, LoudnessTarget::WEB);
        assert_eq!(parse("\"broadcast\"")?.target()?, LoudnessTarget::BROADCAST);
        assert_eq!(
            parse(r#"{"lufs": -16}"#)?.target()?,
            LoudnessTarget {
                lufs: -16.0,
                true_peak_ceiling_dbtp: -1.0
            }
        );
        assert_eq!(
            parse(r#"{"lufs": -19, "truePeakDbtp": -2}"#)?.target()?,
            LoudnessTarget {
                lufs: -19.0,
                true_peak_ceiling_dbtp: -2.0
            }
        );
        assert!(parse("\"loud\"")?.target().is_err());
        assert!(parse(r#"{"lufs": -2}"#)?.target().is_err());
        assert!(
            parse(r#"{"lufs": -16, "truePeakDbtp": 3}"#)?
                .target()
                .is_err()
        );
        assert!(parse(r#"{"truePeakDbtp": -1}"#).is_err());
        Ok(())
    }
}
