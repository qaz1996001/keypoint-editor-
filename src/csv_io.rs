/// CSV I/O for keypoint annotations.
///
/// Supports two CSV formats:
///   - Legacy: CVA_HTA_report.csv (Image, Eye_X..C7_Y, CVA, HTA, ΔCVA, ΔHTA, Status, Classification)
///   - Hybrid: hybrid_report.csv (adds ViTPose reference points, FHD, Eye_Side, etc.)
///
/// File encoding: UTF-8 with BOM (EF BB BF). Float precision: 1 decimal for
/// coordinates, 2 decimals for angles. Status: unchecked/confirmed/corrected.
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{Classification, EXTRA_KP_NAMES, FrameAnnotation, KeypointData, Status};

// ── CSV helpers ──

/// Parse a float from a CSV cell. Empty/whitespace → None.
pub fn parse_float(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        trimmed.parse().ok()
    }
}

/// Format a float for CSV output. None → empty string.
pub fn fmt_float(val: Option<f64>, decimals: usize) -> String {
    match val {
        Some(v) => format!("{:.prec$}", v, prec = decimals),
        None => String::new(),
    }
}

/// Format a keypoint's x/y for CSV. Invisible → ("", "").
fn fmt_kp(kp: &KeypointData, decimals: usize) -> (String, String) {
    if kp.visible {
        (fmt_float(kp.x, decimals), fmt_float(kp.y, decimals))
    } else {
        (String::new(), String::new())
    }
}

/// Strip UTF-8 BOM from the beginning of file contents.
pub fn strip_bom(s: &str) -> &str {
    s.strip_prefix('\u{FEFF}').unwrap_or(s)
}

/// Detect which CSV files exist in a session directory.
/// Returns (report_csv_path, confidence_csv_path).
/// Prefers hybrid_report.csv over CVA_HTA_report.csv.
pub fn detect_csv_paths(session_dir: &Path) -> (PathBuf, PathBuf) {
    let hybrid_csv = session_dir.join("hybrid_report.csv");
    let hybrid_conf = session_dir.join("hybrid_confidence.csv");
    let legacy_csv = session_dir.join("CVA_HTA_report.csv");
    let legacy_conf = session_dir.join("confidence.csv");

    if hybrid_csv.exists() {
        let conf = if hybrid_conf.exists() {
            hybrid_conf
        } else {
            legacy_conf
        };
        (hybrid_csv, conf)
    } else {
        (legacy_csv, legacy_conf)
    }
}

/// Check if a session directory has any recognized CSV report.
pub fn has_report_csv(session_dir: &Path) -> bool {
    session_dir.join("hybrid_report.csv").exists()
        || session_dir.join("CVA_HTA_report.csv").exists()
}

/// Load confidence data from the appropriate confidence CSV if it exists.
pub fn load_confidence(session_dir: &Path) -> HashMap<String, HashMap<String, String>> {
    let (_, conf_path) = detect_csv_paths(session_dir);
    let mut map = HashMap::new();

    let Ok(content) = fs::read_to_string(&conf_path) else {
        return map;
    };

    let content = strip_bom(&content);
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(content.as_bytes());

    for result in rdr.deserialize::<HashMap<String, String>>() {
        if let Ok(row) = result
            && let Some(img) = row.get("Image")
        {
            map.insert(img.trim().to_string(), row);
        }
    }
    map
}

