use super::*;

mod font8x8;
mod prepare;

use font8x8::*;
use prepare::*;

#[cfg(test)]
mod tests;

impl Context {
    #[doc = " Render 8x8 bitmap text as half-block pixels (4 terminal rows tall)."]
    pub fn big_text(&mut self, s: impl Into<String>) -> Response {
        let text = s.into();
        if text.is_empty() {
            return Response::none();
        }
        let glyphs: Vec<[u8; 8]> = text.chars().map(glyph_8x8).collect();
        let total_width = (glyphs.len() as u32).saturating_mul(8);
        let on_color = self.theme.primary;

        let response = self.interaction();
        self.container().w(total_width).h(4).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }

            for (glyph_idx, glyph) in glyphs.iter().enumerate() {
                let base_x = rect.x + (glyph_idx as u32) * 8;
                if base_x >= rect.right() {
                    break;
                }

                for pair in 0..4usize {
                    let y = rect.y + pair as u32;
                    if y >= rect.bottom() {
                        continue;
                    }

                    let upper = glyph[pair * 2];
                    let lower = glyph[pair * 2 + 1];

                    for bit in 0..8u32 {
                        let x = base_x + bit;
                        if x >= rect.right() {
                            break;
                        }

                        let mask = 1u8 << (bit as u8);
                        let upper_on = (upper & mask) != 0;
                        let lower_on = (lower & mask) != 0;
                        let (ch, fg, bg) = match (upper_on, lower_on) {
                            (true, true) => ('█', on_color, on_color),
                            (true, false) => ('▀', on_color, Color::Reset),
                            (false, true) => ('▄', on_color, Color::Reset),
                            (false, false) => (' ', Color::Reset, Color::Reset),
                        };
                        buf.set_char(x, y, ch, Style::new().fg(fg).bg(bg));
                    }
                }
            }
        });

        response
    }

    #[doc = " Render a half-block image in the terminal."]
    pub fn image(&mut self, img: &HalfBlockImage) -> Response {
        let (w, h) = (img.width, img.height);
        let Some(pixels) = prepare_halfblock(&img.pixels, w, h) else {
            return Response::none();
        };
        let response = self.interaction();
        self.container().w(w).h(h).draw(move |buf, rect| {
            for row in 0..h {
                for col in 0..w {
                    if let Some(&(fg, bg)) = pixels.get((row * w + col) as usize) {
                        buf.set_char(rect.x + col, rect.y + row, '▀', Style::new().fg(fg).bg(bg));
                    }
                }
            }
        });

        response
    }

    #[doc = " Render a pixel-perfect image using the Kitty graphics protocol."]
    pub fn kitty_image(
        &mut self,
        rgba: &[u8],
        pixel_width: u32,
        pixel_height: u32,
        cols: u32,
        rows: u32,
    ) -> Response {
        if cols == 0 || rows == 0 {
            return Response::none();
        }
        if !self.kitty_graphics_supported() {
            return self.rgba_halfblock_fallback(
                rgba,
                pixel_width,
                pixel_height,
                cols,
                rows,
                "[kitty unsupported]",
            );
        }

        let Some((content_hash, rgba_arc)) = prepare_rgba(rgba, pixel_width, pixel_height) else {
            return self.rgba_halfblock_fallback(
                rgba,
                pixel_width,
                pixel_height,
                cols,
                rows,
                "[kitty invalid]",
            );
        };
        let sw = pixel_width;
        let sh = pixel_height;

        let response = self.interaction();
        self.container().w(cols).h(rows).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            buf.kitty_place(crate::buffer::KittyPlacement {
                content_hash,
                rgba: rgba_arc.clone(),
                src_width: sw,
                src_height: sh,
                x: rect.x,
                y: rect.y,
                cols: rect.width,
                rows: rect.height,
                crop_y: 0,
                crop_h: 0,
            });
        });
        response
    }

    #[doc = " Render a pixel-perfect image that preserves aspect ratio."]
    pub fn kitty_image_fit(
        &mut self,
        rgba: &[u8],
        src_width: u32,
        src_height: u32,
        cols: u32,
    ) -> Response {
        if cols == 0 {
            return Response::none();
        }
        let supported = self.kitty_graphics_supported();
        #[cfg(feature = "crossterm")]
        let (cell_w, cell_h) = if supported {
            crate::terminal::cell_pixel_size()
        } else {
            (8u32, 16u32)
        };
        #[cfg(not(feature = "crossterm"))]
        let (cell_w, cell_h) = (8u32, 16u32);

        let rows = image_fit_rows(src_width, src_height, cols, cell_w, cell_h);
        if !supported {
            return self.rgba_halfblock_fallback(
                rgba,
                src_width,
                src_height,
                cols,
                rows,
                "[kitty unsupported]",
            );
        }

        let Some((content_hash, rgba_arc)) = prepare_rgba(rgba, src_width, src_height) else {
            return self.rgba_halfblock_fallback(
                rgba,
                src_width,
                src_height,
                cols,
                rows,
                "[kitty invalid]",
            );
        };
        let sw = src_width;
        let sh = src_height;

        let response = self.interaction();
        self.container().w(cols).h(rows).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            buf.kitty_place(crate::buffer::KittyPlacement {
                content_hash,
                rgba: rgba_arc.clone(),
                src_width: sw,
                src_height: sh,
                x: rect.x,
                y: rect.y,
                cols: rect.width,
                rows: rect.height,
                crop_y: 0,
                crop_h: 0,
            });
        });
        response
    }

    #[doc = " Render an image using the Sixel protocol."]
    #[cfg(feature = "crossterm")]
    #[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
    pub fn sixel_image(
        &mut self,
        rgba: &[u8],
        pixel_width: u32,
        pixel_height: u32,
        cols: u32,
        rows: u32,
    ) -> Response {
        if cols == 0 || rows == 0 {
            return Response::none();
        }
        let sixel_supported = self.sixel_supported();
        if !sixel_supported {
            let response = self.interaction();
            self.container().w(cols).h(rows).draw(|buf, rect| {
                if rect.width == 0 || rect.height == 0 {
                    return;
                }
                buf.set_string(rect.x, rect.y, "[sixel unsupported]", Style::new());
            });
            return response;
        }

        let Some((_, rgba_data)) = prepare_rgba(rgba, pixel_width, pixel_height) else {
            let response = self.interaction();
            self.container().w(cols).h(rows).draw(|buf, rect| {
                if rect.width == 0 || rect.height == 0 {
                    return;
                }
                buf.set_string(rect.x, rect.y, "[sixel invalid]", Style::new());
            });
            return response;
        };

        let (cell_width, cell_height) = crate::terminal::cell_pixel_size();
        let response = self.interaction();
        self.container().w(cols).h(rows).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            if !buf.media_rect_visible(rect) {
                draw_rgba_fallback(buf, rect, &rgba_data, pixel_width, pixel_height, cols, rows);
                return;
            }
            let target_width = rect.width.saturating_mul(cell_width);
            let target_height = rect.height.saturating_mul(cell_height);
            let Some((content_hash, encoded)) = prepare_sixel(
                &rgba_data,
                pixel_width,
                pixel_height,
                256,
                target_width,
                target_height,
            ) else {
                draw_rgba_fallback(buf, rect, &rgba_data, pixel_width, pixel_height, cols, rows);
                return;
            };
            let cells = (rect.width as usize).saturating_mul(rect.height as usize);
            buf.sprixel_place(crate::buffer::SprixelPlacement {
                content_hash,
                seq: encoded,
                x: rect.x,
                y: rect.y,
                cols: rect.width,
                rows: rect.height,
                cells: vec![crate::buffer::SprixelCell::Opaque; cells],
            });
        });
        response
    }

    #[doc = " Render an image via iTerm2's OSC 1337 inline-image protocol."]
    #[cfg(feature = "crossterm")]
    #[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
    pub fn iterm_image(&mut self, data: &[u8], cols: u32, rows: u32) -> Response {
        if cols == 0 || rows == 0 {
            return Response::none();
        }
        let supported = self.iterm_supported();
        if !supported {
            return self.iterm_placeholder(cols, rows, "[iterm2 unsupported]");
        }

        let Some((content_hash, encoded)) = prepare_iterm(data, cols, rows, false) else {
            return self.iterm_placeholder(cols, rows, "[iterm2 invalid]");
        };

        let response = self.interaction();
        self.container().w(cols).h(rows).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            if !buf.media_rect_visible(rect) || rect.width != cols || rect.height != rows {
                buf.set_string(rect.x, rect.y, "[iterm2 clipped]", Style::new());
                return;
            }
            let cells = (rect.width as usize).saturating_mul(rect.height as usize);
            buf.sprixel_place(crate::buffer::SprixelPlacement {
                content_hash,
                seq: encoded,
                x: rect.x,
                y: rect.y,
                cols: rect.width,
                rows: rect.height,
                cells: vec![crate::buffer::SprixelCell::Opaque; cells],
            });
        });
        response
    }

    #[doc = " Render an iTerm2 OSC 1337 inline image preserving aspect ratio."]
    #[cfg(feature = "crossterm")]
    #[cfg_attr(docsrs, doc(cfg(feature = "crossterm")))]
    pub fn iterm_image_fit(&mut self, data: &[u8], cols: u32) -> Response {
        if cols == 0 {
            return Response::none();
        }
        let supported = self.iterm_supported();

        let (cell_w, cell_h) = if supported {
            crate::terminal::cell_pixel_size()
        } else {
            (8u32, 16u32)
        };
        let dimensions = encoded_image_dimensions(data);
        if supported && dimensions.is_none() {
            return self.iterm_placeholder(cols, 1, "[iterm2 invalid]");
        }
        let (src_width, src_height) = dimensions.unwrap_or((1, 1));
        let rows = image_fit_rows(src_width, src_height, cols, cell_w, cell_h);

        if !supported {
            return self.iterm_placeholder(cols, rows, "[iterm2 unsupported]");
        };

        let Some((content_hash, encoded)) = prepare_iterm(data, cols, rows, true) else {
            return self.iterm_placeholder(cols, rows, "[iterm2 invalid]");
        };

        let response = self.interaction();
        self.container().w(cols).h(rows).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            if !buf.media_rect_visible(rect) || rect.width != cols || rect.height != rows {
                buf.set_string(rect.x, rect.y, "[iterm2 clipped]", Style::new());
                return;
            }
            let cells = (rect.width as usize).saturating_mul(rect.height as usize);
            buf.sprixel_place(crate::buffer::SprixelPlacement {
                content_hash,
                seq: encoded,
                x: rect.x,
                y: rect.y,
                cols: rect.width,
                rows: rect.height,
                cells: vec![crate::buffer::SprixelCell::Opaque; cells],
            });
        });
        response
    }

    #[cfg(feature = "crossterm")]
    fn kitty_graphics_supported(&self) -> bool {
        crate::terminal::GraphicsEmissionSupport::for_context(
            self.capabilities,
            self.is_real_terminal,
        )
        .should_emit_kitty()
    }

    #[cfg(not(feature = "crossterm"))]
    fn kitty_graphics_supported(&self) -> bool {
        false
    }

    #[cfg(feature = "crossterm")]
    fn sixel_supported(&self) -> bool {
        crate::terminal::GraphicsEmissionSupport::for_context(
            self.capabilities,
            self.is_real_terminal,
        )
        .should_emit_sprixel(crate::terminal::SprixelProtocol::Sixel)
    }

    #[cfg(feature = "crossterm")]
    fn iterm_supported(&self) -> bool {
        crate::terminal::GraphicsEmissionSupport::for_context(
            self.capabilities,
            self.is_real_terminal,
        )
        .should_emit_sprixel(crate::terminal::SprixelProtocol::Iterm2)
    }

    fn rgba_halfblock_fallback(
        &mut self,
        rgba: &[u8],
        pixel_width: u32,
        pixel_height: u32,
        cols: u32,
        rows: u32,
        placeholder: &'static str,
    ) -> Response {
        if cols == 0 || rows == 0 {
            return Response::none();
        }
        let Some((_content_hash, rgba_data)) = prepare_rgba(rgba, pixel_width, pixel_height) else {
            let response = self.interaction();
            self.container().w(cols).h(rows).draw(move |buf, rect| {
                if rect.width == 0 || rect.height == 0 {
                    return;
                }
                buf.set_string(rect.x, rect.y, placeholder, Style::new());
            });
            return response;
        };

        let response = self.interaction();
        self.container().w(cols).h(rows).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }

            draw_rgba_fallback(buf, rect, &rgba_data, pixel_width, pixel_height, cols, rows);
        });
        response
    }

    #[cfg(feature = "crossterm")]
    fn iterm_placeholder(&mut self, cols: u32, rows: u32, placeholder: &'static str) -> Response {
        if cols == 0 || rows == 0 {
            return Response::none();
        }
        let response = self.interaction();
        self.container().w(cols).h(rows).draw(move |buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            buf.set_string(rect.x, rect.y, placeholder, Style::new());
        });
        response
    }

    #[doc = " Render an image via iTerm2's OSC 1337 inline-image protocol."]
    #[cfg(not(feature = "crossterm"))]
    pub fn iterm_image(&mut self, _data: &[u8], cols: u32, rows: u32) -> Response {
        if cols == 0 || rows == 0 {
            return Response::none();
        }
        let response = self.interaction();
        self.container().w(cols).h(rows).draw(|buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            buf.set_string(rect.x, rect.y, "[iterm2 unsupported]", Style::new());
        });
        response
    }

    #[doc = " Render an iTerm2 OSC 1337 inline image preserving aspect ratio."]
    #[cfg(not(feature = "crossterm"))]
    pub fn iterm_image_fit(&mut self, data: &[u8], cols: u32) -> Response {
        if cols == 0 {
            return Response::none();
        }
        let (src_width, src_height) = encoded_image_dimensions(data).unwrap_or((1, 1));
        let rows = image_fit_rows(src_width, src_height, cols, 8, 16);
        let response = self.interaction();
        self.container().w(cols).h(rows).draw(|buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            buf.set_string(rect.x, rect.y, "[iterm2 unsupported]", Style::new());
        });
        response
    }

    #[doc = " Render an image using the Sixel protocol."]
    #[cfg(not(feature = "crossterm"))]
    pub fn sixel_image(
        &mut self,
        _rgba: &[u8],
        _pixel_width: u32,
        _pixel_height: u32,
        cols: u32,
        rows: u32,
    ) -> Response {
        if cols == 0 || rows == 0 {
            return Response::none();
        }
        let response = self.interaction();
        self.container().w(cols).h(rows).draw(|buf, rect| {
            if rect.width == 0 || rect.height == 0 {
                return;
            }
            buf.set_string(rect.x, rect.y, "[sixel unsupported]", Style::new());
        });
        response
    }
}

