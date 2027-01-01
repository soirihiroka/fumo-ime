//! Responsive sticker geometry shared by library management and the IME panel.
use crate::FrameLayout;
use ime_layout::Bounds;

pub(crate) struct MediaGrid {
    pub area: Bounds,
    pub card_width: f32,
    pub card_height: f32,
    pub gap: f32,
    pub footer: f32,
}

pub(crate) fn media_grid(
    frame: FrameLayout,
    density: f32,
    library: bool,
    message: bool,
) -> MediaGrid {
    let d = density.max(0.1);
    let padding = if library { 16.0 } else { 8.0 } * d;
    let gap = if library { 12.0 } else { 8.0 } * d;
    let width = (frame.width - 2.0 * padding).max(1.0).min(1040.0 * d);
    let target = if library { 112.0 } else { 96.0 } * d;
    let columns = ((width + gap) / (target + gap)).floor().max(1.0) as usize;
    // Round down once so floating-point sums never wrap the final column.
    let card_width = ((width - gap * (columns - 1) as f32) / columns as f32)
        .floor()
        .max(1.0);
    let footer = if library { 48.0 * d } else { 0.0 };
    let top = frame.grid_top
        + if library { 36.0 * d } else { 0.0 }
        + if message { 48.0 * d } else { 0.0 }
        + gap;
    MediaGrid {
        area: Bounds {
            left: (frame.width - width) / 2.0,
            top,
            right: (frame.width + width) / 2.0,
            bottom: (frame.grid_top + frame.grid_height - gap).max(top),
        },
        card_width,
        card_height: card_width + footer,
        gap,
        footer,
    }
}

pub(crate) fn fit_media_image(area: Bounds, width: u32, height: u32, inset: f32) -> Bounds {
    let available_width = (area.right - area.left - 2.0 * inset).max(1.0);
    let available_height = (area.bottom - area.top - 2.0 * inset).max(1.0);
    let scale =
        (available_width / width.max(1) as f32).min(available_height / height.max(1) as f32);
    let w = width.max(1) as f32 * scale;
    let h = height.max(1) as f32 * scale;
    let x = (area.left + area.right - w) / 2.0;
    let y = (area.top + area.bottom - h) / 2.0;
    Bounds {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::flow_layout;

    #[test]
    fn sticker_grids_fit_phone_tablet_and_landscape_without_stretching() {
        for library in [false, true] {
            for (width, density) in [(320.0, 1.0), (411.0, 2.75), (800.0, 2.0), (1280.0, 1.5)] {
                let frame = FrameLayout {
                    width: width * density,
                    grid_top: 72.0 * density,
                    grid_height: 600.0 * density,
                    ..Default::default()
                };
                let grid = media_grid(frame, density, library, false);
                assert_eq!(grid.footer, if library { 48.0 * density } else { 0.0 });
                assert!(grid.card_width / density <= 200.0);
                let cells = flow_layout(
                    grid.area,
                    &[(grid.card_width, grid.card_height); 24],
                    true,
                    grid.gap,
                    0.0,
                );
                for (index, cell) in cells.iter().enumerate() {
                    assert!(
                        cell.left >= grid.area.left - 0.01 && cell.right <= grid.area.right + 0.01
                    );
                    assert!((cell.bottom - cell.top - grid.card_height).abs() < 0.01);
                    for other in &cells[..index] {
                        assert!(
                            cell.left >= other.right - 0.01
                                || cell.right <= other.left + 0.01
                                || cell.top >= other.bottom - 0.01
                                || cell.bottom <= other.top + 0.01
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn sticker_previews_keep_full_aspect_ratio_and_clear_management_controls() {
        let area = Bounds {
            left: 10.0,
            top: 20.0,
            right: 150.0,
            bottom: 160.0,
        };
        for (width, height) in [(16, 512), (512, 16), (256, 256), (1, 1)] {
            let fit = fit_media_image(area, width, height, 8.0);
            assert!(fit.left >= area.left + 7.99 && fit.right <= area.right - 7.99);
            assert!(fit.top >= area.top + 7.99 && fit.bottom <= area.bottom - 7.99);
            let ratio = (fit.right - fit.left) / (fit.bottom - fit.top);
            assert!((ratio - width as f32 / height as f32).abs() < 0.001);
        }
    }
}