/// Load a session's annotations from the detected CSV (hybrid or legacy).
pub fn load_session(session_dir: &Path) -> Result<Vec<FrameAnnotation>, String> {
    let (csv_path, _) = detect_csv_paths(session_dir);
    if !csv_path.exists() {
        return Err(format!("No report CSV in {}", session_dir.display()));
    }

    let content = fs::read_to_string(&csv_path)
        .map_err(|e| format!("Failed to read {}: {e}", csv_path.display()))?;
    let content = strip_bom(&content);

    let is_hybrid = csv_path
        .file_name()
        .map(|n| n.to_string_lossy().contains("hybrid_report"))
        .unwrap_or(false);

    let conf_map = load_confidence(session_dir);

    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(content.as_bytes());

    let mut annotations = Vec::new();

    for result in rdr.deserialize::<HashMap<String, String>>() {
        let row = result.map_err(|e| format!("CSV parse error: {e}"))?;

        let img_name = row
            .get("Image")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if img_name.is_empty() {
            continue;
        }

        let get = |key: &str| -> Option<f64> { row.get(key).and_then(|s| parse_float(s)) };

        let conf_row = conf_map.get(&img_name);
        let get_conf = |key: &str| -> Option<f64> {
            conf_row
                .and_then(|r| r.get(key))
                .and_then(|s| parse_float(s))
        };

        let status_str = row.get("Status").map(|s| s.as_str()).unwrap_or("");
        let status = Status::from_str(status_str);

        let mut eye = KeypointData {
            x: get("Eye_X"),
            y: get("Eye_Y"),
            conf: get_conf("Eye_Conf"),
            ..Default::default()
        };
        let mut ear = KeypointData {
            x: get("Ear_X"),
            y: get("Ear_Y"),
            conf: get_conf("Ear_Conf"),
            ..Default::default()
        };
        let mut c7 = KeypointData {
            x: get("C7_X"),
            y: get("C7_Y"),
            conf: get_conf("C7_Conf"),
            ..Default::default()
        };

        // If x/y is None, mark as invisible
        for kp in [&mut eye, &mut ear, &mut c7] {
            if kp.x.is_none() || kp.y.is_none() {
                kp.visible = false;
            }
        }

        // Read extra keypoints from hybrid CSV
        let mut extra_keypoints = HashMap::new();
        if is_hybrid {
            for ek_name in EXTRA_KP_NAMES {
                let ex = get(&format!("{ek_name}_X"));
                let ey = get(&format!("{ek_name}_Y"));
                let ec = get_conf(&format!("{ek_name}_Conf"));
                if ex.is_some() && ey.is_some() {
                    extra_keypoints.insert(
                        ek_name.to_string(),
                        KeypointData {
                            x: ex,
                            y: ey,
                            visible: true,
                            conf: ec,
                        },
                    );
                }
            }
        }

        // Preserve raw extra fields for hybrid round-trip
        let mut raw_extra_fields = HashMap::new();
        if is_hybrid {
            // Columns managed by the editor (we don't store these in raw_extra)
            let managed: std::collections::HashSet<&str> = [
                "Image",
                "Eye_X",
                "Eye_Y",
                "Ear_X",
                "Ear_Y",
                "C7_X",
                "C7_Y",
                "CVA",
                "HTA",
                "\u{0394}CVA",
                "\u{0394}HTA",
                "DCVA",
                "DHTA",
                "Status",
                "Classification",
            ]
            .iter()
            .copied()
            .collect();

            for (key, val) in &row {
                if !managed.contains(key.as_str()) {
                    raw_extra_fields.insert(key.clone(), val.clone());
                }
            }
        }

        annotations.push(FrameAnnotation {
            image_name: img_name,
            eye,
            ear,
            c7,
            cva: get("CVA"),
            hta: get("HTA"),
            delta_cva: get("\u{0394}CVA").or_else(|| get("DCVA")), // ΔCVA or DCVA
            delta_hta: get("\u{0394}HTA").or_else(|| get("DHTA")), // ΔHTA or DHTA
            status,
            classification: Classification::from_str(
                row.get("Classification").map(|s| s.as_str()).unwrap_or(""),
            ),
            extra_keypoints,
            raw_extra_fields,
        });
    }

    Ok(annotations)
}