#[cfg(test)]
mod media_response_tests {
    use crate::{Response, TestBackend};

    #[cfg(feature = "crossterm")]
    #[test]
    fn clipped_sixel_falls_back_and_preserves_source_offset() {
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ];
        let mut backend = TestBackend::new(4, 1);
        let mut scroll = crate::ScrollState::default();
        backend.render(|ui| {
            ui.is_real_terminal = true;
            ui.capabilities.sixel = true;
            let _ = ui.scrollable(&mut scroll).h(1).col(|ui| {
                let _ = ui.sixel_image(&rgba, 1, 4, 4, 2);
            });
        });
        assert!(backend.buffer().sprixels.is_empty());
        assert!((0..4).any(|x| backend.buffer().get(x, 0).symbol == "\u{2580}"));
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn unclipped_sixel_payload_matches_final_cell_footprint() {
        let rgba = [255, 0, 0, 255].repeat(4);
        let mut backend = TestBackend::new(4, 2);
        backend.render(|ui| {
            ui.is_real_terminal = true;
            ui.capabilities.sixel = true;
            let _ = ui.sixel_image(&rgba, 2, 2, 4, 2);
        });
        let placement = &backend.buffer().sprixels[0];
        assert_eq!((placement.cols, placement.rows), (4, 2));
        assert!(placement.seq.contains("\"1;1;32;32"));
    }

