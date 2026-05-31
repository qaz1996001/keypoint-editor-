/// Data model structures for keypoint annotations.
///
/// Contains: KeypointData, Status, Classification, FrameAnnotation, KP_NAMES.
use std::collections::HashMap;

use crate::angles;

// ── Data structures ──

#[derive(Debug, Clone)]
pub struct KeypointData {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub visible: bool,
    pub conf: Option<f64>,
}

impl Default for KeypointData {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            visible: true,
            conf: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Unchecked,
    Confirmed,
    Corrected,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Unchecked => "unchecked",
            Status::Confirmed => "confirmed",
            Status::Corrected => "corrected",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "confirmed" => Status::Confirmed,
            "corrected" => Status::Corrected,
            _ => Status::Unchecked,
        }
    }

    pub fn is_checked(&self) -> bool {
        matches!(self, Status::Confirmed | Status::Corrected)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Classification {
    #[default]
    None,
    Natural,   // 自然
    Flexion,   // 前傾
    Extension, // 後仰
}

impl Classification {
    pub fn as_str(&self) -> &'static str {
        match self {
            Classification::None => "",
            Classification::Natural => "\u{81ea}\u{7136}", // 自然
            Classification::Flexion => "\u{524d}\u{50be}", // 前傾
            Classification::Extension => "\u{5f8c}\u{4ef0}", // 後仰
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "\u{81ea}\u{7136}" => Classification::Natural,
            "\u{524d}\u{50be}" => Classification::Flexion,
            "\u{5f8c}\u{4ef0}" => Classification::Extension,
            _ => Classification::None,
        }
    }

    pub fn color(&self) -> Option<(u8, u8, u8)> {
        match self {
            Classification::None => None,
            Classification::Natural => Some((102, 153, 204)), // #6699cc
            Classification::Flexion => Some((204, 102, 51)),  // #cc6633
            Classification::Extension => Some((102, 204, 51)), // #66cc33
        }
    }

    pub fn is_some(&self) -> bool {
        !matches!(self, Classification::None)
    }
}

/// Extra keypoint names from ViTPose hybrid CSV (read-only reference points).
pub const EXTRA_KP_NAMES: [&str; 9] = [
    "L_Eye",
    "R_Eye",
    "L_Ear",
    "R_Ear",
    "L_Shoulder",
    "R_Shoulder",
    "L_Hip",
    "R_Hip",
    "ShoulderMid",
];

#[derive(Debug, Clone)]
pub struct FrameAnnotation {
    pub image_name: String,
    pub eye: KeypointData,
    pub ear: KeypointData,
    pub c7: KeypointData,
    pub cva: Option<f64>,
    pub hta: Option<f64>,
    pub delta_cva: Option<f64>,
    pub delta_hta: Option<f64>,
    pub status: Status,
    pub classification: Classification,
    /// ViTPose reference keypoints (hybrid CSV only). Key = e.g. "L_Eye", "R_Ear".
    pub extra_keypoints: HashMap<String, KeypointData>,
    /// Raw extra fields from the original CSV row, preserved for hybrid round-trip.
    /// Keys are column names not managed by the editor (e.g. "Eye_Side", "FHD").
    pub raw_extra_fields: HashMap<String, String>,
}

impl Default for FrameAnnotation {
    fn default() -> Self {
        Self {
            image_name: String::new(),
            eye: KeypointData::default(),
            ear: KeypointData::default(),
            c7: KeypointData::default(),
            cva: None,
            hta: None,
            delta_cva: None,
            delta_hta: None,
            status: Status::Unchecked,
            classification: Classification::default(),
            extra_keypoints: HashMap::new(),
            raw_extra_fields: HashMap::new(),
        }
    }
}

impl FrameAnnotation {
    pub fn keypoint_mut(&mut self, name: &str) -> Option<&mut KeypointData> {
        match name {
            "eye" => Some(&mut self.eye),
            "ear" => Some(&mut self.ear),
            "c7" => Some(&mut self.c7),
            _ => None,
        }
    }

    pub fn keypoint(&self, name: &str) -> Option<&KeypointData> {
        match name {
            "eye" => Some(&self.eye),
            "ear" => Some(&self.ear),
            "c7" => Some(&self.c7),
            _ => None,
        }
    }

    /// Recompute CVA and HTA from current keypoint positions.
    pub fn recompute_angles(&mut self) {
        self.cva = None;
        self.hta = None;

        if self.ear.visible && self.c7.visible && self.ear.x.is_some() && self.c7.x.is_some() {
            self.cva = Some(angles::compute_cva(
                self.ear.x.unwrap(),
                self.ear.y.unwrap(),
                self.c7.x.unwrap(),
                self.c7.y.unwrap(),
            ));
        }

        // HTA only needs eye + ear (CM03 definition: eye-ear vs vertical)
        if self.eye.visible && self.ear.visible && self.eye.x.is_some() && self.ear.x.is_some() {
            self.hta = angles::compute_hta(
                self.eye.x.unwrap(),
                self.eye.y.unwrap(),
                self.ear.x.unwrap(),
                self.ear.y.unwrap(),
                0.0, // c7 not used by CM03 HTA formula
                0.0,
            );
        }
    }
}

pub const KP_NAMES: [&str; 3] = ["eye", "ear", "c7"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classification_from_str() {
        assert_eq!(Classification::from_str(""), Classification::None);
        assert_eq!(
            Classification::from_str("\u{81ea}\u{7136}"),
            Classification::Natural
        );
        assert_eq!(
            Classification::from_str("\u{524d}\u{50be}"),
            Classification::Flexion
        );
        assert_eq!(
            Classification::from_str("\u{5f8c}\u{4ef0}"),
            Classification::Extension
        );
        assert_eq!(Classification::from_str("garbage"), Classification::None);
        assert_eq!(Classification::from_str("  "), Classification::None);
    }
}
