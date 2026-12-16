//! Pointer live trail on macOS: a click-through transparent borderless `NSWindow`
//! updated on the main thread via GCD (`DispatchQueue::main()`).

use super::super::TrailLayer;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBitmapImageRep, NSColor, NSImage, NSImageView, NSScreen, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::cell::RefCell;

const TRAIL_WINDOW_LEVEL: isize = 26;

thread_local! {
    static TRAIL_WIN: RefCell<Option<(Retained<NSWindow>, Retained<NSImageView>)>> = const { RefCell::new(None) };
}

fn ensure_window(mtm: MainThreadMarker) -> (Retained<NSWindow>, Retained<NSImageView>) {
    TRAIL_WIN.with(|cell| {
        if let Some(existing) = cell.borrow().as_ref() {
            return existing.clone();
        }
        let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1.0, 1.0));
        let win = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        win.setLevel(TRAIL_WINDOW_LEVEL);
        win.setOpaque(false);
        win.setHasShadow(false);
        win.setHidesOnDeactivate(false);
        win.setIgnoresMouseEvents(true);
        win.setBackgroundColor(Some(&NSColor::clearColor()));
        win.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        let iv = NSImageView::initWithFrame(NSImageView::alloc(mtm), rect);
        win.setContentView(Some(&iv));
        *cell.borrow_mut() = Some((win.clone(), iv.clone()));
        (win, iv)
    })
}

fn bgra_to_ns_image(w: u32, h: u32, bgra: &[u8]) -> Option<Retained<NSImage>> {
    let (wi, hi) = (w as isize, h as isize);
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            wi,
            hi,
            8,
            4,
            true,
            false,
            objc2_app_kit::NSCalibratedRGBColorSpace,
            wi * 4,
            32,
        )
    }?;
    let dst = rep.bitmapData();
    if dst.is_null() {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts_mut(dst, (w * h * 4) as usize) };
    for (s, d) in bgra.chunks_exact(4).zip(slice.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
    let img = NSImage::initWithSize(NSImage::alloc(), CGSize::new(w as f64, h as f64));
    img.addRepresentation(&rep);
    Some(img)
}

pub fn show(layer: TrailLayer) {
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if layer.w == 0 || layer.h == 0 || layer.bgra.len() != (layer.w * layer.h * 4) as usize {
            return;
        }
        let Some(img) = bgra_to_ns_image(layer.w, layer.h, &layer.bgra) else {
            return;
        };
        let (win, iv) = ensure_window(mtm);
        let primary_h = NSScreen::screens(mtm)
            .firstObject()
            .map(|s| s.frame().size.height)
            .unwrap_or(1080.0);
        // Convert top-left CG coords to bottom-left AppKit coords.
        let x = layer.left as f64;
        let y = primary_h - (layer.top as f64 + layer.h as f64);
        let frame = CGRect::new(
            CGPoint::new(x, y),
            CGSize::new(layer.w as f64, layer.h as f64),
        );
        win.setFrame_display(frame, false);
        iv.setFrame(CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(layer.w as f64, layer.h as f64),
        ));
        iv.setImage(Some(&img));
        win.orderFrontRegardless();
    });
}

pub fn hide() {
    DispatchQueue::main().exec_async(|| {
        TRAIL_WIN.with(|cell| {
            if let Some((win, _)) = cell.borrow().as_ref() {
                win.orderOut(None);
            }
        });
    });
}
