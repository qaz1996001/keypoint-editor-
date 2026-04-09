"""
Keypoint Editor — 頸部 3-keypoint 標註修正工具。

AIAA 閉環的人工修正步驟：
  載入推論結果 → 顯示圖片+關鍵點 → 拖拉修正 → 儲存 → 匯回訓練集

用法:
    uv run keypoint_editor.py inference_results/yolo26_v3/男01號/右機/坐
    uv run keypoint_editor.py inference_results/yolo26_v3  --recursive
"""

import argparse
import csv
import math
import os
import sys
from dataclasses import dataclass, field
from pathlib import Path

import cv2
import numpy as np
from PySide6.QtCore import QPoint, QPointF, QRect, QSize, Qt, Signal, Slot
from PySide6.QtGui import (
    QColor,
    QImage,
    QKeySequence,
    QPainter,
    QPen,
    QPixmap,
    QShortcut,
    QUndoCommand,
    QUndoStack,
)
from PySide6.QtWidgets import (
    QApplication,
    QCheckBox,
    QComboBox,
    QDialog,
    QDialogButtonBox,
    QDoubleSpinBox,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QLineEdit,
    QMainWindow,
    QProgressBar,
    QPushButton,
    QRadioButton,
    QSlider,
    QSpinBox,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

# ── 資料結構 ──


@dataclass
class KeypointData:
    """單一關鍵點。"""

    x: float | None = None
    y: float | None = None
    visible: bool = True
    conf: float | None = None


@dataclass
class FrameAnnotation:
    """單一幀的標註資料。"""

    image_name: str = ""
    eye: KeypointData = field(default_factory=KeypointData)
    ear: KeypointData = field(default_factory=KeypointData)
    c7: KeypointData = field(default_factory=KeypointData)
    cva: float | None = None
    hta: float | None = None
    delta_cva: float | None = None
    delta_hta: float | None = None
    status: str = "unchecked"  # unchecked / confirmed / corrected
    classification: str = ""  # "" / "自然" / "前傾" / "後仰"
    # ViTPose 唯讀參考點 (hybrid CSV 才有)
    extra_keypoints: dict[str, KeypointData] = field(default_factory=dict)


KP_NAMES = ["eye", "ear", "c7"]
KP_COLORS = {
    "eye": QColor(0, 255, 0),  # green
    "ear": QColor(255, 165, 0),  # orange
    "c7": QColor(255, 0, 0),  # red
}
SKELETON = [("eye", "ear"), ("ear", "c7")]

# ViTPose 唯讀參考點 (hybrid mode)
EXTRA_KP_NAMES = [
    "L_Eye",
    "R_Eye",
    "L_Ear",
    "R_Ear",
    "L_Shoulder",
    "R_Shoulder",
    "L_Hip",
    "R_Hip",
    "ShoulderMid",
]
EXTRA_KP_COLORS = {
    "L_Eye": QColor(0, 255, 0, 120),
    "R_Eye": QColor(0, 200, 0, 120),
    "L_Ear": QColor(255, 165, 0, 120),
    "R_Ear": QColor(200, 130, 0, 120),
    "L_Shoulder": QColor(255, 0, 255, 160),
    "R_Shoulder": QColor(200, 0, 200, 160),
    "L_Hip": QColor(0, 255, 255, 160),
    "R_Hip": QColor(0, 200, 200, 160),
    "ShoulderMid": QColor(255, 255, 0, 160),
}
EXTRA_SKELETON = [
    ("L_Eye", "L_Ear"),
    ("R_Eye", "R_Ear"),
    ("L_Ear", "L_Shoulder"),
    ("R_Ear", "R_Shoulder"),
    ("L_Shoulder", "R_Shoulder"),
    ("L_Shoulder", "L_Hip"),
    ("R_Shoulder", "R_Hip"),
    ("L_Hip", "R_Hip"),
    ("L_Shoulder", "ShoulderMid"),
    ("R_Shoulder", "ShoulderMid"),
]
KP_RADIUS = 3
KP_GRAB_RADIUS = 20


# ── 角度計算 ──


def compute_cva(ear_x: float, ear_y: float, c7_x: float, c7_y: float) -> float:
    """CVA (CM03 論文定義): ear→C7 連線與 C7 水平線的夾角。abs 消除面向差異。"""
    dx = abs(ear_x - c7_x)
    dy = abs(c7_y - ear_y)
    if dx == 0 and dy == 0:
        return 0.0
    return round(math.degrees(math.atan2(dy, dx)), 2)


def compute_hta(
    eye_x: float,
    eye_y: float,
    ear_x: float,
    ear_y: float,
    c7_x: float | None = None,
    c7_y: float | None = None,
) -> float | None:
    """HTA (CM03 論文定義): eye-ear 連線與通過 ear 垂直線的夾角。只需 eye+ear。"""
    dx = eye_x - ear_x
    dy = eye_y - ear_y
    dist = math.sqrt(dx * dx + dy * dy)
    if dist == 0:
        return None
    cos_angle = max(-1.0, min(1.0, -dy / dist))
    return round(math.degrees(math.acos(cos_angle)), 2)


def compute_fhd(ear_x: float, ear_y: float, c7_x: float, c7_y: float) -> float:
    """FHD (CM03 論文定義): ear 到 C7 的水平距離 (pixel)。"""
    return round(abs(ear_x - c7_x), 1)


# ── Undo/Redo ──


class MoveKeypointCommand(QUndoCommand):
    def __init__(
        self,
        editor: "ImageCanvas",
        frame_idx: int,
        kp_name: str,
        old_x: float | None,
        old_y: float | None,
        new_x: float,
        new_y: float,
    ):
        super().__init__(f"Move {kp_name}")
        self._editor = editor
        self._frame_idx = frame_idx
        self._kp_name = kp_name
        self._old_x, self._old_y = old_x, old_y
        self._new_x, self._new_y = new_x, new_y

    def redo(self) -> None:
        self._editor.set_kp_position(
            self._frame_idx, self._kp_name, self._new_x, self._new_y
        )

    def undo(self) -> None:
        self._editor.set_kp_position(
            self._frame_idx, self._kp_name, self._old_x, self._old_y
        )


class BatchOffsetCommand(QUndoCommand):
    """批次偏移多幀多關鍵點（單次 undo 還原整批）。"""

    def __init__(
        self,
        editor: "ImageCanvas",
        frame_indices: list[int],
        offsets: dict[str, tuple[float, float]],  # {kp_name: (dx, dy)}
        old_positions: dict[int, dict[str, tuple[float | None, float | None]]],
        old_statuses: dict[int, str],
    ):
        n = len(frame_indices)
        super().__init__(f"Batch offset {n} frames")
        self._editor = editor
        self._frame_indices = frame_indices
        self._offsets = offsets
        self._old_positions = old_positions
        self._old_statuses = old_statuses

    def redo(self) -> None:
        for idx in self._frame_indices:
            ann = self._editor._annotations[idx]
            for kp_name, (dx, dy) in self._offsets.items():
                kp: KeypointData = getattr(ann, kp_name)
                if kp.visible and kp.x is not None and kp.y is not None:
                    kp.x += dx
                    kp.y += dy
            self._editor._recompute_angles(ann)
            ann.status = "batch-corrected"
        if self._editor._current_idx in self._frame_indices:
            self._editor.update()
            self._editor.keypoint_moved.emit()

    def undo(self) -> None:
        for idx in self._frame_indices:
            ann = self._editor._annotations[idx]
            for kp_name, (old_x, old_y) in self._old_positions[idx].items():
                kp: KeypointData = getattr(ann, kp_name)
                kp.x, kp.y = old_x, old_y
                kp.visible = old_x is not None and old_y is not None
            self._editor._recompute_angles(ann)
            ann.status = self._old_statuses[idx]
        if self._editor._current_idx in self._frame_indices:
            self._editor.update()
            self._editor.keypoint_moved.emit()


class BatchOffsetDialog(QDialog):
    """批次偏移對話框：支援個別 keypoint 偏移量、幀範圍選擇。"""

    def __init__(
        self,
        parent: QWidget,
        total_frames: int,
        current_idx: int,
        suggested_offsets: dict[str, tuple[float, float]],
        n_confirmed: int,
    ):
        super().__init__(parent)
        self.setWindowTitle("Batch Offset")
        self.setMinimumWidth(400)

        layout = QVBoxLayout(self)

        # ── 偏移量區塊 ──
        offset_group = QGroupBox("Offset (px)")
        offset_layout = QVBoxLayout(offset_group)

        self._spins: dict[str, tuple[QDoubleSpinBox, QDoubleSpinBox]] = {}
        for kp_name in KP_NAMES:
            row = QHBoxLayout()
            lbl = QLabel(f"{kp_name}:")
            lbl.setFixedWidth(35)
            lbl.setStyleSheet(f"color: {KP_COLORS[kp_name].name()}; font-weight: bold;")

            sx = QDoubleSpinBox()
            sx.setRange(-500, 500)
            sx.setDecimals(1)
            sx.setSingleStep(0.5)
            sx.setPrefix("dx: ")
            dx_val = suggested_offsets.get(kp_name, (0, 0))[0]
            sx.setValue(dx_val)

            sy = QDoubleSpinBox()
            sy.setRange(-500, 500)
            sy.setDecimals(1)
            sy.setSingleStep(0.5)
            sy.setPrefix("dy: ")
            dy_val = suggested_offsets.get(kp_name, (0, 0))[1]
            sy.setValue(dy_val)

            row.addWidget(lbl)
            row.addWidget(sx)
            row.addWidget(sy)
            offset_layout.addLayout(row)
            self._spins[kp_name] = (sx, sy)

        # 統一偏移 checkbox
        self._chk_uniform = QCheckBox("Uniform (same offset for all keypoints)")
        self._chk_uniform.setChecked(self._is_uniform(suggested_offsets))
        self._chk_uniform.toggled.connect(self._on_uniform_toggled)
        offset_layout.addWidget(self._chk_uniform)

        layout.addWidget(offset_group)

        # ── 幀範圍區塊 ──
        scope_group = QGroupBox("Scope")
        scope_layout = QVBoxLayout(scope_group)

        self._rb_all = QRadioButton(f"All frames (1-{total_frames})")
        self._rb_all_except = QRadioButton("All except current frame")
        self._rb_range = QRadioButton("Custom range:")

        self._rb_all_except.setChecked(True)

        scope_layout.addWidget(self._rb_all)
        scope_layout.addWidget(self._rb_all_except)

        range_row = QHBoxLayout()
        range_row.addWidget(self._rb_range)
        self._spin_from = QSpinBox()
        self._spin_from.setRange(1, total_frames)
        self._spin_from.setValue(1)
        self._spin_from.setPrefix("From: ")
        self._spin_to = QSpinBox()
        self._spin_to.setRange(1, total_frames)
        self._spin_to.setValue(total_frames)
        self._spin_to.setPrefix("To: ")
        range_row.addWidget(self._spin_from)
        range_row.addWidget(self._spin_to)
        scope_layout.addLayout(range_row)

        self._chk_skip_confirmed = QCheckBox(
            f"Skip confirmed frames ({n_confirmed} frames)"
        )
        self._chk_skip_confirmed.setChecked(True)
        scope_layout.addWidget(self._chk_skip_confirmed)

        layout.addWidget(scope_group)

        # ── 資訊 ──
        self._lbl_info = QLabel("")
        self._lbl_info.setStyleSheet("color: #888; font-size: 11px;")
        layout.addWidget(self._lbl_info)

        # ── 按鈕 ──
        btn_box = QDialogButtonBox(
            QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel
        )
        btn_box.accepted.connect(self.accept)
        btn_box.rejected.connect(self.reject)
        layout.addWidget(btn_box)

        self._total_frames = total_frames
        self._current_idx = current_idx

    def _is_uniform(self, offsets: dict[str, tuple[float, float]]) -> bool:
        vals = list(offsets.values())
        if not vals:
            return True
        return all(v == vals[0] for v in vals)

    def _on_uniform_toggled(self, checked: bool) -> None:
        if checked:
            # 同步所有 KP 到 eye 的值
            ref_sx, ref_sy = self._spins["eye"]
            for kp_name in KP_NAMES:
                if kp_name == "eye":
                    continue
                sx, sy = self._spins[kp_name]
                sx.setValue(ref_sx.value())
                sy.setValue(ref_sy.value())
                sx.setEnabled(False)
                sy.setEnabled(False)
            ref_sx.valueChanged.connect(self._sync_uniform)
            ref_sy.valueChanged.connect(self._sync_uniform)
        else:
            ref_sx, ref_sy = self._spins["eye"]
            try:
                ref_sx.valueChanged.disconnect(self._sync_uniform)
                ref_sy.valueChanged.disconnect(self._sync_uniform)
            except RuntimeError:
                pass
            for kp_name in KP_NAMES:
                sx, sy = self._spins[kp_name]
                sx.setEnabled(True)
                sy.setEnabled(True)

    def _sync_uniform(self) -> None:
        ref_sx, ref_sy = self._spins["eye"]
        for kp_name in KP_NAMES:
            if kp_name == "eye":
                continue
            sx, sy = self._spins[kp_name]
            sx.setValue(ref_sx.value())
            sy.setValue(ref_sy.value())

    def get_offsets(self) -> dict[str, tuple[float, float]]:
        result = {}
        for kp_name in KP_NAMES:
            sx, sy = self._spins[kp_name]
            dx, dy = sx.value(), sy.value()
            if dx != 0.0 or dy != 0.0:
                result[kp_name] = (dx, dy)
        return result

    def get_frame_range(self) -> tuple[int, int] | None:
        """回傳 (from_idx, to_idx) 0-based inclusive，或 None 表全部。"""
        if self._rb_all.isChecked():
            return (0, self._total_frames - 1)
        elif self._rb_all_except.isChecked():
            return (0, self._total_frames - 1)  # 過濾 current 在外面處理
        elif self._rb_range.isChecked():
            return (self._spin_from.value() - 1, self._spin_to.value() - 1)
        return (0, self._total_frames - 1)

    def skip_confirmed(self) -> bool:
        return self._chk_skip_confirmed.isChecked()

    def exclude_current(self) -> bool:
        return self._rb_all_except.isChecked()


# ── 資料載入 ──


def _detect_csv_paths(session_dir: str) -> tuple[str, str]:
    """偵測 session 目錄中可用的 CSV: hybrid 優先，fallback 到 CVA_HTA_report。"""
    hybrid_csv = os.path.join(session_dir, "hybrid_report.csv")
    hybrid_conf = os.path.join(session_dir, "hybrid_confidence.csv")
    legacy_csv = os.path.join(session_dir, "CVA_HTA_report.csv")
    legacy_conf = os.path.join(session_dir, "confidence.csv")

    if os.path.exists(hybrid_csv):
        return hybrid_csv, hybrid_conf if os.path.exists(hybrid_conf) else legacy_conf
    return legacy_csv, legacy_conf


def load_session(session_dir: str) -> tuple[list[FrameAnnotation], dict[str, dict]]:
    """載入一個推論結果目錄的標註資料。支援 hybrid_report.csv 和 CVA_HTA_report.csv。"""
    csv_path, conf_path = _detect_csv_paths(session_dir)

    # 載入 confidence
    conf_map: dict[str, dict] = {}
    if os.path.exists(conf_path):
        with open(conf_path, "r", encoding="utf-8-sig") as f:
            for row in csv.DictReader(f):
                conf_map[row["Image"].strip()] = row

    annotations: list[FrameAnnotation] = []
    with open(csv_path, "r", encoding="utf-8-sig") as f:
        reader = csv.DictReader(f)
        for row in reader:
            img_name = row["Image"].strip()
            if not img_name:
                continue

            def pf(val: str) -> float | None:
                v = val.strip() if val else ""
                return float(v) if v else None

            conf = conf_map.get(img_name, {})

            # 讀取 Status 欄位（如果存在，保留先前的修正紀錄）
            status = row.get("Status", "").strip()
            if status not in ("unchecked", "confirmed", "corrected"):
                status = "unchecked"

            ann = FrameAnnotation(
                image_name=img_name,
                eye=KeypointData(
                    x=pf(row["Eye_X"]),
                    y=pf(row["Eye_Y"]),
                    conf=pf(conf.get("Eye_Conf", "")),
                ),
                ear=KeypointData(
                    x=pf(row["Ear_X"]),
                    y=pf(row["Ear_Y"]),
                    conf=pf(conf.get("Ear_Conf", "")),
                ),
                c7=KeypointData(
                    x=pf(row["C7_X"]),
                    y=pf(row["C7_Y"]),
                    conf=pf(conf.get("C7_Conf", "")),
                ),
                cva=pf(row.get("CVA", "")),
                hta=pf(row.get("HTA", "")),
                delta_cva=pf(row.get("DCVA", row.get("\u0394CVA", ""))),
                delta_hta=pf(row.get("DHTA", row.get("\u0394HTA", ""))),
                status=status,
                classification=row.get("Classification", "").strip(),
            )

            # 如果 x/y 是 None，設為不可見
            for kp in [ann.eye, ann.ear, ann.c7]:
                if kp.x is None or kp.y is None:
                    kp.visible = False

            # 讀取 hybrid CSV 的 ViTPose 唯讀參考點
            for ek_name in EXTRA_KP_NAMES:
                ex = pf(row.get(f"{ek_name}_X", ""))
                ey = pf(row.get(f"{ek_name}_Y", ""))
                ec_key = f"{ek_name}_Conf"
                ec = pf(conf.get(ec_key, ""))
                if ex is not None and ey is not None:
                    ann.extra_keypoints[ek_name] = KeypointData(
                        x=ex, y=ey, visible=True, conf=ec
                    )

            annotations.append(ann)

    return annotations, conf_map


def save_session(session_dir: str, annotations: list[FrameAnnotation]) -> None:
    """儲存修正後的標註。自動偵測寫回 hybrid 或 legacy CSV。"""
    csv_path, _ = _detect_csv_paths(session_dir)
    is_hybrid = "hybrid_report" in os.path.basename(csv_path)

    def fmt(val: float | None, d: int = 1) -> str:
        if val is None:
            return ""
        return f"{val:.{d}f}"

    # 讀取原始 hybrid CSV 的 extra fields（Eye_Side, ShoulderMid 等）
    extra_data: dict[str, dict] = {}
    if is_hybrid and os.path.exists(csv_path):
        with open(csv_path, "r", encoding="utf-8-sig") as f:
            for row in csv.DictReader(f):
                extra_data[row["Image"].strip()] = row

    if is_hybrid:
        # hybrid: 保留所有原始欄位，只更新 editor 管理的欄位
        fieldnames = [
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
        ]
    else:
        fieldnames = [
            "Image",
            "Eye_X",
            "Eye_Y",
            "Ear_X",
            "Ear_Y",
            "C7_X",
            "C7_Y",
            "CVA",
            "HTA",
            "DCVA",
            "DHTA",
            "Status",
            "Classification",
        ]

    with open(csv_path, "w", newline="", encoding="utf-8-sig") as f:
        writer = csv.DictWriter(f, fieldnames=fieldnames)
        writer.writeheader()
        for i, ann in enumerate(annotations):
            # FHD
            fhd = None
            if (
                ann.ear.visible
                and ann.c7.visible
                and ann.ear.x is not None
                and ann.c7.x is not None
            ):
                fhd = compute_fhd(ann.ear.x, ann.ear.y, ann.c7.x, ann.c7.y)

            row: dict[str, str] = {
                "Image": ann.image_name,
                "Eye_X": fmt(ann.eye.x) if ann.eye.visible else "",
                "Eye_Y": fmt(ann.eye.y) if ann.eye.visible else "",
                "Ear_X": fmt(ann.ear.x) if ann.ear.visible else "",
                "Ear_Y": fmt(ann.ear.y) if ann.ear.visible else "",
                "C7_X": fmt(ann.c7.x) if ann.c7.visible else "",
                "C7_Y": fmt(ann.c7.y) if ann.c7.visible else "",
                "CVA": fmt(ann.cva, 2),
                "HTA": fmt(ann.hta, 2),
                "DCVA": "" if i == 0 else fmt(ann.delta_cva, 2),
                "DHTA": "" if i == 0 else fmt(ann.delta_hta, 2),
                "Status": ann.status,
                "Classification": ann.classification,
            }

            if is_hybrid:
                row["FHD"] = fmt(fhd)
                # 從原始 CSV 回填 extra fields
                orig = extra_data.get(ann.image_name, {})
                for key in fieldnames:
                    if key not in row:
                        row[key] = orig.get(key, "")

            writer.writerow(row)


# ── 圖片畫布 ──


class ImageCanvas(QWidget):
    """顯示圖片和可拖拉關鍵點的畫布。"""

    keypoint_moved = Signal()
    frame_changed = Signal(int)

    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.setMinimumSize(640, 480)
        self.setMouseTracking(True)

        self._pixmap: QPixmap | None = None
        self._annotations: list[FrameAnnotation] = []
        self._current_idx: int = 0
        self._session_dir: str = ""

        # 拖拉狀態
        self._dragging_kp: str | None = None
        self._selected_kp: str = "eye"
        self._drag_start_x: float | None = None
        self._drag_start_y: float | None = None

        # 放置模式（人工加入缺失的 keypoint）
        self._placing_kp: str | None = None

        # 縮放/平移
        self._scale: float = 1.0
        self._offset_x: float = 0.0
        self._offset_y: float = 0.0
        self._view_initialized: bool = False  # 第一次載入才 fit

        # 平移拖拉（中鍵或右鍵）
        self._panning: bool = False
        self._pan_start_x: float = 0.0
        self._pan_start_y: float = 0.0
        self._pan_offset_start_x: float = 0.0
        self._pan_offset_start_y: float = 0.0

        # Undo
        self.undo_stack = QUndoStack(self)

    def set_data(self, session_dir: str, annotations: list[FrameAnnotation]) -> None:
        self._session_dir = session_dir
        self._annotations = annotations
        self._current_idx = 0
        self._load_current_image()

    def _load_current_image(self) -> None:
        if not self._annotations:
            return
        ann = self._annotations[self._current_idx]
        base = os.path.splitext(ann.image_name)[0]
        img_path = os.path.join(self._session_dir, f"{base}.jpg")
        img_points_path = os.path.join(self._session_dir, f"{base}_points.jpg")

        if not os.path.exists(img_path):
            img_path = img_points_path

        if not os.path.exists(img_path):
            self._pixmap = None
            self.update()
            return

        buf = np.fromfile(img_path, dtype=np.uint8)
        img = cv2.imdecode(buf, cv2.IMREAD_COLOR)
        if img is None:
            self._pixmap = None
            self.update()
            return

        rgb = cv2.cvtColor(img, cv2.COLOR_BGR2RGB)
        h, w, ch = rgb.shape
        qimg = QImage(rgb.data, w, h, ch * w, QImage.Format.Format_RGB888)
        self._pixmap = QPixmap.fromImage(qimg.copy())

        # 只有第一次載入才自動 fit，之後保持使用者的 zoom/pan
        if not self._view_initialized:
            self._fit_to_widget()
            self._view_initialized = True
        self.update()

    def _fit_to_widget(self) -> None:
        if self._pixmap is None:
            return
        pw, ph = self._pixmap.width(), self._pixmap.height()
        ww, wh = self.width(), self.height()
        sx = ww / pw
        sy = wh / ph
        self._scale = min(sx, sy) * 0.95
        self._offset_x = (ww - pw * self._scale) / 2
        self._offset_y = (wh - ph * self._scale) / 2

    def _img_to_widget(self, ix: float, iy: float) -> QPointF:
        return QPointF(
            ix * self._scale + self._offset_x,
            iy * self._scale + self._offset_y,
        )

    def _widget_to_img(self, wx: float, wy: float) -> QPointF:
        return QPointF(
            (wx - self._offset_x) / self._scale,
            (wy - self._offset_y) / self._scale,
        )

    @property
    def current_annotation(self) -> FrameAnnotation | None:
        if not self._annotations:
            return None
        return self._annotations[self._current_idx]

    def _get_kp(self, name: str) -> KeypointData | None:
        ann = self.current_annotation
        if ann is None:
            return None
        return getattr(ann, name, None)

    def set_kp_position(
        self, frame_idx: int, kp_name: str, x: float | None, y: float | None
    ) -> None:
        """設定關鍵點位置（供 Undo/Redo 使用）。"""
        ann = self._annotations[frame_idx]
        kp = getattr(ann, kp_name)
        kp.x, kp.y = x, y
        kp.visible = x is not None and y is not None
        self._recompute_angles(ann)
        if frame_idx == self._current_idx:
            self.update()
            self.keypoint_moved.emit()

    def _recompute_angles(self, ann: FrameAnnotation) -> None:
        """重算 CVA/HTA/FHD (CM03 論文定義)。"""
        ann.cva = None
        ann.hta = None
        if (
            ann.ear.visible
            and ann.c7.visible
            and ann.ear.x is not None
            and ann.c7.x is not None
        ):
            ann.cva = compute_cva(ann.ear.x, ann.ear.y, ann.c7.x, ann.c7.y)  # type: ignore
        # HTA 只需 eye + ear (論文定義: eye-ear 與垂直線夾角)
        if (
            ann.eye.visible
            and ann.ear.visible
            and ann.eye.x is not None
            and ann.ear.x is not None
        ):
            ann.hta = compute_hta(
                ann.eye.x,
                ann.eye.y,  # type: ignore
                ann.ear.x,
                ann.ear.y,  # type: ignore
            )

    def goto_frame(self, idx: int) -> None:
        if 0 <= idx < len(self._annotations):
            self._current_idx = idx
            self._load_current_image()
            self.frame_changed.emit(idx)

    def next_frame(self) -> None:
        self.goto_frame(self._current_idx + 1)

    def prev_frame(self) -> None:
        self.goto_frame(self._current_idx - 1)

    # ── 繪圖 ──

    def paintEvent(self, event: object) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)

        # 背景
        painter.fillRect(self.rect(), QColor(30, 30, 30))

        if self._pixmap is None:
            painter.setPen(QColor(200, 200, 200))
            painter.drawText(self.rect(), Qt.AlignmentFlag.AlignCenter, "No image")
            painter.end()
            return

        # 繪製圖片
        target = QRect(
            int(self._offset_x),
            int(self._offset_y),
            int(self._pixmap.width() * self._scale),
            int(self._pixmap.height() * self._scale),
        )
        painter.drawPixmap(target, self._pixmap)

        ann = self.current_annotation
        if ann is None:
            painter.end()
            return

        # 繪製 ViTPose 唯讀參考點 (畫在主 keypoint 下層)
        if ann.extra_keypoints:
            # 唯讀骨架
            for ek1, ek2 in EXTRA_SKELETON:
                ekp1 = ann.extra_keypoints.get(ek1)
                ekp2 = ann.extra_keypoints.get(ek2)
                if (
                    ekp1
                    and ekp2
                    and ekp1.visible
                    and ekp2.visible
                    and ekp1.x is not None
                    and ekp2.x is not None
                ):
                    p1 = self._img_to_widget(ekp1.x, ekp1.y)  # type: ignore
                    p2 = self._img_to_widget(ekp2.x, ekp2.y)  # type: ignore
                    pen = QPen(QColor(180, 180, 180, 80), 1)
                    painter.setPen(pen)
                    painter.drawLine(p1, p2)

            # 唯讀關鍵點 (小圓 + 標籤)
            for ek_name, ekp in ann.extra_keypoints.items():
                if not ekp.visible or ekp.x is None:
                    continue
                pt = self._img_to_widget(ekp.x, ekp.y)  # type: ignore
                color = EXTRA_KP_COLORS.get(ek_name, QColor(180, 180, 180, 120))
                painter.setPen(Qt.PenStyle.NoPen)
                painter.setBrush(color)
                painter.drawEllipse(pt, 3, 3)
                painter.setPen(color)
                conf_str = f" ({ekp.conf:.2f})" if ekp.conf is not None else ""
                painter.drawText(
                    int(pt.x()) + 6,
                    int(pt.y()) - 3,
                    f"{ek_name}{conf_str}",
                )

        # 繪製骨架
        for kp1_name, kp2_name in SKELETON:
            kp1 = self._get_kp(kp1_name)
            kp2 = self._get_kp(kp2_name)
            if (
                kp1
                and kp2
                and kp1.visible
                and kp2.visible
                and kp1.x is not None
                and kp2.x is not None
            ):
                p1 = self._img_to_widget(kp1.x, kp1.y)  # type: ignore
                p2 = self._img_to_widget(kp2.x, kp2.y)  # type: ignore
                pen = QPen(QColor(255, 255, 0), 2)
                painter.setPen(pen)
                painter.drawLine(p1, p2)

        # 繪製關鍵點
        for name in KP_NAMES:
            kp = self._get_kp(name)
            if kp is None or not kp.visible or kp.x is None:
                continue
            pt = self._img_to_widget(kp.x, kp.y)  # type: ignore
            color = KP_COLORS[name]

            # 選中的 keypoint 用粗框
            if name == self._selected_kp:
                pen = QPen(QColor(255, 255, 255), 3)
                painter.setPen(pen)
                painter.setBrush(color)
                painter.drawEllipse(pt, KP_RADIUS + 2, KP_RADIUS + 2)
            else:
                painter.setPen(Qt.PenStyle.NoPen)
                painter.setBrush(color)
                painter.drawEllipse(pt, KP_RADIUS, KP_RADIUS)

            # 標籤
            painter.setPen(color)
            conf_str = f" ({kp.conf:.2f})" if kp.conf is not None else ""
            painter.drawText(
                int(pt.x()) + KP_RADIUS + 4,
                int(pt.y()) - 4,
                f"{name}{conf_str}",
            )

        painter.end()

    # ── 滑鼠事件 ──

    def mousePressEvent(self, event: object) -> None:
        btn = event.button()  # type: ignore
        pos = event.position()  # type: ignore

        # 右鍵或中鍵 → 平移
        if btn in (Qt.MouseButton.RightButton, Qt.MouseButton.MiddleButton):
            self._panning = True
            self._pan_start_x = pos.x()
            self._pan_start_y = pos.y()
            self._pan_offset_start_x = self._offset_x
            self._pan_offset_start_y = self._offset_y
            self.setCursor(Qt.CursorShape.ClosedHandCursor)
            return

        if btn != Qt.MouseButton.LeftButton:
            return
        ann = self.current_annotation
        if ann is None:
            return

        modifiers = event.modifiers()  # type: ignore

        # Ctrl + 點擊 keypoint → 取消該點（設為不可見）
        if modifiers & Qt.KeyboardModifier.ControlModifier:
            best_name = None
            best_dist = KP_GRAB_RADIUS
            for name in KP_NAMES:
                kp = self._get_kp(name)
                if kp is None or not kp.visible or kp.x is None:
                    continue
                pt = self._img_to_widget(kp.x, kp.y)  # type: ignore
                dist = math.sqrt((pos.x() - pt.x()) ** 2 + (pos.y() - pt.y()) ** 2)
                if dist < best_dist:
                    best_dist = dist
                    best_name = name
            if best_name:
                kp = self._get_kp(best_name)
                if kp:
                    old_x, old_y = kp.x, kp.y
                    cmd = MoveKeypointCommand(
                        self,
                        self._current_idx,
                        best_name,
                        old_x,
                        old_y,
                        None,
                        None,
                    )
                    self.undo_stack.push(cmd)
                    ann.status = "corrected"
                    self.keypoint_moved.emit()
            return

        # table 選中 KP（Tab / 點擊 table row）→ 點圖即移動該 KP
        if self._placing_kp is not None:
            img_pt = self._widget_to_img(pos.x(), pos.y())
            kp = self._get_kp(self._placing_kp)
            if kp:
                old_x, old_y = kp.x, kp.y
                cmd = MoveKeypointCommand(
                    self,
                    self._current_idx,
                    self._placing_kp,
                    old_x,
                    old_y,
                    img_pt.x(),
                    img_pt.y(),
                )
                self.undo_stack.push(cmd)
                ann.status = "corrected"
                self._selected_kp = self._placing_kp
            self._placing_kp = None
            self.setCursor(Qt.CursorShape.ArrowCursor)
            self.keypoint_moved.emit()
            return

        # 靠近已有 keypoint → 拖拉調整
        best_name = None
        best_dist = KP_GRAB_RADIUS
        for name in KP_NAMES:
            kp = self._get_kp(name)
            if kp is None or not kp.visible or kp.x is None:
                continue
            pt = self._img_to_widget(kp.x, kp.y)  # type: ignore
            dist = math.sqrt((pos.x() - pt.x()) ** 2 + (pos.y() - pt.y()) ** 2)
            if dist < best_dist:
                best_dist = dist
                best_name = name

        if best_name:
            self._dragging_kp = best_name
            self._selected_kp = best_name
            kp = self._get_kp(best_name)
            self._drag_start_x = kp.x if kp else None
            self._drag_start_y = kp.y if kp else None
            self.setCursor(Qt.CursorShape.ClosedHandCursor)
            self.update()
            return

        # 點在空白處 → 自動放置第一個缺失的 keypoint
        for name in KP_NAMES:
            kp = self._get_kp(name)
            if kp and (not kp.visible or kp.x is None):
                img_pt = self._widget_to_img(pos.x(), pos.y())
                old_x, old_y = kp.x, kp.y
                cmd = MoveKeypointCommand(
                    self,
                    self._current_idx,
                    name,
                    old_x,
                    old_y,
                    img_pt.x(),
                    img_pt.y(),
                )
                self.undo_stack.push(cmd)
                ann.status = "corrected"
                self._selected_kp = name
                self.keypoint_moved.emit()
                break

    def mouseMoveEvent(self, event: object) -> None:
        # 平移中
        if self._panning:
            pos = event.position()  # type: ignore
            self._offset_x = self._pan_offset_start_x + (pos.x() - self._pan_start_x)
            self._offset_y = self._pan_offset_start_y + (pos.y() - self._pan_start_y)
            self.update()
            return

        if self._dragging_kp is None:
            # 更新游標
            pos = event.position()  # type: ignore
            ann = self.current_annotation
            if ann:
                for name in KP_NAMES:
                    kp = self._get_kp(name)
                    if kp and kp.visible and kp.x is not None:
                        pt = self._img_to_widget(kp.x, kp.y)  # type: ignore
                        dist = math.sqrt(
                            (pos.x() - pt.x()) ** 2 + (pos.y() - pt.y()) ** 2
                        )
                        if dist < KP_GRAB_RADIUS:
                            self.setCursor(Qt.CursorShape.OpenHandCursor)
                            return
            self.setCursor(Qt.CursorShape.ArrowCursor)
            return

        # 拖拉中
        pos = event.position()  # type: ignore
        img_pt = self._widget_to_img(pos.x(), pos.y())
        kp = self._get_kp(self._dragging_kp)
        if kp:
            kp.x = img_pt.x()
            kp.y = img_pt.y()
            ann = self.current_annotation
            if ann:
                self._recompute_angles(ann)
            self.update()
            self.keypoint_moved.emit()

    def mouseReleaseEvent(self, event: object) -> None:
        if self._panning:
            self._panning = False
            self.setCursor(Qt.CursorShape.ArrowCursor)
            return

        if self._dragging_kp is None:
            return
        pos = event.position()  # type: ignore
        img_pt = self._widget_to_img(pos.x(), pos.y())

        # 建立 Undo command
        cmd = MoveKeypointCommand(
            self,
            self._current_idx,
            self._dragging_kp,
            self._drag_start_x,
            self._drag_start_y,
            img_pt.x(),
            img_pt.y(),
        )
        self.undo_stack.push(cmd)

        # 標記為已修正
        ann = self.current_annotation
        if ann and ann.status != "corrected":
            ann.status = "corrected"

        self._dragging_kp = None
        self.setCursor(Qt.CursorShape.ArrowCursor)

    def resizeEvent(self, event: object) -> None:
        if not self._view_initialized:
            self._fit_to_widget()

    def reset_view(self) -> None:
        """重置 zoom/pan 到 fit-to-widget。"""
        self._fit_to_widget()
        self.update()

    def wheelEvent(self, event: object) -> None:
        """滾輪縮放，以游標位置為中心。"""
        delta = event.angleDelta().y()  # type: ignore
        if delta == 0:
            return
        pos = event.position()  # type: ignore

        # 縮放前的圖片座標
        img_pt = self._widget_to_img(pos.x(), pos.y())

        # 縮放
        factor = 1.15 if delta > 0 else 1 / 1.15
        new_scale = self._scale * factor
        new_scale = max(0.1, min(new_scale, 20.0))
        self._scale = new_scale

        # 縮放後保持游標指向同一圖片座標
        self._offset_x = pos.x() - img_pt.x() * self._scale
        self._offset_y = pos.y() - img_pt.y() * self._scale
        self.update()

    def start_placing(self, kp_name: str) -> None:
        """進入放置模式，下一次點擊畫布會放置該 keypoint。"""
        self._placing_kp = kp_name
        self._selected_kp = kp_name
        self.setCursor(Qt.CursorShape.CrossCursor)
        self.update()

    def cancel_placing(self) -> None:
        self._placing_kp = None
        self.setCursor(Qt.CursorShape.ArrowCursor)

    def select_next_kp(self) -> None:
        idx = KP_NAMES.index(self._selected_kp)
        self._selected_kp = KP_NAMES[(idx + 1) % len(KP_NAMES)]
        self.update()

    def apply_batch_offset(
        self,
        frame_indices: list[int],
        offsets: dict[str, tuple[float, float]],
    ) -> int:
        """批次偏移指定幀的 keypoints。回傳實際修改的幀數。"""
        # 收集舊位置和舊狀態
        old_positions: dict[int, dict[str, tuple[float | None, float | None]]] = {}
        old_statuses: dict[int, str] = {}
        valid_indices: list[int] = []

        for idx in frame_indices:
            ann = self._annotations[idx]
            pos_map: dict[str, tuple[float | None, float | None]] = {}
            has_any = False
            for kp_name in offsets:
                kp: KeypointData = getattr(ann, kp_name)
                pos_map[kp_name] = (kp.x, kp.y)
                if kp.visible and kp.x is not None:
                    has_any = True
            if has_any:
                old_positions[idx] = pos_map
                old_statuses[idx] = ann.status
                valid_indices.append(idx)

        if not valid_indices:
            return 0

        cmd = BatchOffsetCommand(
            self, valid_indices, offsets, old_positions, old_statuses
        )
        self.undo_stack.push(cmd)
        return len(valid_indices)


