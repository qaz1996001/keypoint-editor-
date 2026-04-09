/// YOLO Pose dataset export from confirmed/corrected annotations.
///
/// Outputs: images/{train,val}/, labels/{train,val}/, data.yaml, manifest.json
/// Format matches convert_to_yolo_pose.py output exactly.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rand::seq::SliceRandom;
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::csv_io;
use crate::session::SessionInfo;

/// Bounding box padding in pixels around visible keypoints.
const BBOX_PADDING: f64 = 80.0;

/// Result of a YOLO Pose export operation.
#[derive(Debug)]
pub struct ExportResult {
    pub train_count: usize,
    pub val_count: usize,
    pub skipped: usize,
    pub subjects: Vec<String>,
    pub data_yaml_path: PathBuf,
}

/// A single sample ready for export.
struct ExportSample {
    uid: String,
    img_path: PathBuf,
    eye: (Option<f64>, Option<f64>, bool),
    ear: (Option<f64>, Option<f64>, bool),
    c7: (Option<f64>, Option<f64>, bool),
    subject: String,
}

/// Export all confirmed/corrected frames from the given sessions as a YOLO Pose dataset.
///
/// - Collects frames with status confirmed/corrected and at least 2 visible keypoints
/// - 80/20 train/val split with seed 42
/// - Copies images and generates YOLO Pose labels
/// - Writes data.yaml and manifest.json
pub fn export_yolo_pose(
    session_infos: &[SessionInfo],
    output_dir: &Path,
    root: &Path,
) -> Result<ExportResult, String> {
    // Collect all qualifying samples
    let mut all_samples: Vec<ExportSample> = Vec::new();

    for info in session_infos {
        let anns = match csv_io::load_session(&info.path) {
            Ok(a) => a,
            Err(_) => continue,
        };

        for ann in &anns {
            if !ann.status.is_checked() {
                continue;
            }

            // Count visible keypoints with coordinates
            let kps = [
                (ann.eye.x, ann.eye.y, ann.eye.visible),
                (ann.ear.x, ann.ear.y, ann.ear.visible),
                (ann.c7.x, ann.c7.y, ann.c7.visible),
            ];
            let n_vis = kps
                .iter()
                .filter(|(x, _y, v)| *v && x.is_some())
                .count();
            if n_vis < 2 {
                continue;
            }

            // Find image file (prefer raw over _points)
            let base = Path::new(&ann.image_name)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();

            let img_path = {
                let raw = info.path.join(format!("{base}.jpg"));
                if raw.exists() {
                    raw
                } else {
                    let points = info.path.join(format!("{base}_points.jpg"));
                    if points.exists() {
                        points
                    } else {
                        continue;
                    }
                }
            };

            let uid = format!(
                "{}_{}_{}_{base}",
                info.subject, info.camera, info.position
            );

            all_samples.push(ExportSample {
                uid,
                img_path,
                eye: (ann.eye.x, ann.eye.y, ann.eye.visible),
                ear: (ann.ear.x, ann.ear.y, ann.ear.visible),
                c7: (ann.c7.x, ann.c7.y, ann.c7.visible),
                subject: info.subject.clone(),
            });
        }
    }

    if all_samples.is_empty() {
        return Err("No confirmed/corrected frames to export.".to_string());
    }

    // Shuffle with seed 42, then 80/20 split
    let mut rng = StdRng::seed_from_u64(42);
    all_samples.shuffle(&mut rng);

    let n_val = std::cmp::max(1, all_samples.len() / 5);
    let (val_samples, train_samples) = all_samples.split_at(n_val);

    // Create directories
    for split in &["train", "val"] {
        fs::create_dir_all(output_dir.join("images").join(split))
            .map_err(|e| format!("Failed to create images/{split} directory: {e}"))?;
        fs::create_dir_all(output_dir.join("labels").join(split))
            .map_err(|e| format!("Failed to create labels/{split} directory: {e}"))?;
    }

    let mut skipped = 0;

    for (split_name, samples) in [("train", train_samples), ("val", val_samples)] {
        for sample in samples {
            match process_sample(sample, output_dir, split_name) {
                Ok(()) => {}
                Err(_) => {
                    skipped += 1;
                }
            }
        }
    }

    // Collect unique subjects
    let mut subjects: Vec<String> = all_samples
        .iter()
        .map(|s| s.subject.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    subjects.sort();

    // Write data.yaml (raw string, not serde, to match Python yaml.dump output)
    let data_yaml_path = output_dir.join("data.yaml");
    let abs_output = output_dir
        .canonicalize()
        .unwrap_or_else(|_| output_dir.to_path_buf());
    let abs_output_str = abs_output.to_string_lossy().replace('\\', "/");
    let data_yaml_content = format!(
        "path: {abs_output_str}\n\
         train: images/train\n\
         val: images/val\n\
         kpt_shape: [3, 3]\n\
         flip_idx: [0, 1, 2]\n\
         names:\n\
         \x20 0: neck\n"
    );
    fs::write(&data_yaml_path, &data_yaml_content)
        .map_err(|e| format!("Failed to write data.yaml: {e}"))?;

    // Write manifest.json
    let root_str = root.to_string_lossy().replace('\\', "/");
    let yaml_path_str = data_yaml_path
        .canonicalize()
        .unwrap_or_else(|_| data_yaml_path.clone())
        .to_string_lossy()
        .replace('\\', "/");

    let train_count = train_samples.len();
    let val_count = val_samples.len();

    let manifest = serde_json::json!({
        "created": chrono::Local::now().to_rfc3339(),
        "source": root_str,
        "total_exported": train_count + val_count,
        "train_samples": train_count,
        "val_samples": val_count,
        "skipped": skipped,
        "subjects": subjects,
        "data_yaml": yaml_path_str,
        "train_command": format!("uv run train_yolo_pose.py --data {yaml_path_str}")
    });

    let manifest_path = output_dir.join("manifest.json");
    let manifest_str = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("Failed to serialize manifest: {e}"))?;
    fs::write(&manifest_path, &manifest_str)
        .map_err(|e| format!("Failed to write manifest.json: {e}"))?;

    Ok(ExportResult {
        train_count,
        val_count,
        skipped,
        subjects,
        data_yaml_path,
    })
}