/// Save annotations to the appropriate CSV with UTF-8 BOM.
/// If the session originally used hybrid_report.csv, saves back to it with all extra columns preserved.
pub fn save_session(session_dir: &Path, annotations: &[FrameAnnotation]) -> Result<(), String> {
    let (csv_path, _) = detect_csv_paths(session_dir);
    let is_hybrid = csv_path
        .file_name()
        .map(|n| n.to_string_lossy().contains("hybrid_report"))
        .unwrap_or(false);

    // For legacy CSV that does not exist yet, fall back to CVA_HTA_report.csv
    let csv_path = if csv_path.exists() {
        csv_path
    } else {
        session_dir.join("CVA_HTA_report.csv")
    };

    let mut output = String::from("\u{FEFF}"); // UTF-8 BOM

    if is_hybrid {
        // Hybrid CSV fieldnames (matching Python)
        let hybrid_fields = [
            "Image",
            "Eye_X",
            "Eye_Y",
            "Ear_X",
            "Ear_Y",
            "C7_X",
            "C7_Y",
            "CVA",
            "HTA",
            "FHD",
            "DCVA",
            "DHTA",
            "Status",
            "Classification",
            "Eye_Side",
            "Ear_Side",
            "C7_Source",
            "L_Eye_X",
            "L_Eye_Y",
            "R_Eye_X",
            "R_Eye_Y",
            "L_Ear_X",
            "L_Ear_Y",
            "R_Ear_X",
            "R_Ear_Y",
            "L_Shoulder_X",
            "L_Shoulder_Y",
            "R_Shoulder_X",
            "R_Shoulder_Y",
            "L_Hip_X",
            "L_Hip_Y",
            "R_Hip_X",
            "R_Hip_Y",
            "ShoulderMid_X",
            "ShoulderMid_Y",
        ];
        output.push_str(&hybrid_fields.join(","));
        output.push('\n');

        for (i, ann) in annotations.iter().enumerate() {
            let (eye_x, eye_y) = fmt_kp(&ann.eye, 1);
            let (ear_x, ear_y) = fmt_kp(&ann.ear, 1);
            let (c7_x, c7_y) = fmt_kp(&ann.c7, 1);
            let cva = fmt_float(ann.cva, 2);
            let hta = fmt_float(ann.hta, 2);
            let delta_cva = if i == 0 {
                String::new()
            } else {
                fmt_float(ann.delta_cva, 2)
            };
            let delta_hta = if i == 0 {
                String::new()
            } else {
                fmt_float(ann.delta_hta, 2)
            };
            let fhd = ann.raw_extra_fields.get("FHD").cloned().unwrap_or_default();

            // Build managed values
            let mut vals: Vec<String> = vec![
                ann.image_name.clone(),
                eye_x,
                eye_y,
                ear_x,
                ear_y,
                c7_x,
                c7_y,
                cva,
                hta,
                fhd,
                delta_cva,
                delta_hta,
                ann.status.as_str().to_string(),
                ann.classification.as_str().to_string(),
            ];

            // Extra fields from raw_extra_fields
            let extra_cols = [
                "Eye_Side",
                "Ear_Side",
                "C7_Source",
                "L_Eye_X",
                "L_Eye_Y",
                "R_Eye_X",
                "R_Eye_Y",
                "L_Ear_X",
                "L_Ear_Y",
                "R_Ear_X",
                "R_Ear_Y",
                "L_Shoulder_X",
                "L_Shoulder_Y",
                "R_Shoulder_X",
                "R_Shoulder_Y",
                "L_Hip_X",
                "L_Hip_Y",
                "R_Hip_X",
                "R_Hip_Y",
                "ShoulderMid_X",
                "ShoulderMid_Y",
            ];
            for col in extra_cols {
                vals.push(ann.raw_extra_fields.get(col).cloned().unwrap_or_default());
            }

            output.push_str(&vals.join(","));
            output.push('\n');
        }
    } else {
        // Legacy CSV
        output.push_str(
            "Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,DCVA,DHTA,Status,Classification\n",
        );

        for (i, ann) in annotations.iter().enumerate() {
            let (eye_x, eye_y) = fmt_kp(&ann.eye, 1);
            let (ear_x, ear_y) = fmt_kp(&ann.ear, 1);
            let (c7_x, c7_y) = fmt_kp(&ann.c7, 1);
            let cva = fmt_float(ann.cva, 2);
            let hta = fmt_float(ann.hta, 2);
            let delta_cva = if i == 0 {
                String::new()
            } else {
                fmt_float(ann.delta_cva, 2)
            };
            let delta_hta = if i == 0 {
                String::new()
            } else {
                fmt_float(ann.delta_hta, 2)
            };

            output.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
                ann.image_name,
                eye_x,
                eye_y,
                ear_x,
                ear_y,
                c7_x,
                c7_y,
                cva,
                hta,
                delta_cva,
                delta_hta,
                ann.status.as_str(),
                ann.classification.as_str()
            ));
        }
    }

    fs::write(&csv_path, output)
        .map_err(|e| format!("Failed to write {}: {e}", csv_path.display()))?;
    Ok(())
}