# ── 主視窗 ──


class KeypointEditorWindow(QMainWindow):
    def __init__(self, session_dir: str):
        super().__init__()
        self._session_dir = session_dir
        self._annotations: list[FrameAnnotation] = []
        self._dirty = False

        self.setWindowTitle(f"Keypoint Editor - {os.path.basename(session_dir)}")
        self.resize(1100, 750)

        # 載入資料
        self._annotations, _ = load_session(session_dir)
        if not self._annotations:
            return

        # ── 基線狀態：從所有「自然」幀的平均 CVA/HTA 計算 ──
        self._baseline_cva: float | None = None
        self._baseline_hta: float | None = None
        self._update_baseline_from_annotations()

        # ── 全部用垂直佈局: 頂部資訊列 → 畫布 → 底部操作列 ──
        central = QWidget()
        root = QVBoxLayout(central)
        root.setContentsMargins(4, 4, 4, 4)
        root.setSpacing(2)

        # ── 頂部資訊列（唯讀，一行搞定）──
        info_bar = QHBoxLayout()
        info_bar.setSpacing(12)
        self.lbl_angles = QLabel("CVA: --  HTA: --")
        self.lbl_conf = QLabel("Eye:--  Ear:--  C7:--")
        self.lbl_frame = QLabel("1 / 1")
        self.lbl_status_tag = QLabel("[unchecked]")
        self.lbl_angles.setStyleSheet("font-weight: bold; font-size: 13px;")
        self.lbl_frame.setStyleSheet("font-weight: bold; font-size: 13px;")
        info_bar.addWidget(self.lbl_angles)
        info_bar.addWidget(self.lbl_conf)
        self.lbl_classification = QLabel("")
        self.lbl_classification.setStyleSheet("font-weight: bold; font-size: 13px;")
        self.lbl_baseline_info = QLabel("")
        self.lbl_baseline_info.setStyleSheet("color: #6699cc; font-size: 12px;")
        info_bar.addStretch()
        info_bar.addWidget(self.lbl_baseline_info)
        info_bar.addWidget(self.lbl_classification)
        info_bar.addWidget(self.lbl_status_tag)
        info_bar.addWidget(self.lbl_frame)
        root.addLayout(info_bar)

        # ── 畫布（佔滿空間）──
        self.canvas = ImageCanvas()
        self.canvas.set_data(session_dir, self._annotations)
        root.addWidget(self.canvas, 1)

        # ── 底部：左(slider+progress) | 右(按鈕+table) ──
        self.btn_prev = QPushButton("< Prev")
        self.slider = QSlider(Qt.Orientation.Horizontal)
        self.slider.setRange(0, max(0, len(self._annotations) - 1))
        self.btn_next = QPushButton("Next >")

        self.btn_confirm = QPushButton("Confirm (Space)")
        self.btn_confirm.setStyleSheet(
            "QPushButton { background-color: #2d7d46; color: white; "
            "font-weight: bold; padding: 6px 16px; }"
        )
        self.btn_save = QPushButton("Save (Ctrl+S)")
        self.btn_save.setStyleSheet("QPushButton { padding: 6px 12px; }")
        self.btn_undo = QPushButton("Undo")
        self.btn_redo = QPushButton("Redo")

        # 底部分左右兩塊：左=slider+progress，右=按鈕+table 垂直堆疊
        bottom_bar = QHBoxLayout()
        bottom_bar.setSpacing(8)

        # 左塊: slider + progress 垂直
        left_col = QVBoxLayout()
        left_col.setSpacing(2)
        nav_row = QHBoxLayout()
        nav_col = QVBoxLayout()
        nav_row.addWidget(self.slider, 1)

        nav_col.addWidget(self.btn_prev)
        nav_col.addWidget(self.btn_next)
        nav_row.addLayout(nav_col)
        # nav_row.addWidget(self.btn_prev)
        # nav_row.addWidget(self.slider, 1)
        # nav_row.addWidget(self.btn_next)

        left_col.addLayout(nav_row)
        self.progress = QProgressBar()
        self.progress.setMaximum(len(self._annotations))
        self.progress.setFixedHeight(18)
        self.progress.setTextVisible(True)
        left_col.addWidget(self.progress)

        # 未確認幀快速跳轉列
        self.unchecked_bar = QHBoxLayout()
        self.unchecked_bar.setSpacing(2)
        self.btn_prev_unchecked = QPushButton("<< Prev Unchecked")
        self.btn_next_unchecked = QPushButton("Next Unchecked >>")
        self.lbl_unchecked_count = QLabel("")
        self.lbl_unchecked_count.setStyleSheet("color: #c07000; font-size: 12px;")
        self.btn_prev_unchecked.setStyleSheet(
            "QPushButton { padding: 3px 8px; font-size: 11px; }"
        )
        self.btn_next_unchecked.setStyleSheet(
            "QPushButton { padding: 3px 8px; font-size: 11px; }"
        )
        self.btn_prev_unchecked.clicked.connect(self._goto_prev_unchecked)
        self.btn_next_unchecked.clicked.connect(self._goto_next_unchecked)
        self.unchecked_bar.addWidget(self.btn_prev_unchecked)
        self.unchecked_bar.addWidget(self.lbl_unchecked_count)
        self.unchecked_bar.addWidget(self.btn_next_unchecked)
        self.unchecked_bar.addStretch()
        lbl_shortcuts = QLabel(
            "Space=Confirm+Next  Tab=KP  1/2/3=Classify  0=Clear  Home=Reset  Ctrl+Shift+A=BatchOffset"
        )
        lbl_shortcuts.setStyleSheet("color: #888; font-size: 10px;")
        self.unchecked_bar.addWidget(lbl_shortcuts)
        left_col.addLayout(self.unchecked_bar)
        bottom_bar.addLayout(left_col, 1)

        # 右塊: 按鈕行 + table 垂直對齊
        right_col = QVBoxLayout()
        right_col.setSpacing(2)

        btn_row = QHBoxLayout()
        btn_row.setSpacing(4)
        btn_row.addWidget(self.btn_confirm)
        btn_row.addWidget(self.btn_save)
        btn_row.addWidget(self.btn_undo)
        btn_row.addWidget(self.btn_redo)
        self.btn_batch_offset = QPushButton("Batch Offset...")
        self.btn_batch_offset.setStyleSheet(
            "QPushButton { background-color: #555580; color: white; "
            "padding: 4px 10px; font-size: 11px; }"
        )
        btn_row.addWidget(self.btn_batch_offset)
        self.btn_reset_view = QPushButton("Reset View")
        self.btn_reset_view.setStyleSheet(
            "QPushButton { padding: 3px 8px; font-size: 11px; }"
        )
        btn_row.addWidget(self.btn_reset_view)
        right_col.addLayout(btn_row)

        # ── 分類按鈕列 ──
        cls_row = QHBoxLayout()
        cls_row.setSpacing(4)
        _cls_btn_css = (
            "QPushButton {{ background-color: {}; "
            "color: white; padding: 4px 10px; font-size: 11px; }}"
        )
        self.btn_cls_natural = QPushButton("1: Natural")
        self.btn_cls_natural.setStyleSheet(_cls_btn_css.format("#336699"))
        self.btn_cls_flexion = QPushButton("2: Flexion")
        self.btn_cls_flexion.setStyleSheet(_cls_btn_css.format("#996633"))
        self.btn_cls_extension = QPushButton("3: Extension")
        self.btn_cls_extension.setStyleSheet(_cls_btn_css.format("#669933"))
        self.btn_cls_clear = QPushButton("0: Clear")
        self.btn_cls_clear.setStyleSheet(
            "QPushButton { padding: 4px 10px; font-size: 11px; }"
        )
        self.btn_auto_classify = QPushButton("Auto")
        self.btn_auto_classify.setStyleSheet(_cls_btn_css.format("#555"))
        cls_row.addWidget(self.btn_cls_natural)
        cls_row.addWidget(self.btn_cls_flexion)
        cls_row.addWidget(self.btn_cls_extension)
        cls_row.addWidget(self.btn_cls_clear)
        cls_row.addWidget(self.btn_auto_classify)
        right_col.addLayout(cls_row)

        # Keypoint table — 緊貼按鈕下方
        self.kp_table = QTableWidget(3, 4)
        self.kp_table.setHorizontalHeaderLabels(["", "Name", "X, Y", "Conf"])
        self.kp_table.verticalHeader().setVisible(False)
        self.kp_table.setFixedHeight(150)
        self.kp_table.setFixedWidth(350)
        self.kp_table.setSelectionMode(QTableWidget.SelectionMode.SingleSelection)
        self.kp_table.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)

        header = self.kp_table.horizontalHeader()
        header.setSectionResizeMode(0, QHeaderView.ResizeMode.Fixed)
        header.setSectionResizeMode(1, QHeaderView.ResizeMode.Fixed)
        header.setSectionResizeMode(2, QHeaderView.ResizeMode.Stretch)
        header.setSectionResizeMode(3, QHeaderView.ResizeMode.Fixed)
        self.kp_table.setColumnWidth(0, 28)
        self.kp_table.setColumnWidth(1, 45)
        self.kp_table.setColumnWidth(3, 55)

        for row_idx, name in enumerate(KP_NAMES):
            cb_item = QTableWidgetItem()
            cb_item.setFlags(
                Qt.ItemFlag.ItemIsUserCheckable | Qt.ItemFlag.ItemIsEnabled
            )
            cb_item.setCheckState(Qt.CheckState.Checked)
            self.kp_table.setItem(row_idx, 0, cb_item)

            name_item = QTableWidgetItem(name)
            name_item.setForeground(KP_COLORS[name])
            self.kp_table.setItem(row_idx, 1, name_item)

            self.kp_table.setItem(row_idx, 2, QTableWidgetItem("--"))
            self.kp_table.setItem(row_idx, 3, QTableWidgetItem("--"))

        self.kp_table.itemChanged.connect(self._on_table_checkbox_changed)
        self.kp_table.cellClicked.connect(self._on_table_cell_clicked)
        right_col.addWidget(self.kp_table)

        bottom_bar.addLayout(right_col)
        root.addLayout(bottom_bar)

        self.setCentralWidget(central)

        # ── 連接信號 ──
        self.btn_prev.clicked.connect(self.canvas.prev_frame)
        self.btn_next.clicked.connect(self.canvas.next_frame)
        self.slider.valueChanged.connect(self.canvas.goto_frame)
        self.btn_confirm.clicked.connect(self._confirm_current)
        self.btn_save.clicked.connect(self._save)
        self.btn_undo.clicked.connect(self.canvas.undo_stack.undo)
        self.btn_redo.clicked.connect(self.canvas.undo_stack.redo)
        self.btn_reset_view.clicked.connect(self.canvas.reset_view)
        self.btn_batch_offset.clicked.connect(self._open_batch_offset_dialog)

        # ── 分類按鈕連接 ──
        self.btn_cls_natural.clicked.connect(
            lambda: self._set_classification("\u81ea\u7136")
        )
        self.btn_cls_flexion.clicked.connect(
            lambda: self._set_classification("\u524d\u50be")
        )
        self.btn_cls_extension.clicked.connect(
            lambda: self._set_classification("\u5f8c\u4ef0")
        )
        self.btn_cls_clear.clicked.connect(lambda: self._set_classification(""))
        self.btn_auto_classify.clicked.connect(self._auto_classify)

        self.canvas.frame_changed.connect(self._on_frame_changed)
        self.canvas.keypoint_moved.connect(self._on_kp_moved)

        # ── 快捷鍵 ──
        QShortcut(QKeySequence(Qt.Key.Key_Left), self, self.canvas.prev_frame)
        QShortcut(QKeySequence(Qt.Key.Key_Right), self, self.canvas.next_frame)
        QShortcut(QKeySequence(Qt.Key.Key_Space), self, self._confirm_current)
        QShortcut(QKeySequence("Ctrl+Z"), self, self.canvas.undo_stack.undo)
        QShortcut(QKeySequence("Ctrl+Y"), self, self.canvas.undo_stack.redo)
        QShortcut(QKeySequence("Ctrl+S"), self, self._save)
        QShortcut(QKeySequence(Qt.Key.Key_Tab), self, self._select_next_table_row)
        QShortcut(QKeySequence(Qt.Key.Key_Delete), self, self._delete_selected_kp)
        QShortcut(QKeySequence(Qt.Key.Key_Home), self, self.canvas.reset_view)
        QShortcut(QKeySequence("Ctrl+Shift+A"), self, self._open_batch_offset_dialog)
        QShortcut(
            QKeySequence(Qt.Key.Key_1),
            self,
            lambda: self._set_classification("\u81ea\u7136"),
        )
        QShortcut(
            QKeySequence(Qt.Key.Key_2),
            self,
            lambda: self._set_classification("\u524d\u50be"),
        )
        QShortcut(
            QKeySequence(Qt.Key.Key_3),
            self,
            lambda: self._set_classification("\u5f8c\u4ef0"),
        )
        QShortcut(
            QKeySequence(Qt.Key.Key_0), self, lambda: self._set_classification("")
        )

        # 初始顯示
        if self._baseline_cva is not None:
            self._recompute_all_deltas()
        self._on_frame_changed(0)

    def _update_info_bar(self) -> None:
        """更新頂部資訊列 + keypoint table。"""
        ann = self.canvas.current_annotation
        if ann is None:
            return

        def af(v: float | None) -> str:
            return f"{v:.1f}" if v is not None else "--"

        def cf(v: float | None) -> str:
            return f"{v:.2f}" if v is not None else "--"

        self.lbl_angles.setText(
            f"CVA: {af(ann.cva)}   HTA: {af(ann.hta)}   "
            f"dCVA: {af(ann.delta_cva)}   dHTA: {af(ann.delta_hta)}"
        )
        self.lbl_conf.setText(
            f"Eye:{cf(ann.eye.conf)}  Ear:{cf(ann.ear.conf)}  C7:{cf(ann.c7.conf)}"
        )

        status_colors = {
            "unchecked": "#888",
            "confirmed": "#2d7d46",
            "corrected": "#c07000",
            "batch-corrected": "#8855aa",
        }
        color = status_colors.get(ann.status, "#888")
        self.lbl_status_tag.setText(f"[{ann.status}]")
        self.lbl_status_tag.setStyleSheet(
            f"color: {color}; font-weight: bold; font-size: 13px;"
        )

        # 分類標籤
        cls = ann.classification
        if cls:
            cls_colors = {
                "\u81ea\u7136": "#6699cc",  # 自然
                "\u524d\u50be": "#cc6633",  # 前傾
                "\u5f8c\u4ef0": "#66cc33",  # 後仰
            }
            cls_color = cls_colors.get(cls, "#888")
            self.lbl_classification.setText(f"[{cls}]")
            self.lbl_classification.setStyleSheet(
                f"color: {cls_color}; font-weight: bold; font-size: 13px;"
            )
        else:
            self.lbl_classification.setText("")

        # 基線指示器（顯示自然幀數量 + 平均 CVA）
        n_natural = sum(
            1 for a in self._annotations if a.classification == "\u81ea\u7136"
        )
        if n_natural > 0 and self._baseline_cva is not None:
            self.lbl_baseline_info.setText(
                f"Baseline: {n_natural} frames, mean CVA={self._baseline_cva:.1f}"
            )
        elif n_natural > 0:
            self.lbl_baseline_info.setText(f"Baseline: {n_natural} frames")
        else:
            self.lbl_baseline_info.setText("Baseline: auto (1st frame)")

        # 更新 keypoint table
        self._update_kp_table()

    def _update_kp_table(self) -> None:
        """同步 keypoint table 和 annotation 資料。"""
        ann = self.canvas.current_annotation
        if ann is None:
            return

        self.kp_table.blockSignals(True)
        for row_idx, name in enumerate(KP_NAMES):
            kp: KeypointData = getattr(ann, name)

            # checkbox
            cb_item = self.kp_table.item(row_idx, 0)
            if cb_item:
                cb_item.setCheckState(
                    Qt.CheckState.Checked if kp.visible else Qt.CheckState.Unchecked
                )

            # x, y
            xy_item = self.kp_table.item(row_idx, 2)
            if xy_item:
                if kp.visible and kp.x is not None and kp.y is not None:
                    xy_item.setText(f"{kp.x:.0f}, {kp.y:.0f}")
                else:
                    xy_item.setText("-- , --")

            # conf
            conf_item = self.kp_table.item(row_idx, 3)
            if conf_item:
                if kp.conf is not None:
                    conf_item.setText(f"{kp.conf:.2f}")
                else:
                    conf_item.setText("--")

        self.kp_table.blockSignals(False)

    def _on_table_checkbox_changed(self, item: QTableWidgetItem) -> None:
        """table checkbox toggle → 更新 keypoint 可見性。"""
        if item.column() != 0:
            return
        row = item.row()
        if row >= len(KP_NAMES):
            return
        kp_name = KP_NAMES[row]
        visible = item.checkState() == Qt.CheckState.Checked
        self._on_visibility_changed(kp_name, visible)

    def _select_next_table_row(self) -> None:
        """Tab → keypoint table 下一行，進入重選模式（點圖即移動該 KP）。"""
        cur = self.kp_table.currentRow()
        next_row = (cur + 1) % len(KP_NAMES)
        self.kp_table.setCurrentCell(next_row, 1)
        kp_name = KP_NAMES[next_row]
        self.canvas.start_placing(kp_name)
        self.statusBar().showMessage(
            f"Click on image to reposition [{kp_name}]...", 5000
        )

    def _on_table_cell_clicked(self, row: int, col: int) -> None:
        """點擊 table row → 進入重選模式，點圖即移動該 KP。"""
        if row >= len(KP_NAMES):
            return
        kp_name = KP_NAMES[row]
        ann = self.canvas.current_annotation
        if ann is None:
            return
        self.canvas.start_placing(kp_name)
        self.statusBar().showMessage(
            f"Click on image to reposition [{kp_name}]...", 5000
        )

    def _on_frame_changed(self, idx: int) -> None:
        total = len(self._annotations)
        self.lbl_frame.setText(f"{idx + 1} / {total}")
        self.slider.blockSignals(True)
        self.slider.setValue(idx)
        self.slider.blockSignals(False)
        self._update_info_bar()
        self._update_progress()

    def _on_kp_moved(self) -> None:
        self._dirty = True
        # 如果修改的是「自然」幀，更新基線平均並重算所有 delta
        ann = self.canvas.current_annotation
        if ann and ann.classification == "\u81ea\u7136":
            self._update_baseline_from_annotations()
            self._recompute_all_deltas()
        self._update_info_bar()

    # ── 分類與基線管理 ──

    def _update_baseline_from_annotations(self) -> None:
        """從所有標記為「自然」的幀計算平均 CVA/HTA 作為基線。"""
        cva_vals = []
        hta_vals = []
        for ann in self._annotations:
            if ann.classification == "\u81ea\u7136":
                if ann.cva is not None:
                    cva_vals.append(ann.cva)
                if ann.hta is not None:
                    hta_vals.append(ann.hta)
        self._baseline_cva = (
            round(sum(cva_vals) / len(cva_vals), 2) if cva_vals else None
        )
        self._baseline_hta = (
            round(sum(hta_vals) / len(hta_vals), 2) if hta_vals else None
        )

    def _set_classification(self, cls: str) -> None:
        """設定當前幀的分類。1=自然, 2=前傾, 3=後仰, 0=清除。"""
        ann = self.canvas.current_annotation
        if ann is None:
            return

        if cls == "\u81ea\u7136":  # 自然
            if ann.cva is None:
                self.statusBar().showMessage(
                    "Cannot mark as natural: no valid CVA!", 3000
                )
                return

        ann.classification = cls
        # 如果自然幀有變動（新增/移除），更新基線
        self._update_baseline_from_annotations()
        self._recompute_all_deltas()

        n_natural = sum(
            1 for a in self._annotations if a.classification == "\u81ea\u7136"
        )
        if cls == "\u81ea\u7136":
            self.statusBar().showMessage(
                f"Marked natural ({n_natural} total, mean CVA={self._baseline_cva:.1f})"
                if self._baseline_cva
                else f"Marked natural ({n_natural} total)",
                3000,
            )
        elif cls == "":
            self.statusBar().showMessage("Classification cleared", 3000)
        else:
            self.statusBar().showMessage(f"Classified as [{cls}]", 3000)

        self._dirty = True
        self._update_info_bar()

    def _auto_classify(self) -> None:
        """根據 ΔCVA 自動分類未標記自然的幀。需先標記至少一幀自然。"""
        if self._baseline_cva is None:
            self.statusBar().showMessage(
                "Set at least one natural frame first! (press 1)", 5000
            )
            return

        classified = 0
        for ann in self._annotations:
            if ann.classification == "\u81ea\u7136":
                continue  # 不覆蓋已標記的自然幀
            if ann.delta_cva is None:
                ann.classification = ""
                continue
            # delta_cva = current_cva - baseline_cva
            # 負值 = CVA 變小 = 頭前傾; 正值 = CVA 變大 = 頭後仰
            if ann.delta_cva < -5.0:
                ann.classification = "\u524d\u50be"
                classified += 1
            elif ann.delta_cva > 5.0:
                ann.classification = "\u5f8c\u4ef0"
                classified += 1
            else:
                ann.classification = "\u81ea\u7136"
                classified += 1

        # 自動分類後重算基線（新自然幀可能被加入）
        self._update_baseline_from_annotations()
        self._recompute_all_deltas()
        self._dirty = True
        self._update_info_bar()
        self.statusBar().showMessage(
            f"Auto-classified {classified} frames (threshold: 5 deg)", 5000
        )

    def _compute_current_frame_offsets(self) -> dict[str, tuple[float, float]]:
        """從 undo stack 推算當前幀的 keypoint 位移量。"""
        offsets: dict[str, tuple[float, float]] = {}
        cur_idx = self.canvas._current_idx
        # 遍歷 undo stack，收集當前幀的所有 MoveKeypointCommand
        for i in range(self.canvas.undo_stack.count()):
            cmd = self.canvas.undo_stack.command(i)
            if not isinstance(cmd, MoveKeypointCommand):
                continue
            if cmd._frame_idx != cur_idx:
                continue
            if cmd._old_x is None or cmd._new_x is None:
                continue
            kp_name = cmd._kp_name
            # 累加同一 keypoint 的多次移動
            if kp_name in offsets:
                prev_dx, prev_dy = offsets[kp_name]
                offsets[kp_name] = (
                    prev_dx + (cmd._new_x - cmd._old_x),
                    prev_dy + (cmd._new_y - cmd._old_y),
                )
            else:
                offsets[kp_name] = (
                    cmd._new_x - cmd._old_x,
                    cmd._new_y - cmd._old_y,
                )
        # 四捨五入
        return {k: (round(dx, 1), round(dy, 1)) for k, (dx, dy) in offsets.items()}

    def _open_batch_offset_dialog(self) -> None:
        """開啟批次偏移對話框。"""
        if not self._annotations:
            return

        suggested = self._compute_current_frame_offsets()
        n_confirmed = sum(1 for a in self._annotations if a.status == "confirmed")

        dlg = BatchOffsetDialog(
            self,
            total_frames=len(self._annotations),
            current_idx=self.canvas._current_idx,
            suggested_offsets=suggested,
            n_confirmed=n_confirmed,
        )
        if dlg.exec() != QDialog.DialogCode.Accepted:
            return

        offsets = dlg.get_offsets()
        if not offsets:
            self.statusBar().showMessage("No offset specified.", 3000)
            return

        frame_range = dlg.get_frame_range()
        if frame_range is None:
            return
        from_idx, to_idx = frame_range

        # 建立目標幀列表
        indices = []
        for i in range(from_idx, to_idx + 1):
            ann = self._annotations[i]
            # 排除 confirmed 幀
            if dlg.skip_confirmed() and ann.status == "confirmed":
                continue
            # 排除當前幀（已手動修正過）
            if dlg.exclude_current() and i == self.canvas._current_idx:
                continue
            indices.append(i)

        if not indices:
            self.statusBar().showMessage("No frames to apply offset to.", 3000)
            return

        n_modified = self.canvas.apply_batch_offset(indices, offsets)
        self._dirty = True
        self._recompute_all_deltas()
        self._update_info_bar()
        self._update_progress()

        # 格式化偏移量資訊
        offset_str = ", ".join(
            f"{k}: ({dx:+.1f}, {dy:+.1f})" for k, (dx, dy) in offsets.items()
        )
        self.statusBar().showMessage(
            f"Batch offset applied to {n_modified} frames: {offset_str}", 8000
        )

    def _recompute_all_deltas(self) -> None:
        """根據基線重新計算所有幀的 ΔCVA / ΔHTA。"""
        if self._baseline_cva is not None or self._baseline_hta is not None:
            b_cva = self._baseline_cva
            b_hta = self._baseline_hta
        else:
            # 回退：使用第一個有效幀作為基線
            b_cva = b_hta = None
            for ann in self._annotations:
                if b_cva is None and ann.cva is not None:
                    b_cva = ann.cva
                if b_hta is None and ann.hta is not None:
                    b_hta = ann.hta
                if b_cva is not None and b_hta is not None:
                    break

        for ann in self._annotations:
            if ann.cva is not None and b_cva is not None:
                ann.delta_cva = round(ann.cva - b_cva, 2)
            else:
                ann.delta_cva = None
            if ann.hta is not None and b_hta is not None:
                ann.delta_hta = round(ann.hta - b_hta, 2)
            else:
                ann.delta_hta = None

    def _on_visibility_changed(self, kp_name: str, visible: bool) -> None:
        ann = self.canvas.current_annotation
        if ann:
            kp = getattr(ann, kp_name)
            kp.visible = visible
            if not visible:
                ann.status = "corrected"
            self._dirty = True
            self.canvas._recompute_angles(ann)
            self.canvas.update()
            self._update_info_bar()

    def _confirm_current(self) -> None:
        ann = self.canvas.current_annotation
        if ann:
            if ann.status == "unchecked":
                ann.status = "confirmed"
                self._dirty = True
            self._update_info_bar()
            self._update_progress()
            self.canvas.next_frame()

    def _delete_selected_kp(self) -> None:
        ann = self.canvas.current_annotation
        if ann:
            kp_name = self.canvas._selected_kp
            kp = getattr(ann, kp_name)
            if kp.visible and kp.x is not None:
                # Remove: push undo command (same as Ctrl+click)
                cmd = MoveKeypointCommand(
                    self.canvas,
                    self.canvas._current_idx,
                    kp_name,
                    kp.x,
                    kp.y,
                    None,
                    None,
                )
                self.canvas.undo_stack.push(cmd)
            else:
                # Already invisible, nothing to delete
                return
            ann.status = "corrected"
            self._dirty = True
            self._update_info_bar()
            self._update_kp_table()

    def _update_progress(self) -> None:
        checked = sum(
            1
            for a in self._annotations
            if a.status in ("confirmed", "corrected", "batch-corrected")
        )
        unchecked = len(self._annotations) - checked
        self.progress.setValue(checked)
        self.statusBar().showMessage(
            f"Progress: {checked}/{len(self._annotations)} "
            f"({checked / len(self._annotations) * 100:.1f}%)"
        )
        self.lbl_unchecked_count.setText(f"{unchecked} unchecked")

    def _goto_next_unchecked(self) -> None:
        """跳到當前幀之後的下一個 unchecked 幀。"""
        cur = self.canvas._current_idx
        for i in range(cur + 1, len(self._annotations)):
            if self._annotations[i].status == "unchecked":
                self.canvas.goto_frame(i)
                return
        # wrap: 從頭找
        for i in range(0, cur):
            if self._annotations[i].status == "unchecked":
                self.canvas.goto_frame(i)
                return

    def _goto_prev_unchecked(self) -> None:
        """跳到當前幀之前的上一個 unchecked 幀。"""
        cur = self.canvas._current_idx
        for i in range(cur - 1, -1, -1):
            if self._annotations[i].status == "unchecked":
                self.canvas.goto_frame(i)
                return
        # wrap: 從尾找
        for i in range(len(self._annotations) - 1, cur, -1):
            if self._annotations[i].status == "unchecked":
                self.canvas.goto_frame(i)
                return

    def _save(self) -> None:
        save_session(self._session_dir, self._annotations)
        self._dirty = False
        self.statusBar().showMessage("Saved!", 3000)

    def closeEvent(self, event: object) -> None:
        if self._dirty:
            from PySide6.QtWidgets import QMessageBox

            reply = QMessageBox.question(
                self,
                "Unsaved Changes",
                "Save before closing?",
                QMessageBox.StandardButton.Yes
                | QMessageBox.StandardButton.No
                | QMessageBox.StandardButton.Cancel,
            )
            if reply == QMessageBox.StandardButton.Yes:
                self._save()
            elif reply == QMessageBox.StandardButton.Cancel:
                event.ignore()  # type: ignore
                return
        event.accept()  # type: ignore


