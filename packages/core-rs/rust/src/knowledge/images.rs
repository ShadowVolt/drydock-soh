// SPDX-License-Identifier: MIT
//! Where the game limits palette images. The trace is in "Image size limits". The size Drydock
//! writes up to and why (IMAGE_WRITE_LIMIT_PX) is in format/header.rs, and the memory the game charges for a PNG in
//! checks/memory.rs.

use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One place in the game that limits palette images.
#[derive(Clone)]
pub struct ImageLimit {
    pub where_: &'static str,
    pub limit: &'static str,
    pub source: &'static str,
}

/// Every place the game limits palette images, with its official source citation.
pub const IMAGE_LIMITS: &[ImageLimit] = &[
    ImageLimit {
        where_: "AuDesignTex::IsValid",
        limit: "width and height <= MaxImageDimension() = 2048 (256 before 1c4a45c; a library slot: id <= LibraryTextureCount() = 129)",
        source: "OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:46-59; OpenShoresMain@1c4a45c src/lib/graphics/augleffects.cpp:709-714",
    },
    ImageLimit {
        where_: "AuDesignTex::RepairPalette (AuDesign::RepairTexturePalette)",
        limit: "with no message, scales an image over 2048 px to fit 2048x2048, keeping the aspect ratio (smooth scaling: a 32-bit image, or 64-bit for a 16-bit RGB(A) one; grey images too become 32-bit, measured in the client), and makes an invalid library id the slot default",
        source: "OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:61-79, 419-425",
    },
    ImageLimit {
        where_: "Load from file into the designer (client AuApp::DesignerLoadedFromFile; server AuAtomInterface::DesignerLoadedFromFile, DaDesigner::LoadedFromFile)",
        limit: "repairs the palette, as above; the client then sends an empty design if the compressed size is over the limit",
        source: "OpenShoresMain@1c4a45c src/lib/client/core/auapp.cpp:5373-5397; OpenShoresMain@1c4a45c src/lib/atom/core/auatominterface.cpp:455-457; OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:1866",
    },
    ImageLimit {
        where_: "Finalize (AuScDesign::FinalizeDesign, FinalizeAssembly)",
        limit: "repairs the palette, as above, before the design report measures the design",
        source: "OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:2803-2806, 2814-2819",
    },
    ImageLimit {
        where_: "Palette edit (client AuApp::DesignerSetTexturePalette; server AuAtomInterface::DesignerSetTexturePalette)",
        limit: "repairs the palette, as above, then applies it",
        source: "OpenShoresMain@1c4a45c src/lib/client/core/auapp.cpp:6662-6668; OpenShoresMain@1c4a45c src/lib/atom/core/auatominterface.cpp:1190-1196",
    },
    ImageLimit {
        where_: "When the palette edit runs",
        limit: "only when the Texture Palette dialog is closed with OK after a change, and when a 3DS import brings a texture",
        source: "OpenShoresMain@1c4a45c src/lib/designer/commands/spacecraft/appearance/ddsctexturepalette.cpp:55-58; OpenShoresMain@1c4a45c src/lib/designer/commands/spacecraft/import-export/ddscimport3ds.cpp:76",
    },
    ImageLimit {
        where_: "Designer's image import (palette dialog)",
        limit: "warns, then scales the image to fit 2048x2048, keeping the aspect ratio",
        source: "OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/auscpalettedlg.cpp:346-357",
    },
    ImageLimit {
        where_: "Projection dialogs (project, cylindrical, spherical, unwrap)",
        limit: "none on the palette: they scale a library texture to fit 2048 for the sample preview only",
        source: "OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/ausctextureprojectdlg.cpp:301-305",
    },
    ImageLimit {
        where_: "Design report and Finalize (OkToManufacture): memory size",
        limit: "120,000,000 bytes (28,000,000 before the new blueprint format), counting each image's QImage sizeInBytes after the repair (RGBA: 4 bytes per pixel); over it blocks Finalize",
        source: "OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:350-353, 386-409",
    },
    ImageLimit {
        where_: "Design report and Finalize (OkToManufacture): compressed size",
        limit: "14,000,000 bytes of the compressed blueprint, images included; over it blocks Finalize; the server stores nothing above it",
        source: "OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:338-341, 411-432",
    },
    ImageLimit {
        where_: "GL upload (AuGLTexture::CreateFromRGB)",
        limit: "none: uploads at the image size as 4-byte RGBA whatever the PNG depth, no power-of-two rescale, no max-size query; builds mipmaps",
        source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:1744-1751; OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:3857-3927",
    },
];