// ── Baseline & Delta computation ──

/// Compute baseline CVA/HTA from frames classified as Natural.
/// Returns (mean_cva, mean_hta). Either or both may be None if no Natural frames have valid angles.
pub fn compute_baseline(annotations: &[FrameAnnotation]) -> (Option<f64>, Option<f64>) {
    let mut cva_vals = Vec::new();
    let mut hta_vals = Vec::new();
    for ann in annotations {
        if ann.classification == Classification::Natural {
            if let Some(cva) = ann.cva {
                cva_vals.push(cva);
            }
            if let Some(hta) = ann.hta {
                hta_vals.push(hta);
            }
        }
    }
    let mean_cva = if cva_vals.is_empty() {
        None
    } else {
        Some((cva_vals.iter().sum::<f64>() / cva_vals.len() as f64 * 100.0).round() / 100.0)
    };
    let mean_hta = if hta_vals.is_empty() {
        None
    } else {
        Some((hta_vals.iter().sum::<f64>() / hta_vals.len() as f64 * 100.0).round() / 100.0)
    };
    (mean_cva, mean_hta)
}

/// Recompute ΔCVA and ΔHTA for all frames.
/// If baseline is None, falls back to the first valid frame's value.
/// Sign conventions (matching Python / CM03):
///   delta_cva = current - baseline (negative = CVA decreased = flexion)
///   delta_hta = current - baseline
pub fn recompute_all_deltas(
    annotations: &mut [FrameAnnotation],
    baseline_cva: Option<f64>,
    baseline_hta: Option<f64>,
) {
    // Determine effective baseline (fallback to first valid frame)
    let mut b_cva = baseline_cva;
    let mut b_hta = baseline_hta;
    if b_cva.is_none() || b_hta.is_none() {
        for ann in annotations.iter() {
            if b_cva.is_none() {
                b_cva = ann.cva;
            }
            if b_hta.is_none() {
                b_hta = ann.hta;
            }
            if b_cva.is_some() && b_hta.is_some() {
                break;
            }
        }
    }

    for ann in annotations.iter_mut() {
        ann.delta_cva = match (ann.cva, b_cva) {
            (Some(cva), Some(bc)) => Some(((cva - bc) * 100.0).round() / 100.0),
            _ => None,
        };
        ann.delta_hta = match (ann.hta, b_hta) {
            (Some(hta), Some(bh)) => Some(((hta - bh) * 100.0).round() / 100.0),
            _ => None,
        };
    }
}