# ── Session Browser ──


def find_sessions(root: str) -> list[str]:
    """遞迴搜尋所有含 hybrid_report.csv 或 CVA_HTA_report.csv 的目錄。"""
    sessions = []
    for dirpath, dirnames, filenames in os.walk(root):
        if "hybrid_report.csv" in filenames or "CVA_HTA_report.csv" in filenames:
            sessions.append(dirpath)
    return sorted(sessions)


def _parse_session_info(session_dir: str, root: str) -> dict[str, str | int]:
    """從 session path 智能解析 source/subject/camera/position + 載入進度。

    支援不同深度的目錄結構：
    - 1 層: session_name → subject=session_name
    - 2 層: subject/position
    - 3 層: subject/camera/position
    - 4+ 層: source/.../subject/camera/position
    """
    rel = os.path.relpath(session_dir, root).replace(os.sep, "/")
    parts = [p for p in rel.split("/") if p]

    # 智能解析：從後往前 — position 是最後一層，camera 倒數第二，subject 倒數第三
    if len(parts) >= 3:
        # 3+ 層: 最後 3 層是 subject/camera/position，前面都是 source
        subject = parts[-3]
        camera = parts[-2]
        position = parts[-1]
        source = "/".join(parts[:-3]) if len(parts) > 3 else ""
    elif len(parts) == 2:
        subject = parts[0]
        camera = ""
        position = parts[1]
        source = ""
    elif len(parts) == 1:
        subject = parts[0]
        camera = ""
        position = ""
        source = ""
    else:
        subject = camera = position = source = ""

    anns, _ = load_session(session_dir)
    total = len(anns)
    checked = sum(1 for a in anns if a.status in ("confirmed", "corrected"))

    if total == 0:
        status = "--"
    elif checked == total:
        status = "done"
    elif checked > 0:
        status = "partial"
    else:
        status = "--"

    return {
        "path": session_dir,
        "rel": rel,
        "source": source,
        "subject": subject,
        "camera": camera,
        "position": position,
        "total": total,
        "checked": checked,
        "status": status,
    }


