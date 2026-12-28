//! The map under a flight: the world, the camera and what is written on it.

use super::*;

/// Detailed Natural Earth-style coastline polygons `(lon_deg, lat_deg)` for all continents and major islands.
pub(super) const WORLD_COASTLINES: &[&[(f32, f32)]] = &[
    // North America & Central America
    &[
        (-168.0, 65.6),
        (-162.5, 66.8),
        (-166.2, 68.3),
        (-156.5, 71.3),
        (-141.0, 69.8),
        (-133.0, 69.4),
        (-123.5, 69.8),
        (-106.0, 68.8),
        (-94.5, 68.5),
        (-82.0, 66.5),
        (-89.5, 63.0),
        (-94.0, 58.8),
        (-87.0, 56.8),
        (-79.5, 51.5),
        (-77.5, 56.0),
        (-78.0, 62.5),
        (-65.0, 60.0),
        (-55.6, 52.0),
        (-60.0, 47.0),
        (-67.0, 45.0),
        (-70.0, 41.8),
        (-74.0, 40.5),
        (-75.8, 36.8),
        (-81.2, 31.0),
        (-80.2, 25.4),
        (-82.4, 27.8),
        (-84.2, 30.0),
        (-89.2, 29.2),
        (-94.5, 29.5),
        (-97.2, 26.0),
        (-96.2, 19.2),
        (-90.5, 21.3),
        (-87.0, 21.4),
        (-88.2, 16.0),
        (-83.4, 14.5),
        (-83.0, 9.8),
        (-77.5, 8.6),
        (-79.5, 8.9),
        (-85.6, 10.6),
        (-92.2, 14.6),
        (-100.0, 16.8),
        (-105.5, 20.6),
        (-107.2, 24.0),
        (-112.5, 29.5),
        (-114.2, 31.2),
        (-110.0, 23.0),
        (-112.5, 26.0),
        (-117.1, 32.5),
        (-122.5, 37.8),
        (-124.4, 42.8),
        (-124.7, 48.4),
        (-128.5, 52.0),
        (-133.0, 55.5),
        (-138.0, 59.2),
        (-148.0, 60.2),
        (-154.0, 58.0),
        (-162.5, 55.0),
        (-158.0, 59.0),
        (-165.0, 60.8),
        (-161.5, 63.5),
    ],
    // Greenland
    &[
        (-52.0, 60.0),
        (-43.0, 60.1),
        (-37.0, 65.6),
        (-22.0, 70.2),
        (-19.0, 76.5),
        (-12.5, 81.4),
        (-30.0, 83.4),
        (-52.0, 82.5),
        (-68.0, 79.0),
        (-72.0, 76.5),
        (-56.0, 72.5),
        (-53.5, 67.5),
    ],
    // Baffin & Ellesmere Arctic islands
    &[
        (-79.0, 73.5),
        (-62.0, 66.5),
        (-65.0, 62.5),
        (-76.0, 64.5),
        (-82.0, 70.0),
    ],
    &[(-86.0, 82.0), (-63.0, 82.5), (-75.0, 76.5), (-90.0, 77.0)],
    // Cuba & Hispaniola
    &[
        (-84.9, 21.9),
        (-79.5, 23.1),
        (-74.2, 20.2),
        (-77.7, 19.9),
        (-82.5, 22.3),
    ],
    &[(-74.4, 18.4), (-71.5, 19.8), (-68.4, 18.6), (-71.4, 17.6)],
    // Iceland
    &[
        (-24.2, 65.5),
        (-18.0, 66.2),
        (-13.6, 65.2),
        (-16.0, 63.8),
        (-22.5, 63.9),
    ],
    // South America
    &[
        (-77.5, 8.6),
        (-75.5, 10.8),
        (-71.5, 12.1),
        (-68.0, 10.6),
        (-61.8, 10.6),
        (-55.0, 5.8),
        (-49.5, 1.2),
        (-44.0, -2.5),
        (-35.0, -5.8),
        (-34.8, -8.2),
        (-38.5, -13.0),
        (-41.0, -22.0),
        (-48.5, -26.5),
        (-53.5, -33.8),
        (-57.5, -35.2),
        (-62.0, -40.5),
        (-65.2, -43.5),
        (-67.5, -47.0),
        (-68.5, -52.5),
        (-66.0, -55.0),
        (-71.0, -55.5),
        (-74.8, -52.5),
        (-74.0, -45.5),
        (-73.2, -41.5),
        (-71.6, -33.0),
        (-70.6, -23.5),
        (-71.5, -17.0),
        (-77.2, -12.0),
        (-81.2, -5.0),
        (-79.9, -2.2),
        (-78.0, 3.0),
    ],
    // Continental Europe (Iberia -> France -> North Sea -> Scandinavia -> Black Sea -> Italy boot -> Alps)
    &[
        (-9.3, 38.7),
        (-9.2, 43.0),
        (-2.0, 43.4),
        (-4.6, 48.3),
        (2.0, 51.0),
        (5.5, 53.3),
        (8.6, 54.0),
        (8.1, 57.1),
        (10.6, 57.7),
        (12.6, 55.6),
        (11.5, 57.8),
        (5.2, 60.4),
        (7.5, 63.5),
        (15.0, 68.5),
        (25.8, 71.1),
        (31.0, 70.1),
        (41.0, 67.5),
        (43.5, 66.0),
        (35.5, 64.5),
        (27.5, 60.5),
        (21.5, 60.4),
        (24.5, 65.5),
        (17.5, 61.5),
        (18.2, 59.3),
        (16.5, 56.2),
        (13.0, 55.4),
        (19.0, 54.4),
        (24.0, 57.5),
        (27.5, 59.5),
        (40.0, 66.0),
        (60.0, 69.5),
        (60.0, 52.0),
        (46.0, 46.5),
        (39.0, 47.2),
        (35.5, 44.5),
        (30.5, 46.2),
        (28.0, 42.0),
        (29.0, 41.0),
        (26.0, 40.5),
        (24.0, 38.0),
        (22.5, 36.5),
        (20.5, 39.0),
        (19.3, 42.0),
        (15.5, 44.5),
        (13.8, 45.6),
        (12.5, 44.2),
        (16.5, 41.2),
        (18.4, 40.1),
        (15.8, 38.0),
        (13.6, 40.8),
        (10.5, 43.8),
        (7.6, 43.8),
        (3.2, 42.5),
        (0.2, 38.8),
        (-5.4, 36.0),
        (-8.9, 37.0),
    ],
    // Great Britain & Ireland
    &[
        (-5.6, 50.1),
        (-3.0, 51.4),
        (-5.2, 52.0),
        (-3.2, 53.4),
        (-5.0, 55.0),
        (-6.1, 56.8),
        (-5.0, 58.6),
        (-2.0, 57.7),
        (-1.4, 55.0),
        (0.3, 53.0),
        (1.7, 52.5),
        (1.4, 51.1),
        (-1.2, 50.7),
    ],
    &[
        (-10.2, 51.6),
        (-9.8, 54.3),
        (-6.1, 55.2),
        (-6.0, 53.3),
        (-6.3, 52.2),
        (-8.5, 51.8),
    ],
    // Sicily & Sardinia
    &[(12.4, 37.9), (15.6, 38.2), (15.1, 36.7), (13.0, 37.4)],
    &[(8.3, 41.2), (9.7, 41.1), (9.6, 39.2), (8.4, 39.1)],
    // Africa
    &[
        (-5.8, 35.8),
        (3.0, 36.8),
        (11.0, 37.2),
        (11.5, 33.2),
        (20.0, 31.2),
        (32.5, 31.3),
        (34.5, 27.8),
        (38.5, 20.0),
        (43.4, 12.6),
        (51.3, 11.9),
        (49.0, 6.0),
        (41.5, -1.5),
        (40.5, -10.5),
        (35.0, -19.8),
        (35.5, -24.0),
        (31.0, -29.8),
        (25.6, -34.0),
        (18.4, -34.4),
        (15.0, -26.0),
        (12.0, -16.0),
        (13.2, -8.8),
        (9.4, 0.4),
        (8.5, 4.5),
        (3.4, 6.4),
        (-4.0, 5.2),
        (-7.8, 4.4),
        (-13.3, 8.5),
        (-17.5, 14.7),
        (-16.0, 21.0),
        (-13.2, 27.2),
        (-9.6, 30.4),
    ],
    // Madagascar
    &[
        (49.3, -12.0),
        (50.4, -15.5),
        (47.5, -24.8),
        (44.0, -25.2),
        (43.3, -21.0),
        (46.3, -15.6),
    ],
    // Eurasia / Asia mainland
    &[
        (26.2, 40.0),
        (36.0, 41.8),
        (41.5, 41.6),
        (40.5, 46.5),
        (50.0, 44.5),
        (53.5, 38.0),
        (60.0, 52.0),
        (60.0, 69.5),
        (72.0, 72.5),
        (84.0, 73.5),
        (104.0, 77.6),
        (126.0, 73.5),
        (142.0, 72.5),
        (162.0, 69.8),
        (179.0, 66.5),
        (170.0, 60.0),
        (162.0, 56.0),
        (156.8, 51.0),
        (155.0, 60.0),
        (141.0, 59.2),
        (141.5, 53.0),
        (135.5, 44.0),
        (129.0, 40.5),
        (129.2, 35.1),
        (126.2, 34.8),
        (126.6, 37.8),
        (122.0, 39.5),
        (118.0, 38.8),
        (122.5, 37.3),
        (120.5, 34.0),
        (122.0, 31.0),
        (120.0, 26.0),
        (114.2, 22.3),
        (108.5, 21.4),
        (109.2, 13.0),
        (105.0, 8.6),
        (100.5, 13.5),
        (103.8, 1.3),
        (99.8, 6.4),
        (98.4, 10.0),
        (96.5, 16.5),
        (92.2, 21.0),
        (88.0, 22.0),
        (80.3, 13.1),
        (77.5, 8.1),
        (72.8, 19.0),
        (69.0, 22.5),
        (67.0, 24.8),
        (57.0, 25.4),
        (50.0, 29.8),
        (56.4, 26.2),
        (59.8, 22.5),
        (54.0, 17.0),
        (45.0, 12.8),
        (43.3, 12.7),
        (39.0, 21.5),
        (34.6, 28.0),
        (35.5, 33.8),
        (36.0, 36.8),
        (27.1, 38.4),
    ],
    // Sri Lanka & Taiwan
    &[(79.8, 9.6), (81.8, 7.6), (80.6, 6.0), (79.7, 7.2)],
    &[(121.5, 25.1), (121.9, 24.0), (120.8, 21.9), (120.1, 23.4)],
    // Japan: Hokkaido, Honshu, Kyushu
    &[
        (141.6, 45.4),
        (145.6, 43.3),
        (143.2, 42.0),
        (140.2, 41.5),
        (140.0, 43.8),
    ],
    &[
        (141.4, 41.3),
        (140.8, 35.8),
        (138.8, 34.6),
        (135.2, 34.5),
        (131.0, 34.0),
        (133.5, 35.6),
        (137.0, 37.4),
        (140.0, 40.5),
    ],
    &[(130.0, 33.8), (131.8, 33.2), (131.0, 31.1), (129.6, 32.8)],
    // Philippines: Luzon & Mindanao
    &[
        (120.6, 18.5),
        (122.4, 16.5),
        (123.9, 13.0),
        (120.2, 14.0),
        (119.8, 16.3),
    ],
    &[
        (125.5, 9.8),
        (126.5, 7.2),
        (124.2, 5.6),
        (122.0, 6.9),
        (123.5, 8.6),
    ],
    // Indonesia & New Guinea: Sumatra, Java, Borneo, Sulawesi, New Guinea
    &[
        (95.3, 5.5),
        (99.6, 2.5),
        (104.5, -1.5),
        (105.8, -5.8),
        (102.2, -4.0),
        (97.2, 1.5),
    ],
    &[(105.3, -6.1), (114.4, -7.8), (114.2, -8.7), (106.0, -7.2)],
    &[
        (117.2, 6.9),
        (118.9, 4.5),
        (117.5, -1.5),
        (115.6, -3.8),
        (110.2, -3.0),
        (109.0, 1.8),
        (113.5, 3.3),
    ],
    &[
        (125.0, 1.6),
        (123.0, -4.5),
        (119.4, -5.5),
        (119.0, -1.0),
        (121.2, 1.2),
    ],
    &[
        (131.0, -1.5),
        (137.5, -2.0),
        (145.8, -5.5),
        (150.6, -10.5),
        (143.0, -9.0),
        (138.0, -8.2),
        (133.5, -4.2),
    ],
    // Australia & Tasmania
    &[
        (129.0, -14.8),
        (136.5, -12.2),
        (136.0, -15.5),
        (141.0, -17.4),
        (142.5, -10.7),
        (145.6, -15.5),
        (150.5, -22.5),
        (153.6, -28.2),
        (150.0, -37.5),
        (144.8, -38.4),
        (138.5, -35.6),
        (135.5, -34.8),
        (129.0, -31.8),
        (121.9, -33.9),
        (115.1, -34.3),
        (115.8, -31.9),
        (113.6, -25.0),
        (119.5, -20.0),
        (122.2, -17.9),
    ],
    &[
        (144.7, -40.8),
        (148.3, -41.0),
        (147.2, -43.5),
        (145.2, -42.5),
    ],
    // New Zealand: North & South Islands
    &[
        (172.7, -34.4),
        (178.5, -37.7),
        (177.9, -39.0),
        (175.3, -41.5),
        (173.8, -39.1),
        (174.4, -36.5),
    ],
    &[
        (172.8, -40.5),
        (174.3, -41.6),
        (171.2, -44.4),
        (168.4, -46.6),
        (166.5, -46.1),
        (169.5, -43.0),
    ],
];