    #[cfg(feature = "crossterm")]
    #[test]
    fn iterm_partial_viewport_never_emits_full_payload() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&4u32.to_be_bytes());
        png[20..24].copy_from_slice(&4u32.to_be_bytes());
        let mut backend = TestBackend::new(20, 1);
        let mut scroll = crate::ScrollState::default();
        backend.render(|ui| {
            ui.is_real_terminal = true;
            ui.capabilities.iterm2 = true;
            let _ = ui.scrollable(&mut scroll).h(1).col(|ui| {
                let _ = ui.iterm_image(&png, 20, 2);
            });
        });
        assert!(backend.buffer().sprixels.is_empty());
        backend.assert_contains("[iterm2 clipped]");
    }

    #[test]
    fn big_text_returns_warm_frame_rect() {
        let mut backend = TestBackend::new(40, 8);
        let mut response = Response::none();
        backend.render(|ui| response = ui.big_text("A"));
        backend.render(|ui| response = ui.big_text("A"));
        assert_eq!(response.rect.width, 8);
        assert_eq!(response.rect.height, 4);
    }

    #[test]
    fn unsupported_iterm_placeholder_returns_warm_frame_rect() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&100u32.to_be_bytes());
        png[20..24].copy_from_slice(&50u32.to_be_bytes());

        let mut backend = TestBackend::new(40, 8);
        let mut response = Response::none();
        backend.render(|ui| response = ui.iterm_image_fit(&png, 20));
        backend.render(|ui| response = ui.iterm_image_fit(&png, 20));
        assert!(response.rect.width > 0);
        assert!(response.rect.height > 0);
        backend.assert_contains("[iterm2 unsupported]");
    }

    #[test]
    fn empty_media_returns_none() {
        let mut backend = TestBackend::new(20, 4);
        let mut response = Response::none();
        backend.render(|ui| response = ui.big_text(""));
        assert_eq!(response.rect.width, 0);
        assert_eq!(response.rect.height, 0);
    }
}