class SessionBrowserWindow(QMainWindow):
    """Session 總覽表，雙擊開啟 KeypointEditorWindow。"""

    COLUMNS = [
        "Source",
        "Subject",
        "Camera",
        "Position",
        "Frames",
        "Checked",
        "Progress",
        "Status",
    ]

    def __init__(self, sessions: list[str], root: str):
        super().__init__()
        self._root = root
        self._sessions = sessions
        self._session_infos: list[dict] = []
        self._editors: dict[str, KeypointEditorWindow] = {}

        root_name = os.path.basename(root.rstrip("/\\"))
        self.setWindowTitle(f"Session Browser — {root_name}")
        self.resize(800, 600)

        central = QWidget()
        layout = QVBoxLayout(central)
        layout.setContentsMargins(8, 8, 8, 8)
        layout.setSpacing(4)

        # ── 頂部：篩選列 ──
        filter_bar = QHBoxLayout()
        filter_bar.addWidget(QLabel("Filter:"))
        self.cmb_source = QComboBox()
        self.cmb_source.addItem("All Sources")
        self.cmb_subject = QComboBox()
        self.cmb_subject.addItem("All Subjects")
        self.cmb_camera = QComboBox()
        self.cmb_camera.addItem("All Cameras")
        self.cmb_status = QComboBox()
        self.cmb_status.addItems(["All Status", "--", "partial", "done"])
        filter_bar.addWidget(self.cmb_source)
        filter_bar.addWidget(self.cmb_subject)
        filter_bar.addWidget(self.cmb_camera)
        filter_bar.addWidget(self.cmb_status)
        filter_bar.addStretch()

        self.lbl_count = QLabel("")
        self.lbl_count.setStyleSheet("font-weight: bold;")
        filter_bar.addWidget(self.lbl_count)
        layout.addLayout(filter_bar)

        # ── Table ──
        self.table = QTableWidget(0, len(self.COLUMNS))
        self.table.setHorizontalHeaderLabels(self.COLUMNS)
        self.table.setSelectionBehavior(QTableWidget.SelectionBehavior.SelectRows)
        self.table.setSelectionMode(QTableWidget.SelectionMode.SingleSelection)
        self.table.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)
        self.table.setSortingEnabled(True)
        self.table.horizontalHeader().setSectionResizeMode(
            QHeaderView.ResizeMode.Stretch
        )
        self.table.horizontalHeader().setSectionResizeMode(
            0, QHeaderView.ResizeMode.ResizeToContents
        )
        self.table.doubleClicked.connect(self._on_double_click)
        layout.addWidget(self.table, 1)

        # ── 底部 ──
        bottom = QHBoxLayout()
        self.lbl_selected = QLabel("Select a session")
        bottom.addWidget(self.lbl_selected, 1)
        self.btn_open = QPushButton("Open Editor")
        self.btn_open.setStyleSheet(
            "QPushButton { background-color: #2d7d46; color: white; "
            "font-weight: bold; padding: 8px 20px; }"
        )
        self.btn_open.clicked.connect(self._open_selected)
        bottom.addWidget(self.btn_open)

        self.btn_export = QPushButton("Export Done")
        self.btn_export.setStyleSheet(
            "QPushButton { background-color: #1a6fb5; color: white; "
            "font-weight: bold; padding: 8px 20px; }"
        )
        self.btn_export.clicked.connect(self._export_done)
        bottom.addWidget(self.btn_export)
        layout.addLayout(bottom)

        self.setCentralWidget(central)

        # ── 載入資料 ──
        self._load_all_sessions()

        # ── 連接篩選 ──
        self.cmb_source.currentIndexChanged.connect(self._apply_filter)
        self.cmb_subject.currentIndexChanged.connect(self._apply_filter)
        self.cmb_camera.currentIndexChanged.connect(self._apply_filter)
        self.cmb_status.currentIndexChanged.connect(self._apply_filter)
        self.table.currentCellChanged.connect(self._on_selection_changed)

    def _load_all_sessions(self) -> None:
        """載入所有 session 資訊並填入 table。"""
        sources = set()
        subjects = set()
        cameras = set()
        self._session_infos = []

        for s in self._sessions:
            info = _parse_session_info(s, self._root)
            self._session_infos.append(info)
            if info["source"]:
                sources.add(info["source"])
            subjects.add(info["subject"])
            if info["camera"]:
                cameras.add(info["camera"])

        # 填入 filter combos
        for src in sorted(sources):
            self.cmb_source.addItem(src)
        for subj in sorted(subjects):
            self.cmb_subject.addItem(subj)
        for cam in sorted(cameras):
            self.cmb_camera.addItem(cam)

        self._apply_filter()

    def _apply_filter(self) -> None:
        """根據 filter 篩選顯示的 rows。"""
        src_filter = self.cmb_source.currentText()
        subj_filter = self.cmb_subject.currentText()
        cam_filter = self.cmb_camera.currentText()
        status_filter = self.cmb_status.currentText()

        self.table.setSortingEnabled(False)
        self.table.setRowCount(0)

        visible_count = 0
        for info in self._session_infos:
            if src_filter != "All Sources" and info["source"] != src_filter:
                continue
            if subj_filter != "All Subjects" and info["subject"] != subj_filter:
                continue
            if cam_filter != "All Cameras" and info["camera"] != cam_filter:
                continue
            if status_filter != "All Status" and info["status"] != status_filter:
                continue

            row = self.table.rowCount()
            self.table.insertRow(row)

            col = 0
            self.table.setItem(row, col, QTableWidgetItem(str(info["source"])))
            col += 1
            self.table.setItem(row, col, QTableWidgetItem(str(info["subject"])))
            col += 1
            self.table.setItem(row, col, QTableWidgetItem(str(info["camera"])))
            col += 1
            self.table.setItem(row, col, QTableWidgetItem(str(info["position"])))
            col += 1

            frames_item = QTableWidgetItem()
            frames_item.setData(Qt.ItemDataRole.DisplayRole, int(info["total"]))
            self.table.setItem(row, col, frames_item)
            col += 1

            checked_item = QTableWidgetItem(f"{info['checked']}/{info['total']}")
            self.table.setItem(row, col, checked_item)
            col += 1

            total = int(info["total"])
            checked = int(info["checked"])
            pct = f"{checked / total * 100:.0f}%" if total > 0 else "0%"
            pct_item = QTableWidgetItem()
            pct_item.setData(
                Qt.ItemDataRole.DisplayRole,
                int(checked / total * 100) if total > 0 else 0,
            )
            pct_item.setText(pct)
            self.table.setItem(row, col, pct_item)
            col += 1

            status_item = QTableWidgetItem(str(info["status"]))
            if info["status"] == "done":
                status_item.setForeground(QColor(0, 180, 0))
            elif info["status"] == "partial":
                status_item.setForeground(QColor(200, 150, 0))
            self.table.setItem(row, col, status_item)

            visible_count += 1

        self.table.setSortingEnabled(True)
        self.lbl_count.setText(f"{visible_count} sessions")

    def _get_info_for_row(self, row: int) -> dict | None:
        """從 table row 找到對應的 session info。"""
        src = self.table.item(row, 0)
        subj = self.table.item(row, 1)
        cam = self.table.item(row, 2)
        pos = self.table.item(row, 3)
        if not subj:
            return None
        for info in self._session_infos:
            if (
                info["source"] == (src.text() if src else "")
                and info["subject"] == subj.text()
                and info["camera"] == (cam.text() if cam else "")
                and info["position"] == (pos.text() if pos else "")
            ):
                return info
        return None

    def _on_selection_changed(
        self, row: int, col: int, prev_row: int, prev_col: int
    ) -> None:
        info = self._get_info_for_row(row)
        if info:
            self.lbl_selected.setText(
                f"Selected: {info['rel']} ({info['total']} frames)"
            )

    def _on_double_click(self, index: object) -> None:
        self._open_selected()

    def _open_selected(self) -> None:
        row = self.table.currentRow()
        if row < 0:
            return
        info = self._get_info_for_row(row)
        if info is None:
            return

        session_path = str(info["path"])

        # 已開啟的 editor 就 raise 到前面
        if session_path in self._editors:
            editor = self._editors[session_path]
            if editor.isVisible():
                editor.raise_()
                editor.activateWindow()
                return

        editor = KeypointEditorWindow(session_path)
        editor.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose)
        editor.destroyed.connect(
            lambda _=None, p=session_path: self._on_editor_closed(p)
        )
        editor.show()
        self._editors[session_path] = editor

    def _on_editor_closed(self, session_path: str) -> None:
        """editor 關閉後刷新該行的進度。"""
        self._editors.pop(session_path, None)

        # 重新載入 session 進度
        new_info = _parse_session_info(session_path, self._root)

        # 更新 _session_infos
        for i, si in enumerate(self._session_infos):
            if si["path"] == session_path:
                self._session_infos[i] = new_info
                break

        # 在 table 中找到對應的 row 並更新
        for row in range(self.table.rowCount()):
            info = self._get_info_for_row(row)
            if info and info["path"] == session_path:
                checked = int(new_info["checked"])
                total = int(new_info["total"])
                pct = int(checked / total * 100) if total > 0 else 0

                self.table.item(row, 5).setText(f"{checked}/{total}")
                pct_item = self.table.item(row, 6)
                pct_item.setData(Qt.ItemDataRole.DisplayRole, pct)
                pct_item.setText(f"{pct}%")

                status_item = self.table.item(row, 7)
                status_item.setText(str(new_info["status"]))
                if new_info["status"] == "done":
                    status_item.setForeground(QColor(0, 180, 0))
                elif new_info["status"] == "partial":
                    status_item.setForeground(QColor(200, 150, 0))
                else:
                    status_item.setForeground(QColor(150, 150, 150))
                break

    def _export_done(self) -> None:
        """匯出所有 confirmed/corrected 幀為 YOLO Pose 資料集。"""
        import json
        import random
        import shutil
        from datetime import datetime

        import yaml
        from PySide6.QtWidgets import QMessageBox

        from PySide6.QtWidgets import QFileDialog

        BBOX_PADDING = 80
        BASE_DIR = os.path.dirname(os.path.abspath(__file__))
        # 預設目錄名帶來源名稱
        source_name = os.path.basename(self._root.rstrip("/\\"))
        default_dir = os.path.join(BASE_DIR, "dataset", f"aiaa_corrected_{source_name}")
        output_dir = QFileDialog.getExistingDirectory(
            self, "Select export directory", default_dir
        )
        if not output_dir:
            return

        # 收集所有已確認的幀
        all_samples: list[tuple[str, str, str, FrameAnnotation]] = []
        # (session_dir, unique_name, img_path, ann)

        for info in self._session_infos:
            session_dir = str(info["path"])
            anns, _ = load_session(session_dir)
            for ann in anns:
                if ann.status not in ("confirmed", "corrected"):
                    continue
                # 至少 2 個可見 keypoint
                kps = [ann.eye, ann.ear, ann.c7]
                n_vis = sum(1 for k in kps if k.visible and k.x is not None)
                if n_vis < 2:
                    continue

                # 圖片路徑（原始優先）
                base = os.path.splitext(ann.image_name)[0]
                img_path = os.path.join(session_dir, f"{base}.jpg")
                if not os.path.exists(img_path):
                    img_path = os.path.join(session_dir, f"{base}_points.jpg")
                if not os.path.exists(img_path):
                    continue

                # unique name: subject_camera_position_secXXX
                uid = f"{info['subject']}_{info['camera']}_{info['position']}_{base}"
                all_samples.append((session_dir, uid, img_path, ann))

        if not all_samples:
            QMessageBox.warning(
                self, "Export", "No confirmed/corrected frames to export."
            )
            return

        # 隨機 80/20 split
        random.seed(42)
        random.shuffle(all_samples)
        n_val = max(1, int(len(all_samples) * 0.2))
        val = all_samples[:n_val]
        train = all_samples[n_val:]

        # 建目錄
        for split in ["train", "val"]:
            os.makedirs(os.path.join(output_dir, "images", split), exist_ok=True)
            os.makedirs(os.path.join(output_dir, "labels", split), exist_ok=True)

        skipped = 0
        for split_name, samples in [("train", train), ("val", val)]:
            for session_dir, uid, img_path, ann in samples:
                # 讀圖片取尺寸
                buf = np.fromfile(img_path, dtype=np.uint8)
                img = cv2.imdecode(buf, cv2.IMREAD_COLOR)
                if img is None:
                    skipped += 1
                    continue
                img_h, img_w = img.shape[:2]

                # 建 YOLO label
                kps = [
                    (ann.eye.x, ann.eye.y, ann.eye.visible),
                    (ann.ear.x, ann.ear.y, ann.ear.visible),
                    (ann.c7.x, ann.c7.y, ann.c7.visible),
                ]

                # bbox
                xs = [x for x, y, v in kps if v and x is not None]
                ys = [y for x, y, v in kps if v and y is not None]
                if not xs or not ys:
                    skipped += 1
                    continue
                x_min = max(0, min(xs) - BBOX_PADDING)
                x_max = min(img_w, max(xs) + BBOX_PADDING)
                y_min = max(0, min(ys) - BBOX_PADDING)
                y_max = min(img_h, max(ys) + BBOX_PADDING)

                cx = (x_min + x_max) / 2 / img_w
                cy = (y_min + y_max) / 2 / img_h
                bw = (x_max - x_min) / img_w
                bh = (y_max - y_min) / img_h

                parts = ["0", f"{cx:.6f}", f"{cy:.6f}", f"{bw:.6f}", f"{bh:.6f}"]
                for kx, ky, vis in kps:
                    if vis and kx is not None and ky is not None:
                        parts.extend([f"{kx / img_w:.6f}", f"{ky / img_h:.6f}", "2"])
                    else:
                        parts.extend(["0", "0", "0"])

                label_line = " ".join(parts)

                # 寫圖片
                dst_img = os.path.join(output_dir, "images", split_name, f"{uid}.jpg")
                cv2.imencode(".jpg", img)[1].tofile(dst_img)

                # 寫 label
                dst_label = os.path.join(output_dir, "labels", split_name, f"{uid}.txt")
                with open(dst_label, "w") as f:
                    f.write(label_line + "\n")

        # data.yaml
        data_yaml = {
            "path": output_dir.replace("\\", "/"),
            "train": "images/train",
            "val": "images/val",
            "kpt_shape": [3, 3],
            "flip_idx": [0, 1, 2],
            "names": {0: "neck"},
        }
        yaml_path = os.path.join(output_dir, "data.yaml")
        with open(yaml_path, "w", encoding="utf-8") as f:
            yaml.dump(data_yaml, f, default_flow_style=False, allow_unicode=True)

        # manifest.json — 匯出歷程記錄
        # 統計每個 session 的 confirmed/corrected 數量
        per_session: list[dict] = []
        for info in self._session_infos:
            anns_tmp, _ = load_session(str(info["path"]))
            confirmed = sum(1 for a in anns_tmp if a.status == "confirmed")
            corrected = sum(1 for a in anns_tmp if a.status == "corrected")
            if confirmed + corrected > 0:
                per_session.append(
                    {
                        "subject": str(info["subject"]),
                        "camera": str(info["camera"]),
                        "position": str(info["position"]),
                        "total_frames": int(info["total"]),
                        "confirmed": confirmed,
                        "corrected": corrected,
                        "exported": confirmed + corrected,
                    }
                )

        subjects = sorted(set(s["subject"] for s in per_session))
        all_sources = sorted(
            set(str(info["source"]) for info in self._session_infos if info["source"])
        )
        manifest = {
            "created": datetime.now().isoformat(),
            "source": self._root.replace("\\", "/"),
            "source_name": source_name,
            "sources": all_sources if all_sources else [source_name],
            "output_dir": output_dir.replace("\\", "/"),
            "total_exported": len(train) + len(val),
            "train_samples": len(train),
            "val_samples": len(val),
            "skipped": skipped,
            "subjects": subjects,
            "sessions": per_session,
            "data_yaml": yaml_path.replace("\\", "/"),
            "train_command": (
                f"uv run train_yolo_pose.py --data {yaml_path.replace(chr(92), '/')}"
            ),
        }
        manifest_path = os.path.join(output_dir, "manifest.json")
        with open(manifest_path, "w", encoding="utf-8") as f:
            json.dump(manifest, f, ensure_ascii=False, indent=2)

        msg = (
            f"Exported to:\n{output_dir}\n\n"
            f"Train: {len(train)} images\n"
            f"Val: {len(val)} images\n"
            f"Skipped: {skipped}\n"
            f"Subjects: {', '.join(subjects)}\n\n"
            f"Train with:\n"
            f"uv run train_yolo_pose.py"
            f" --data dataset/aiaa_corrected_{source_name}/data.yaml"
        )
        QMessageBox.information(self, "Export Done", msg)