pub(super) const REAL_WORLD_LAND_PNG: &[u8] =
    include_bytes!("../../../assets/knowledge/world-land.png");

pub(crate) fn rasterize_world_atlas(pal: FlightPalette) -> egui::ColorImage {
    let w = ATLAS_W;
    let h = ATLAS_H;
    let mut mask = vec![0u8; w * h];

    // Decode the embedded 2048x1024 Natural Earth 1:110m landmass mask for crisp real-world geography
    let decoded_ok = if let Ok(img) = image::load_from_memory(REAL_WORLD_LAND_PNG) {
        let rgba = img.to_rgba8();
        let (sw, sh) = rgba.dimensions();
        if sw > 0 && sh > 0 {
            let raw = rgba.as_raw();
            for y in 0..h {
                let sy = ((y as u64 * sh as u64) / h as u64).min(sh as u64 - 1) as usize;
                let row_off = y * w;
                let srow_off = sy * sw as usize;
                for x in 0..w {
                    let sx = ((x as u64 * sw as u64) / w as u64).min(sw as u64 - 1) as usize;
                    let alpha = raw[(srow_off + sx) * 4 + 3];
                    mask[row_off + x] = u8::from(alpha > 96);
                }
            }
            true
        } else {
            false
        }
    } else {
        false
    };

    if !decoded_ok {
        let mut xs = Vec::with_capacity(64);
        for y in 0..h {
            let lat = 90.0_f32 - (y as f32 + 0.5_f32) * (180.0_f32 / h as f32);
            xs.clear();
            for poly in WORLD_COASTLINES {
                let n = poly.len();
                if n < 3 {
                    continue;
                }
                for i in 0..n {
                    let (lon0, lat0) = poly[i];
                    let (lon1, lat1) = poly[(i + 1) % n];
                    if (lat0 <= lat && lat1 > lat) || (lat1 <= lat && lat0 > lat) {
                        let t = (lat - lat0) / (lat1 - lat0);
                        let lon = lon0 + t * (lon1 - lon0);
                        xs.push(
                            ((lon + 180.0_f32) / 360.0_f32 * w as f32).clamp(0.0_f32, w as f32),
                        );
                    }
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            let row_off = y * w;
            for pair in xs.as_chunks::<2>().0 {
                let x0 = (pair[0].floor() as isize).clamp(0, w as isize) as usize;
                let x1 = (pair[1].ceil() as isize).clamp(0, w as isize) as usize;
                for x in x0..x1 {
                    mask[row_off + x] ^= 1;
                }
            }
        }
    }

    // Sleek Dotted World Map: pure dark/black sea + subtle dark continent base + crisp circular dots.
    let sea_col = crate::ui::theme::DEEPEST_NIGHT;
    let land_base_col = Color32::from_rgb(16, 19, 25);
    let dot_bright = Color32::from_rgb(220, 225, 235);
    let dot_coast = Color32::from_rgb(138, 146, 160);
    let _ = pal;

    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let c = if mask[y * w + x] != 0 {
                land_base_col
            } else {
                sea_col
            };
            let o = (y * w + x) * 4;
            rgba[o] = c.r();
            rgba[o + 1] = c.g();
            rgba[o + 2] = c.b();
            rgba[o + 3] = 255;
        }
    }

    const CELL: usize = 5;
    let radius = 1.55_f32;
    for cy in (CELL / 2..h).step_by(CELL) {
        for cx in (CELL / 2..w).step_by(CELL) {
            let idx = cy * w + cx;
            if mask[idx] == 0 {
                continue;
            }
            let rx0 = cx.saturating_sub(4);
            let rx1 = (cx + 4).min(w - 1);
            let ry0 = cy.saturating_sub(4);
            let ry1 = (cy + 4).min(h - 1);
            let interior = mask[cy * w + rx0] != 0
                && mask[cy * w + rx1] != 0
                && mask[ry0 * w + cx] != 0
                && mask[ry1 * w + cx] != 0;
            let dot_col = if interior { dot_bright } else { dot_coast };

            let y_start = cy.saturating_sub(2);
            let y_end = (cy + 2).min(h - 1);
            let x_start = cx.saturating_sub(2);
            let x_end = (cx + 2).min(w - 1);
            for py in y_start..=y_end {
                let dy = py as f32 - cy as f32;
                for px in x_start..=x_end {
                    let dx = px as f32 - cx as f32;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let cov = (radius + 0.55_f32 - dist).clamp(0.0_f32, 1.0_f32);
                    if cov > 0.0_f32 {
                        let base = if mask[py * w + px] != 0 {
                            land_base_col
                        } else {
                            sea_col
                        };
                        let c = base.lerp_to_gamma(dot_col, cov);
                        let o = (py * w + px) * 4;
                        rgba[o] = c.r();
                        rgba[o + 1] = c.g();
                        rgba[o + 2] = c.b();
                    }
                }
            }
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

pub(super) fn world_atlas_texture(
    ctx: &egui::Context,
    theme: FlightTheme,
    pal: FlightPalette,
) -> egui::TextureHandle {
    let key = egui::Id::unique(("flight_world_atlas_tex_v1", theme as u8));
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return tex;
    }
    let img = rasterize_world_atlas(pal);
    let tex = ctx.load_texture(
        format!("flight_atlas_{:?}", theme),
        img,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

/// Drop cached 2 MiB world atlas textures whenever Focus Flight is closed.
pub fn clear_atlas_cache_if_closed(ctx: &egui::Context, open: bool) {
    if open {
        return;
    }
    ctx.data_mut(|d| {
        for theme in FlightTheme::ALL {
            let key = egui::Id::unique(("flight_world_atlas_tex_v1", theme as u8));
            d.remove::<egui::TextureHandle>(key);
        }
    });
}

pub(super) fn longitude_delta(a: f32, b: f32) -> f32 {
    (a - b + 180.0).rem_euclid(360.0) - 180.0
}

pub(super) struct MapCamera {
    pub(super) center_lat: f32,
    pub(super) center_lon: f32,
    pub(super) lon_span: f32,
    pub(super) lat_span: f32,
}

impl MapCamera {
    pub(super) fn new(lat: f32, lon: f32, lon_span: f32, lat_span: f32) -> Self {
        let half = (lat_span * 0.5).clamp(0.0, 89.9);
        Self {
            center_lat: lat.clamp(-90.0 + half, 90.0 - half),
            center_lon: longitude_delta(lon, 0.0),
            lon_span,
            lat_span,
        }
    }

    pub(super) fn route(from: Airport, to: Airport) -> Self {
        let lon = from.lon + longitude_delta(to.lon, from.lon) * 0.5;
        let mut north = from.lat.max(to.lat);
        let mut south = from.lat.min(to.lat);
        let mut half_lon = longitude_delta(from.lon, lon).abs();
        for i in 1..16 {
            let (lat, lng) = slerp_lat_lon(from, to, i as f32 / 16.0);
            north = north.max(lat);
            south = south.min(lat);
            half_lon = half_lon.max(longitude_delta(lng, lon).abs());
        }
        Self::new(
            (north + south) * 0.5,
            lon,
            (half_lon * 2.7).clamp(48.0, 360.0),
            ((north - south) * 1.5 + 12.0).clamp(28.0, 180.0),
        )
    }

    pub(super) fn fit_aspect(mut self, rect: Rect) -> Self {
        let aspect = (rect.width() / rect.height().max(1.0)).clamp(0.35, 3.0);
        let cos_lat = self.center_lat.to_radians().cos().clamp(0.35, 1.0);
        let needed_lat = (self.lon_span * cos_lat / aspect).clamp(18.0, 170.0);
        let needed_lon = (self.lat_span * aspect / cos_lat).clamp(24.0, 360.0);
        if needed_lat > self.lat_span {
            self.lat_span = needed_lat;
            self.lon_span = (self.lat_span * aspect / cos_lat).clamp(24.0, 360.0);
        } else {
            self.lon_span = needed_lon;
        }
        let half = (self.lat_span * 0.5).clamp(0.0, 89.9);
        self.center_lat = self.center_lat.clamp(-90.0 + half, 90.0 - half);
        self
    }

    pub(super) fn project(&self, rect: Rect, lat: f32, lon: f32) -> Pos2 {
        pos2(
            rect.center().x + rect.width() * longitude_delta(lon, self.center_lon) / self.lon_span,
            rect.center().y - rect.height() * (lat - self.center_lat) / self.lat_span,
        )
    }
}

pub(super) fn airport_picker(
    ui: &mut Ui,
    label: &str,
    selected: usize,
    query: &mut String,
    width: f32,
) -> Option<usize> {
    let mut picked = None;
    let airport = AIRPORTS[selected];
    egui::ComboBox::from_id_salt(("flight_airport", label))
        .width(width)
        .selected_text(format!("{label} · {}", airport.code))
        .show_ui(ui, |ui| {
            ui.set_min_width(196.0);
            ui.add(
                crate::ui::theme::line_edit(query)
                    .hint_text(crate::i18n::say("Code, city or country")),
            );
            let search = query.trim();
            let mut results: Vec<_> = AIRPORTS
                .iter()
                .enumerate()
                .filter_map(|(index, airport)| {
                    let score = if search.is_empty() {
                        Some(0)
                    } else {
                        crate::engine::fuzzy::best_match(
                            search,
                            [airport.code, airport.city, airport.country],
                        )
                    }?;
                    Some((std::cmp::Reverse(score), index))
                })
                .collect();
            if results.is_empty() {
                ui.weak(crate::i18n::say("No matching airports"));
            }
            results.sort_unstable();
            for (_, index) in results {
                let airport = AIRPORTS[index];
                if ui
                    .selectable_label(
                        selected == index,
                        format!("{} · {} ({})", airport.code, airport.city, airport.country),
                    )
                    .clicked()
                {
                    picked = Some(index);
                    ui.close();
                }
            }
        })
        .response
        .tip(airport.city);
    if picked.is_some() {
        query.clear();
    }
    picked
}

/// Paint rasterized Natural Earth world map texture, parallax clouds, geodesic arc, contrail,
/// airplane, and dark airport IATA pills matching the reference flight map aesthetic.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_stylized_atlas(
    ctx: &egui::Context,
    paint: &egui::Painter,
    rect: Rect,
    pal: FlightPalette,
    from: Airport,
    to: Airport,
    progress: f32,
    follow_plane: bool,
) {
    let ocean = crate::ui::theme::DEEPEST_NIGHT;
    let grid_col = Color32::from_white_alpha(10);
    let route_col = token_color(pal.route_done);
    let pending_col = token_color(pal.route_pending);
    let glow_col = token_color(pal.contrail);
    let badge_col = accent_color();
    let tag_bg = token_color(pal.tag_bg);
    let tag_fg = token_color(pal.tag_fg);
    let badge_fg = on_accent();
    let plane_top = token_color(pal.plane_body);
    let plane_shade = token_color(pal.plane_wing_shade);

    paint.rect_filled(rect, 0.0_f32, ocean);

    let (plane_lat, plane_lon) = slerp_lat_lon(from, to, progress);
    let camera = if follow_plane {
        MapCamera::new(plane_lat, plane_lon, 52.0, 32.0).fit_aspect(rect)
    } else {
        MapCamera::route(from, to).fit_aspect(rect)
    };
    let MapCamera {
        center_lat,
        center_lon,
        lon_span,
        lat_span,
    } = camera;
    let half_lat = lat_span * 0.5;
    let project = |lat, lon| camera.project(rect, lat, lon);

    // Blit cached Natural Earth-style rasterized world map aligned to (center_lon, center_lat)
    let theme = FlightTheme::ALL
        .into_iter()
        .find(|t| FlightPalette::for_theme(*t).land_base == pal.land_base)
        .unwrap_or(FlightTheme::EmeraldAtlas);
    let tex = world_atlas_texture(ctx, theme, pal);
    let v_top = ((90.0_f32 - (center_lat + half_lat)) / 180.0_f32).clamp(0.0_f32, 1.0_f32);
    let v_bot = ((90.0_f32 - (center_lat - half_lat)) / 180.0_f32).clamp(0.0_f32, 1.0_f32);
    let mut lon0 = center_lon - lon_span * 0.5_f32;
    let mut lon1 = center_lon + lon_span * 0.5_f32;
    while lon0 < -180.0_f32 {
        lon0 += 360.0_f32;
        lon1 += 360.0_f32;
    }
    if lon1 <= 180.0_f32 {
        let u0 = (lon0 + 180.0_f32) / 360.0_f32;
        let u1 = (lon1 + 180.0_f32) / 360.0_f32;
        let uv = Rect::from_min_max(pos2(u0, v_top), pos2(u1, v_bot));
        paint.image(tex.id(), rect, uv, Color32::WHITE);
    } else {
        let split = ((180.0_f32 - lon0) / (lon1 - lon0)).clamp(0.0_f32, 1.0_f32);
        let sx = rect.left() + rect.width() * split;
        let left_r = Rect::from_min_max(rect.min, pos2(sx, rect.bottom()));
        let right_r = Rect::from_min_max(pos2(sx, rect.top()), rect.max);
        let uv_l = Rect::from_min_max(
            pos2((lon0 + 180.0_f32) / 360.0_f32, v_top),
            pos2(1.0_f32, v_bot),
        );
        let uv_r = Rect::from_min_max(
            pos2(0.0_f32, v_top),
            pos2((lon1 - 180.0_f32) / 360.0_f32, v_bot),
        );
        paint.image(tex.id(), left_r, uv_l, Color32::WHITE);
        paint.image(tex.id(), right_r, uv_r, Color32::WHITE);
    }

    // Subtle cartographic graticule lines
    for lon in (-160..=160).step_by(20) {
        let p0 = project(-75.0_f32, lon as f32);
        let p1 = project(75.0_f32, lon as f32);
        if (p0.x - p1.x).abs() < rect.width() * 0.8_f32 {
            paint.line_segment([p0, p1], Stroke::new(0.8_f32, grid_col));
        }
    }
    for lat in (-60..=60).step_by(20) {
        let py = rect.top()
            + rect.height() * (0.5_f32 - (lat as f32 - center_lat) / lat_span.max(10.0_f32));
        if py >= rect.top() && py <= rect.bottom() {
            paint.line_segment(
                [pos2(rect.left(), py), pos2(rect.right(), py)],
                Stroke::new(0.8_f32, grid_col),
            );
        }
    }

    // Geodesic arc + curved altitude lift + line-draw flown progress + contrail motion trail
    const STEPS: usize = 64;
    let arc_pts: [Pos2; STEPS + 1] = std::array::from_fn(|i| {
        let t = i as f32 / STEPS as f32;
        let (la, lo) = slerp_lat_lon(from, to, t);
        project(la, lo)
    });
    for (i, seg) in arc_pts.windows(2).enumerate() {
        if (seg[0].x - seg[1].x).abs() > rect.width() * 0.5 {
            continue;
        }
        let fraction = (progress * STEPS as f32 - i as f32).clamp(0.0, 1.0);
        let split = seg[0].lerp(seg[1], fraction);
        if fraction > 0.0 {
            paint.line_segment(
                [seg[0], split],
                Stroke::new(5.0_f32, glow_col.gamma_multiply(0.30)),
            );
            paint.line_segment([seg[0], split], Stroke::new(2.8_f32, route_col));
        }
        if fraction < 1.0 && i.is_multiple_of(2) {
            paint.line_segment([split, seg[1]], Stroke::new(1.5_f32, pending_col));
        }
    }
    let trail_end = ((progress * STEPS as f32).floor() as usize + 1).min(arc_pts.len());
    let trail_start = trail_end.saturating_sub(10);
    if trail_end > trail_start + 1 {
        motion::paint_motion_trail(paint, &arc_pts[trail_start..trail_end], 6.5_f32, glow_col);
    }

    // Dark pill airport callout tags with vivid IATA badge (matching reference image 1)
    let p_from = arc_pts[0];
    let p_to = *arc_pts.last().unwrap_or(&p_from);
    paint_airport_pill_tag(
        paint,
        p_from,
        from.city,
        from.code,
        tag_bg,
        tag_fg,
        Color32::from_white_alpha(230),
        token_color(BoardingPassPalette::DEFAULT.ticket_ink),
        false,
    );
    paint_airport_pill_tag(
        paint, p_to, to.city, to.code, tag_bg, tag_fg, badge_col, badge_fg, true,
    );

    // 3D-shaded airplane silhouette along tangent
    let pos_at = |t: f32| -> Pos2 {
        let f = (t.clamp(0.0_f32, 1.0_f32)) * (STEPS as f32);
        let idx = (f.floor() as usize).min(STEPS - 1);
        let frac = f - idx as f32;
        arc_pts[idx].lerp(arc_pts[idx + 1], frac)
    };
    let plane_pos = project(plane_lat, plane_lon);
    let dir = (pos_at((progress + 0.03_f32).min(1.0_f32))
        - pos_at((progress - 0.03_f32).max(0.0_f32)))
    .normalized();
    let dir = if dir.length_sq() > 0.01_f32 {
        dir
    } else {
        vec2(1.0_f32, 0.0_f32)
    };
    let perp = vec2(-dir.y, dir.x);
    // Strictly convex decomposed airplane silhouette (fuselage + swept wings + tailplane)
    let shadow_off = vec2(3.0_f32, 7.0_f32);
    let paint_plane_part = |o: Vec2, fill: Color32, stroke: Stroke| {
        let fuse = vec![
            plane_pos + o + dir * 13.0_f32,
            plane_pos + o + dir * 4.0_f32 + perp * 2.4_f32,
            plane_pos + o - dir * 12.0_f32 + perp * 1.4_f32,
            plane_pos + o - dir * 12.0_f32 - perp * 1.4_f32,
            plane_pos + o + dir * 4.0_f32 - perp * 2.4_f32,
        ];
        let wings = [
            plane_pos + o + dir * 3.0_f32,
            plane_pos + o - dir * 3.5_f32 + perp * 12.0_f32,
            plane_pos + o - dir * 6.5_f32 + perp * 10.5_f32,
            plane_pos + o - dir * 4.2_f32,
            plane_pos + o - dir * 6.5_f32 - perp * 10.5_f32,
            plane_pos + o - dir * 3.5_f32 - perp * 12.0_f32,
        ];
        // Split wings into 2 convex triangles/quads so Shape::convex_polygon never folds!
        let w_left = vec![wings[0], wings[1], wings[2], wings[3]];
        let w_right = vec![wings[0], wings[3], wings[4], wings[5]];
        let tail = vec![
            plane_pos + o - dir * 8.0_f32,
            plane_pos + o - dir * 12.5_f32 + perp * 5.2_f32,
            plane_pos + o - dir * 13.5_f32,
            plane_pos + o - dir * 12.5_f32 - perp * 5.2_f32,
        ];
        for part in [w_left, w_right, tail, fuse] {
            paint.add(Shape::convex_polygon(part, fill, stroke));
        }
    };
    paint_plane_part(shadow_off, Color32::from_black_alpha(72), Stroke::NONE);
    paint_plane_part(Vec2::ZERO, plane_top, Stroke::new(0.9_f32, plane_shade));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_airport_pill_tag(
    paint: &egui::Painter,
    anchor: Pos2,
    city: &str,
    code: &str,
    tag_bg: Color32,
    tag_fg: Color32,
    badge_fill: Color32,
    badge_fg: Color32,
    is_dest: bool,
) {
    paint.circle_filled(
        anchor,
        4.5_f32,
        if is_dest { badge_fill } else { Color32::WHITE },
    );
    paint.circle_stroke(
        anchor,
        7.0_f32,
        Stroke::new(1.5_f32, badge_fill.gamma_multiply(0.45_f32)),
    );

    let city_w = (city.len() as f32 * 6.8_f32).clamp(44.0_f32, 92.0_f32);
    let badge_w = 40.0_f32;
    let total_w = city_w + badge_w;
    let pill = Rect::from_center_size(anchor + vec2(0.0_f32, -22.0_f32), vec2(total_w, 24.0_f32));
    paint.rect_filled(pill, CornerRadius::same(8), tag_bg);
    let left_r = Rect::from_min_size(pill.min, vec2(city_w, pill.height()));
    let right_r = Rect::from_min_size(
        pos2(left_r.right(), pill.top()),
        vec2(badge_w, pill.height()),
    );
    paint.rect_filled(
        right_r,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 8,
            se: 8,
        },
        badge_fill,
    );
    paint.text(
        left_r.center(),
        Align2::CENTER_CENTER,
        city,
        FontId::proportional(11.0_f32),
        tag_fg,
    );
    paint.text(
        right_r.center(),
        Align2::CENTER_CENTER,
        code,
        FontId::new(10.5_f32, semibold_family()),
        badge_fg,
    );
}

pub(super) fn route(ui: &mut egui::Ui, progress: f32, from_code: &str, to_code: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0_f32), Sense::hover());
    let point = |t: f32| {
        pos2(
            rect.left() + 26.0_f32 + (rect.width() - 52.0_f32) * t,
            rect.bottom() - 10.0_f32 - 20.0_f32 * (std::f32::consts::PI * t).sin(),
        )
    };
    let paint = ui.painter();
    for i in 0..32 {
        let t = i as f32 / 32.0_f32;
        let stroke = Stroke::new(
            if t <= progress { 2.0_f32 } else { 1.4_f32 },
            if t <= progress {
                accent_color()
            } else {
                border_subtle()
            },
        );
        paint.line_segment([point(t), point(t + 1.0_f32 / 32.0_f32)], stroke);
    }
    paint.circle_filled(point(0.0_f32), 3.5_f32, accent_color());
    paint.circle_filled(point(1.0_f32), 3.5_f32, text_secondary());
    paint.text(
        point(0.0_f32) + vec2(-14.0_f32, 2.0_f32),
        Align2::CENTER_CENTER,
        from_code,
        FontId::monospace(10.0_f32),
        text_secondary(),
    );
    paint.text(
        point(1.0_f32) + vec2(14.0_f32, 2.0_f32),
        Align2::CENTER_CENTER,
        to_code,
        FontId::monospace(10.0_f32),
        text_secondary(),
    );

    let p = point(progress);
    let ahead = point((progress + 0.02_f32).min(1.0_f32));
    let behind = point((progress - 0.02_f32).max(0.0_f32));
    let dir = (ahead - behind).normalized();
    let perp = vec2(-dir.y, dir.x);
    paint.add(Shape::convex_polygon(
        vec![
            p + dir * 8.0_f32,
            p - dir * 6.0_f32 + perp * 5.0_f32,
            p - dir * 3.0_f32,
            p - dir * 6.0_f32 - perp * 5.0_f32,
        ],
        accent_color(),
        Stroke::NONE,
    ));
}

/// Notebro in the Focus Flight card (accent-tinted vector mascot with tactile hop).
pub fn notesy(ui: &mut egui::Ui) {
    let _ = super::super::notesy::show_notebro_badge(
        ui,
        super::super::notesy::NotebroMood::Proud,
        62.0_f32,
        "Notebro · Focus Flight Co-Pilot",
    );
}