/// Process a single sample: read image dimensions, generate label, copy image.
fn process_sample(
    sample: &ExportSample,
    output_dir: &Path,
    split_name: &str,
) -> Result<(), String> {
    // Read image to get dimensions
    let (img_w, img_h) = read_image_dimensions(&sample.img_path)?;
    let img_w = img_w as f64;
    let img_h = img_h as f64;

    let kps = [sample.eye, sample.ear, sample.c7];

    // Compute bounding box from visible keypoints
    let xs: Vec<f64> = kps
        .iter()
        .filter_map(|(x, _y, v)| if *v { *x } else { None })
        .collect();
    let ys: Vec<f64> = kps
        .iter()
        .filter_map(|(_x, y, v)| if *v { *y } else { None })
        .collect();

    if xs.is_empty() || ys.is_empty() {
        return Err("No visible keypoints with coordinates".to_string());
    }

    let x_min = (xs.iter().cloned().fold(f64::INFINITY, f64::min) - BBOX_PADDING).max(0.0);
    let x_max = (xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) + BBOX_PADDING).min(img_w);
    let y_min = (ys.iter().cloned().fold(f64::INFINITY, f64::min) - BBOX_PADDING).max(0.0);
    let y_max = (ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) + BBOX_PADDING).min(img_h);

    let cx = (x_min + x_max) / 2.0 / img_w;
    let cy = (y_min + y_max) / 2.0 / img_h;
    let bw = (x_max - x_min) / img_w;
    let bh = (y_max - y_min) / img_h;

    // Build label line: class bbox_cx bbox_cy bbox_w bbox_h kp1_x kp1_y kp1_vis ...
    let mut parts = vec![
        "0".to_string(),
        format!("{cx:.6}"),
        format!("{cy:.6}"),
        format!("{bw:.6}"),
        format!("{bh:.6}"),
    ];

    for (kx, ky, vis) in &kps {
        if *vis && kx.is_some() && ky.is_some() {
            parts.push(format!("{:.6}", kx.unwrap() / img_w));
            parts.push(format!("{:.6}", ky.unwrap() / img_h));
            parts.push("2".to_string());
        } else {
            parts.push("0".to_string());
            parts.push("0".to_string());
            parts.push("0".to_string());
        }
    }

    let label_line = parts.join(" ");

    // Copy image
    let dst_img = output_dir
        .join("images")
        .join(split_name)
        .join(format!("{}.jpg", sample.uid));
    fs::copy(&sample.img_path, &dst_img)
        .map_err(|e| format!("Failed to copy image: {e}"))?;

    // Write label
    let dst_label = output_dir
        .join("labels")
        .join(split_name)
        .join(format!("{}.txt", sample.uid));
    fs::write(&dst_label, format!("{label_line}\n"))
        .map_err(|e| format!("Failed to write label: {e}"))?;

    Ok(())
}

