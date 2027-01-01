//! Shared native dialog geometry: painting, drag selection and accessibility
//! consume the same Taffy results, including clipping and scroll limits.
use ime_layout::Bounds;

pub fn selected(config: &crate::SurfaceConfiguration) -> Option<usize> {
    config.languages.iter().position(|choice|matches!(&choice.action,ime_layout::LayoutAction::SelectLanguage{id} if *id==config.active_language_id))
}

#[cfg_attr(
    not(target_os = "android"),
    expect(
        dead_code,
        reason = "paint bounds are consumed by the Android renderer"
    )
)]
pub struct LanguageDialog {
    pub bounds: Bounds,
    pub header: Bounds,
    pub body: Bounds,
    pub footer: Bounds,
    pub rows: Vec<Bounds>,
    pub scroll_limit: f32,
    pub quick_acceptance: Option<Bounds>,
}
impl LanguageDialog {
    pub fn quick(frame: crate::FrameLayout, density: f32, count: usize) -> Self {
        let d = density.max(0.1);
        let columns = count.clamp(1, 3);
        let width = (frame.width - 16. * d).max(1.);
        let rows = count.div_ceil(columns);
        let bottom = frame.grid_top + frame.grid_height - frame.row_height - 8. * d;
        let top = (bottom - (rows as f32 * 72. + 16.) * d).max(frame.toolbar_top + 8. * d);
        let bounds = Bounds {
            left: 8. * d,
            right: frame.width - 8. * d,
            top,
            bottom,
        };
        let cell_width = (width - 16. * d - (columns - 1) as f32 * 4. * d) / columns as f32;
        let choices = crate::flow_layout(
            bounds,
            &vec![(cell_width, 68. * d); count],
            true,
            4. * d,
            8. * d,
        );
        let scroll_limit = choices
            .last()
            .map_or(0., |row| (row.bottom + 8. * d - bottom).max(0.));
        let empty = Bounds {
            left: bounds.left,
            right: bounds.right,
            top,
            bottom: top,
        };
        Self {
            bounds,
            header: empty,
            body: bounds,
            footer: empty,
            rows: choices,
            scroll_limit,
            quick_acceptance: Some(Bounds {
                left: bounds.left - 24. * d,
                right: bounds.right + 24. * d,
                top: bounds.top - 48. * d,
                bottom: frame.grid_top + frame.grid_height + 24. * d,
            }),
        }
    }
    pub fn new(width: f32, height: f32, density: f32, bottom: f32, count: usize) -> Self {
        let d = density.max(0.1);
        let width_dialog = (width - 48. * d).min(560. * d).max(1.);
        let available = (height - bottom - 48. * d).max(1.);
        let height_dialog = ((128. + 72. * count as f32) * d).min(available);
        let left = (width - width_dialog) / 2.;
        let top = ((height - bottom - height_dialog) / 2.).max(0.);
        let bounds = Bounds {
            left,
            top,
            right: left + width_dialog,
            bottom: top + height_dialog,
        };
        let sections = crate::flow_layout(
            bounds,
            &[
                (width_dialog, 56. * d),
                (width_dialog, (height_dialog - 112. * d).max(1.)),
                (width_dialog, 56. * d),
            ],
            true,
            0.,
            0.,
        );
        let header = sections[0];
        let body = sections[1];
        let footer = sections[2];
        let rows = crate::flow_layout(
            body,
            &vec![(width_dialog - 16. * d, 72. * d); count],
            true,
            0.,
            8. * d,
        );
        let scroll_limit = rows
            .last()
            .map_or(0., |row| (row.bottom + 8. * d - body.bottom).max(0.));
        Self {
            bounds,
            header,
            body,
            footer,
            rows,
            scroll_limit,
            quick_acceptance: None,
        }
    }
    pub fn hit(&self, x: f32, y: f32, scroll: f32) -> Option<usize> {
        if let Some(area) = self.quick_acceptance {
            if !area.contains(x, y) {
                return None;
            }
            return self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| {
                    row.bottom - scroll > self.body.top && row.top - scroll < self.body.bottom
                })
                .min_by(|(_, a), (_, b)| {
                    let distance = |r: &Bounds| {
                        (x - (r.left + r.right) / 2.).powi(2)
                            + (y + scroll - (r.top + r.bottom) / 2.).powi(2)
                    };
                    distance(a).total_cmp(&distance(b))
                })
                .map(|(index, _)| index);
        }
        if !self.body.contains(x, y) {
            return None;
        }
        self.rows.iter().position(|row| row.contains(x, y + scroll))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broad_vertical_rows_share_visible_hit_geometry() {
        let dialog = LanguageDialog::new(1080., 2083., 2.75, 149., 5);
        assert!(dialog.bounds.bottom - dialog.bounds.top > 1200.);
        assert!(dialog.bounds.right - dialog.bounds.left > 850.);
        assert!(
            dialog
                .rows
                .windows(2)
                .all(|rows| rows[0].bottom <= rows[1].top)
        );
        for (index, row) in dialog.rows.iter().enumerate() {
            assert_eq!(
                dialog.hit((row.left + row.right) / 2., (row.top + row.bottom) / 2., 0.),
                Some(index)
            );
        }
        assert_eq!(dialog.hit(540., dialog.footer.top + 10., 0.), None);
        assert_eq!(dialog.hit(0., dialog.body.top + 10., 0.), None);
    }
    #[test]
    fn long_language_lists_scroll_and_clip_hit_targets() {
        let dialog = LanguageDialog::new(411., 760., 1., 54., 40);
        assert!(dialog.scroll_limit > 2000.);
        assert_eq!(
            dialog.hit(205., dialog.body.top + 10., dialog.scroll_limit),
            Some(32)
        );
        assert_eq!(
            dialog.hit(205., dialog.body.bottom + 1., dialog.scroll_limit),
            None
        );
    }
}