def main() -> None:
    parser = argparse.ArgumentParser(description="Keypoint Editor for AIAA")
    parser.add_argument(
        "path",
        nargs="?",
        default=None,
        help="Session directory or root for --recursive (omit to use file dialog)",
    )
    parser.add_argument(
        "--recursive",
        action="store_true",
        help="Scan subdirectories for all sessions",
    )
    args = parser.parse_args()

    app = QApplication(sys.argv)
    app.setStyle("Fusion")

    # 無參數 → QFileDialog 選目錄
    if args.path is None:
        from PySide6.QtWidgets import QFileDialog

        path = QFileDialog.getExistingDirectory(
            None, "Select inference_results directory"
        )
        if not path:
            return
        args.path = path
        args.recursive = True

    if args.recursive:
        sessions = find_sessions(args.path)
        if not sessions:
            print(f"No sessions found in {args.path}")
            return
        win = SessionBrowserWindow(sessions, args.path)
        win.show()
    else:
        has_csv = os.path.exists(
            os.path.join(args.path, "hybrid_report.csv")
        ) or os.path.exists(os.path.join(args.path, "CVA_HTA_report.csv"))
        if not has_csv:
            print(f"No hybrid_report.csv or CVA_HTA_report.csv in {args.path}")
            return
        win = KeypointEditorWindow(args.path)
        win.show()

    sys.exit(app.exec())


if __name__ == "__main__":
    main()
