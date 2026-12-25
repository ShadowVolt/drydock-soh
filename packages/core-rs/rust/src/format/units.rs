// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Units and the game's size bound, shared by every layer (format, geometry, checks).

// source: OpenShoresMain@063e763 src/lib/util/audef.h:896
pub const FEET_PER_METER: f64 = 3.28083989501312;

/// AuScDesign::HullSizeLimit (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2310-2317): 800 m in feet, the
/// box radius every part and hull must stay within. Finalize refuses a design whose model or hull extents reach past it
/// on any axis ("Model is out of bounds …", "Hull is out of bounds …", OpenShoresMain@063e763
/// src/lib/data/designs/auscreport.cpp:619-703), and the silhouette painter is sized for it ("Largest ship dimension is
/// 1600m", OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp:204).
pub const HULL_SIZE_LIMIT_FT: f64 = (1600.0 * FEET_PER_METER) / 2.0;