/// Read image dimensions without decoding the full image.
fn read_image_dimensions(path: &Path) -> Result<(u32, u32), String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| format!("Failed to open image {}: {e}", path.display()))?;
    let dims = reader
        .into_dimensions()
        .map_err(|e| format!("Failed to read image dimensions {}: {e}", path.display()))?;
    Ok(dims)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    /// Create a minimal test JPEG file with known dimensions.
    fn create_test_jpeg(path: &Path, width: u32, height: u32) {
        let img = image::RgbImage::new(width, height);
        img.save(path).unwrap();
    }

    fn make_test_session(
        dir: &Path,
        frames: &[(&str, Status, bool, bool, bool)],
    ) {
        // frames: (name, status, has_eye, has_ear, has_c7)
        let mut csv_content = String::from(
            "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,\u{0394}CVA,\u{0394}HTA,Status,Classification\n"
        );
        for (name, status, has_eye, has_ear, has_c7) in frames {
            let eye_x = if *has_eye { "100.0" } else { "" };
            let eye_y = if *has_eye { "200.0" } else { "" };
            let ear_x = if *has_ear { "150.0" } else { "" };
            let ear_y = if *has_ear { "250.0" } else { "" };
            let c7_x = if *has_c7 { "120.0" } else { "" };
            let c7_y = if *has_c7 { "350.0" } else { "" };
            csv_content.push_str(&format!(
                "{name},{eye_x},{eye_y},{ear_x},{ear_y},{c7_x},{c7_y},,,,,{},\n",
                status.as_str()
            ));
            // Create a test image
            create_test_jpeg(&dir.join(name), 640, 480);
        }
        fs::write(dir.join("CVA_HTA_report.csv"), csv_content).unwrap();
    }

    #[test]
    fn test_export_basic() {
        let root = tempfile::tempdir().unwrap();
        let session_dir = root.path().join("subj1").join("cam1").join("sit");
        fs::create_dir_all(&session_dir).unwrap();

        make_test_session(
            &session_dir,
            &[
                ("frame_001.jpg", Status::Confirmed, true, true, true),
                ("frame_002.jpg", Status::Corrected, true, true, false),
                ("frame_003.jpg", Status::Unchecked, true, true, true),
            ],
        );

        let info = SessionInfo::from_path(&session_dir, root.path());
        let output_dir = root.path().join("export_out");
        fs::create_dir_all(&output_dir).unwrap();

        let result = export_yolo_pose(&[info], &output_dir, root.path()).unwrap();

        // frame_003 is unchecked, so only 2 frames exported
        assert_eq!(result.train_count + result.val_count, 2);
        assert!(result.train_count > 0);
        assert!(result.val_count > 0 || result.train_count == 2);
        assert_eq!(result.skipped, 0);
        assert!(output_dir.join("data.yaml").exists());
        assert!(output_dir.join("manifest.json").exists());

        // Check data.yaml content
        let yaml_content = fs::read_to_string(output_dir.join("data.yaml")).unwrap();
        assert!(yaml_content.contains("kpt_shape: [3, 3]"));
        assert!(yaml_content.contains("flip_idx: [0, 1, 2]"));
        assert!(yaml_content.contains("0: neck"));

        // Check manifest.json
        let manifest_str = fs::read_to_string(output_dir.join("manifest.json")).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&manifest_str).unwrap();
        assert_eq!(manifest["total_exported"].as_u64().unwrap(), 2);
    }

    #[test]
    fn test_export_no_confirmed() {
        let root = tempfile::tempdir().unwrap();
        let session_dir = root.path().join("subj1").join("cam1").join("sit");
        fs::create_dir_all(&session_dir).unwrap();

        make_test_session(
            &session_dir,
            &[("frame_001.jpg", Status::Unchecked, true, true, true)],
        );

        let info = SessionInfo::from_path(&session_dir, root.path());
        let output_dir = root.path().join("export_out");
        fs::create_dir_all(&output_dir).unwrap();

        let result = export_yolo_pose(&[info], &output_dir, root.path());
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("No confirmed"));
    }

    #[test]
    fn test_export_insufficient_keypoints() {
        let root = tempfile::tempdir().unwrap();
        let session_dir = root.path().join("subj1").join("cam1").join("sit");
        fs::create_dir_all(&session_dir).unwrap();

        // Only 1 visible keypoint
        make_test_session(
            &session_dir,
            &[("frame_001.jpg", Status::Confirmed, true, false, false)],
        );

        let info = SessionInfo::from_path(&session_dir, root.path());
        let output_dir = root.path().join("export_out");
        fs::create_dir_all(&output_dir).unwrap();

        let result = export_yolo_pose(&[info], &output_dir, root.path());
        assert!(result.is_err()); // No frames qualify
    }

    #[test]
    fn test_label_format() {
        // Verify the YOLO label format directly
        let root = tempfile::tempdir().unwrap();
        let session_dir = root.path().join("subj1").join("cam1").join("sit");
        fs::create_dir_all(&session_dir).unwrap();

        make_test_session(
            &session_dir,
            &[("frame_001.jpg", Status::Confirmed, true, true, true)],
        );

        let info = SessionInfo::from_path(&session_dir, root.path());
        let output_dir = root.path().join("export_out");
        fs::create_dir_all(&output_dir).unwrap();

        let result = export_yolo_pose(&[info], &output_dir, root.path()).unwrap();
        assert_eq!(result.train_count + result.val_count, 1);

        // Find the label file
        let mut found_label = None;
        for split in &["train", "val"] {
            let label_dir = output_dir.join("labels").join(split);
            if let Ok(entries) = fs::read_dir(&label_dir) {
                for entry in entries.flatten() {
                    if entry.path().extension().map(|e| e == "txt").unwrap_or(false) {
                        found_label = Some(entry.path());
                    }
                }
            }
        }

        let label_path = found_label.expect("Should have at least one label file");
        let label_content = fs::read_to_string(label_path).unwrap();
        let parts: Vec<&str> = label_content.trim().split_whitespace().collect();

        // class + 4 bbox + 3*3 keypoints = 14 parts
        assert_eq!(parts.len(), 14, "Label should have 14 parts, got: {}", label_content);
        assert_eq!(parts[0], "0", "Class should be 0");

        // All keypoints visible (eye, ear, c7): vis should be 2
        assert_eq!(parts[7], "2");  // eye vis
        assert_eq!(parts[10], "2"); // ear vis
        assert_eq!(parts[13], "2"); // c7 vis
    }

    #[test]
    fn test_dcva_dhta_fallback() {
        // Test H4: DCVA/DHTA column name compatibility
        let dir = tempfile::tempdir().unwrap();
        let csv_content = "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,DCVA,DHTA,Status\n\
             frame_001.jpg,100.0,200.0,150.0,250.0,120.0,350.0,78.69,45.00,,,unchecked\n\
             frame_002.jpg,105.0,205.0,155.0,255.0,125.0,355.0,79.00,46.00,0.31,1.00,confirmed\n";
        fs::write(dir.path().join("CVA_HTA_report.csv"), csv_content).unwrap();

        let anns = csv_io::load_session(dir.path()).unwrap();
        assert_eq!(anns.len(), 2);
        assert_eq!(anns[1].delta_cva, Some(0.31));
        assert_eq!(anns[1].delta_hta, Some(1.0));
    }

    #[test]
    fn test_detect_csv_paths_legacy() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("CVA_HTA_report.csv"), "test").unwrap();

        let (csv_path, conf_path) = csv_io::detect_csv_paths(dir.path());
        assert!(csv_path.to_string_lossy().contains("CVA_HTA_report.csv"));
        assert!(conf_path.to_string_lossy().contains("confidence.csv"));
    }

    #[test]
    fn test_detect_csv_paths_hybrid() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("hybrid_report.csv"), "test").unwrap();
        fs::write(dir.path().join("hybrid_confidence.csv"), "test").unwrap();

        let (csv_path, conf_path) = csv_io::detect_csv_paths(dir.path());
        assert!(csv_path.to_string_lossy().contains("hybrid_report.csv"));
        assert!(conf_path.to_string_lossy().contains("hybrid_confidence.csv"));
    }

    #[test]
    fn test_detect_csv_paths_hybrid_no_hybrid_conf() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("hybrid_report.csv"), "test").unwrap();
        // No hybrid_confidence.csv, falls back to confidence.csv

        let (csv_path, conf_path) = csv_io::detect_csv_paths(dir.path());
        assert!(csv_path.to_string_lossy().contains("hybrid_report.csv"));
        assert!(conf_path.to_string_lossy().contains("confidence.csv"));
    }
}