/// Find the image file for a frame (prefer raw over _points).
pub fn find_image_path(session_dir: &Path, image_name: &str) -> Option<PathBuf> {
    let base = Path::new(image_name)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();

    let raw = session_dir.join(format!("{base}.jpg"));
    if raw.exists() {
        return Some(raw);
    }

    let points = session_dir.join(format!("{base}_points.jpg"));
    if points.exists() {
        return Some(points);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn create_test_csv(dir: &Path, content: &str) {
        fs::write(dir.join("CVA_HTA_report.csv"), content).unwrap();
    }

    #[test]
    fn test_load_session_basic() {
        let dir = tempfile::tempdir().unwrap();
        create_test_csv(
            dir.path(),
            "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status\n\
             frame_001.jpg,100.0,200.0,150.0,250.0,120.0,350.0,78.69,45.00,,,unchecked\n\
             frame_002.jpg,105.0,205.0,155.0,255.0,125.0,355.0,79.00,46.00,0.31,1.00,confirmed\n",
        );

        let anns = load_session(dir.path()).unwrap();
        assert_eq!(anns.len(), 2);
        assert_eq!(anns[0].image_name, "frame_001.jpg");
        assert_eq!(anns[0].eye.x, Some(100.0));
        assert_eq!(anns[0].status, Status::Unchecked);
        assert_eq!(anns[1].status, Status::Confirmed);
    }

    #[test]
    fn test_load_session_missing_c7() {
        let dir = tempfile::tempdir().unwrap();
        create_test_csv(
            dir.path(),
            "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status\n\
             frame_001.jpg,100.0,200.0,150.0,250.0,,,,,,,unchecked\n",
        );

        let anns = load_session(dir.path()).unwrap();
        assert_eq!(anns.len(), 1);
        assert!(anns[0].c7.x.is_none());
        assert!(!anns[0].c7.visible);
    }

    #[test]
    fn test_load_session_invalid_status() {
        let dir = tempfile::tempdir().unwrap();
        create_test_csv(
            dir.path(),
            "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status\n\
             frame_001.jpg,100.0,200.0,150.0,250.0,120.0,350.0,78.69,45.00,,,bogus\n",
        );

        let anns = load_session(dir.path()).unwrap();
        assert_eq!(anns[0].status, Status::Unchecked);
    }

    #[test]
    fn test_save_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let original = "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status\n\
             frame_001.jpg,100.0,200.0,150.0,250.0,120.0,350.0,78.69,45.00,,,unchecked\n\
             frame_002.jpg,105.0,205.0,155.0,255.0,125.0,355.0,79.00,46.00,0.31,1.00,confirmed\n";

        create_test_csv(dir.path(), original);
        let anns = load_session(dir.path()).unwrap();
        save_session(dir.path(), &anns).unwrap();
        let reloaded = load_session(dir.path()).unwrap();

        assert_eq!(reloaded.len(), anns.len());
        for (a, b) in anns.iter().zip(reloaded.iter()) {
            assert_eq!(a.image_name, b.image_name);
            assert_eq!(a.eye.x, b.eye.x);
            assert_eq!(a.ear.x, b.ear.x);
            assert_eq!(a.c7.x, b.c7.x);
            assert_eq!(a.status, b.status);
        }
    }

    #[test]
    fn test_save_bom() {
        let dir = tempfile::tempdir().unwrap();
        let anns = vec![FrameAnnotation {
            image_name: "test.jpg".to_string(),
            eye: KeypointData {
                x: Some(1.0),
                y: Some(2.0),
                visible: true,
                conf: None,
            },
            ear: KeypointData {
                x: Some(3.0),
                y: Some(4.0),
                visible: true,
                conf: None,
            },
            c7: KeypointData {
                x: Some(5.0),
                y: Some(6.0),
                visible: true,
                conf: None,
            },
            cva: Some(78.69),
            hta: Some(45.0),
            delta_cva: None,
            delta_hta: None,
            status: Status::Unchecked,
            classification: Classification::default(),
            ..Default::default()
        }];

        save_session(dir.path(), &anns).unwrap();
        let raw = fs::read(dir.path().join("CVA_HTA_report.csv")).unwrap();
        // Check BOM bytes
        assert_eq!(&raw[..3], &[0xEF, 0xBB, 0xBF]);
    }

    #[test]
    fn test_save_invisible_kp_empty() {
        let dir = tempfile::tempdir().unwrap();
        let anns = vec![FrameAnnotation {
            image_name: "test.jpg".to_string(),
            eye: KeypointData {
                x: Some(1.0),
                y: Some(2.0),
                visible: true,
                conf: None,
            },
            ear: KeypointData {
                x: Some(3.0),
                y: Some(4.0),
                visible: true,
                conf: None,
            },
            c7: KeypointData {
                x: None,
                y: None,
                visible: false,
                conf: None,
            },
            cva: None,
            hta: None,
            delta_cva: None,
            delta_hta: None,
            status: Status::Unchecked,
            classification: Classification::default(),
            ..Default::default()
        }];

        save_session(dir.path(), &anns).unwrap();
        let content = fs::read_to_string(dir.path().join("CVA_HTA_report.csv")).unwrap();
        // C7_X and C7_Y should be empty
        assert!(content.contains("4.0,,,,")); // ear_y, then empty c7_x, c7_y, cva
    }

    #[test]
    fn test_first_frame_delta_empty() {
        let dir = tempfile::tempdir().unwrap();
        let anns = vec![
            FrameAnnotation {
                image_name: "f1.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(80.0),
                hta: Some(45.0),
                delta_cva: Some(5.0), // Should be ignored for frame 0
                delta_hta: Some(3.0),
                status: Status::Unchecked,
                classification: Classification::default(),
                ..Default::default()
            },
            FrameAnnotation {
                image_name: "f2.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(85.0),
                hta: Some(48.0),
                delta_cva: Some(5.0),
                delta_hta: Some(3.0),
                status: Status::Confirmed,
                classification: Classification::default(),
                ..Default::default()
            },
        ];

        save_session(dir.path(), &anns).unwrap();
        let content = fs::read_to_string(dir.path().join("CVA_HTA_report.csv")).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        // First data line (frame 0): delta should be empty, classification empty
        assert!(lines[1].ends_with(",,unchecked,"), "got: {}", lines[1]);
        // Second data line: delta should have values
        assert!(
            lines[2].contains("5.00,3.00,confirmed,"),
            "got: {}",
            lines[2]
        );
    }

    #[test]
    fn test_classification_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        create_test_csv(
            dir.path(),
            "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status,Classification\n\
             f1.jpg,100.0,200.0,150.0,250.0,120.0,350.0,78.69,45.00,,,unchecked,\u{81ea}\u{7136}\n\
             f2.jpg,105.0,205.0,155.0,255.0,125.0,355.0,79.00,46.00,0.31,1.00,confirmed,\u{524d}\u{50be}\n\
             f3.jpg,110.0,210.0,160.0,260.0,130.0,360.0,80.00,47.00,1.31,2.00,corrected,\n",
        );

        let anns = load_session(dir.path()).unwrap();
        assert_eq!(anns[0].classification, Classification::Natural);
        assert_eq!(anns[1].classification, Classification::Flexion);
        assert_eq!(anns[2].classification, Classification::None);

        // Save and reload
        save_session(dir.path(), &anns).unwrap();
        let reloaded = load_session(dir.path()).unwrap();
        assert_eq!(reloaded[0].classification, Classification::Natural);
        assert_eq!(reloaded[1].classification, Classification::Flexion);
        assert_eq!(reloaded[2].classification, Classification::None);
    }

    #[test]
    fn test_csv_without_classification_column() {
        // Old CSV format without Classification column should still load
        let dir = tempfile::tempdir().unwrap();
        create_test_csv(
            dir.path(),
            "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status\n\
             f1.jpg,100.0,200.0,150.0,250.0,120.0,350.0,78.69,45.00,,,unchecked\n",
        );

        let anns = load_session(dir.path()).unwrap();
        assert_eq!(anns.len(), 1);
        assert_eq!(anns[0].classification, Classification::None);
    }

    #[test]
    fn test_compute_baseline() {
        let anns = vec![
            FrameAnnotation {
                image_name: "f1.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(80.0),
                hta: Some(45.0),
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: Classification::Natural,
                ..Default::default()
            },
            FrameAnnotation {
                image_name: "f2.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(82.0),
                hta: Some(47.0),
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: Classification::Natural,
                ..Default::default()
            },
            FrameAnnotation {
                image_name: "f3.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(70.0),
                hta: Some(50.0),
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: Classification::Flexion,
                ..Default::default()
            },
        ];

        let (b_cva, b_hta) = compute_baseline(&anns);
        // Only Natural frames: (80+82)/2=81, (45+47)/2=46
        assert_eq!(b_cva, Some(81.0));
        assert_eq!(b_hta, Some(46.0));
    }

    #[test]
    fn test_compute_baseline_no_natural() {
        let anns = vec![FrameAnnotation {
            image_name: "f1.jpg".to_string(),
            eye: KeypointData::default(),
            ear: KeypointData::default(),
            c7: KeypointData::default(),
            cva: Some(80.0),
            hta: Some(45.0),
            delta_cva: None,
            delta_hta: None,
            status: Status::Unchecked,
            classification: Classification::Flexion,
            ..Default::default()
        }];

        let (b_cva, b_hta) = compute_baseline(&anns);
        assert_eq!(b_cva, None);
        assert_eq!(b_hta, None);
    }

    #[test]
    fn test_recompute_all_deltas() {
        let mut anns = vec![
            FrameAnnotation {
                image_name: "f1.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(80.0),
                hta: Some(45.0),
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: Classification::Natural,
                extra_keypoints: HashMap::new(),
                raw_extra_fields: HashMap::new(),
            },
            FrameAnnotation {
                image_name: "f2.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(75.0),
                hta: Some(48.0),
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: Classification::Flexion,
                extra_keypoints: HashMap::new(),
                raw_extra_fields: HashMap::new(),
            },
        ];

        // baseline = 80.0, 45.0 (from Natural frame)
        recompute_all_deltas(&mut anns, Some(80.0), Some(45.0));

        // delta_cva = current - baseline: 80 - 80 = 0, 75 - 80 = -5
        assert_eq!(anns[0].delta_cva, Some(0.0));
        assert_eq!(anns[1].delta_cva, Some(-5.0));
        // delta_hta = current - baseline: 45 - 45 = 0, 48 - 45 = 3
        assert_eq!(anns[0].delta_hta, Some(0.0));
        assert_eq!(anns[1].delta_hta, Some(3.0));
    }

    #[test]
    fn test_recompute_all_deltas_fallback() {
        // No baseline provided: should use first valid frame
        let mut anns = vec![
            FrameAnnotation {
                image_name: "f1.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(80.0),
                hta: Some(45.0),
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: Classification::default(),
                extra_keypoints: HashMap::new(),
                raw_extra_fields: HashMap::new(),
            },
            FrameAnnotation {
                image_name: "f2.jpg".to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(75.0),
                hta: Some(48.0),
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: Classification::default(),
                extra_keypoints: HashMap::new(),
                raw_extra_fields: HashMap::new(),
            },
        ];

        recompute_all_deltas(&mut anns, None, None);

        // Fallback baseline = first frame: 80.0, 45.0
        // delta_cva = current - baseline: 80-80=0, 75-80=-5
        assert_eq!(anns[0].delta_cva, Some(0.0));
        assert_eq!(anns[1].delta_cva, Some(-5.0));
        assert_eq!(anns[0].delta_hta, Some(0.0));
        assert_eq!(anns[1].delta_hta, Some(3.0));
    }
}
