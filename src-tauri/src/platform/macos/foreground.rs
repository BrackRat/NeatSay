//! Frontmost application identity and app icon extraction on macOS.

use crate::style_select::AppIdentity;
use objc2::AnyThread;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSGraphicsContext, NSWorkspace};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSDictionary, NSString};

/// Returns the frontmost application (unless it is NeatSay itself) and its bundle/executable path.
pub fn foreground_app() -> Option<(AppIdentity, String)> {
    let workspace = NSWorkspace::sharedWorkspace();
    let app = workspace.frontmostApplication()?;
    let pid = app.processIdentifier();
    if pid <= 0 || pid as u32 == std::process::id() {
        return None;
    }

    let bundle_id = app
        .bundleIdentifier()
        .map(|s| s.to_string().trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let localized = app
        .localizedName()
        .map(|s| s.to_string().trim().to_string())
        .filter(|s| !s.is_empty());
    let path = app
        .bundleURL()
        .or_else(|| app.executableURL())
        .and_then(|u| u.path())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())?;

    let exe = bundle_id.unwrap_or_else(|| {
        std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "unknown".to_string())
    });
    let display_name = localized.unwrap_or_else(|| {
        exe.rsplit('.')
            .next()
            .unwrap_or(&exe)
            .to_string()
    });

    Some((AppIdentity { exe, display_name }, path))
}

/// Extracts a 32x32 PNG icon for the `.app` bundle or file at `path`.
pub fn app_icon_png(path: &str) -> Option<Vec<u8>> {
    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    const SIZE: isize = 32;
    let workspace = NSWorkspace::sharedWorkspace();
    let ns_path = NSString::from_str(path);
    let icon = workspace.iconForFile(&ns_path);

    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            SIZE,
            SIZE,
            8,
            4,
            true,
            false,
            objc2_app_kit::NSCalibratedRGBColorSpace,
            SIZE * 4,
            32,
        )
    }?;
    rep.setSize(CGSize::new(SIZE as f64, SIZE as f64));

    let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&ctx));
    let dest = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIZE as f64, SIZE as f64));
    let zero = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
    icon.drawInRect_fromRect_operation_fraction(
        dest,
        zero,
        objc2_app_kit::NSCompositingOperation::SourceOver,
        1.0,
    );
    ctx.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();

    let props = NSDictionary::new();
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }?;
    let bytes = data.to_vec();
    (!bytes.is_empty()).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_finder_icon_as_png() {
        let finder = "/System/Library/CoreServices/Finder.app";
        if std::path::Path::new(finder).exists() {
            let png = app_icon_png(finder).expect("Finder icon PNG");
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }
}
