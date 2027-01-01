#[cfg(feature = "image")]
use image::DynamicImage;

use crate::style::Color;

#[doc = " A terminal-renderable image stored as a grid of [`Color`] values."]
pub struct HalfBlockImage {
    #[doc = " Width in terminal columns."]
    pub width: u32,
    #[doc = " Height in terminal rows (each row = 2 image pixels)."]
    pub height: u32,
    #[doc = " Row-major pairs of (upper_color, lower_color) for each cell."]
    pub pixels: Vec<(Color, Color)>,
}

#[cfg(feature = "image")]
impl HalfBlockImage {
    #[doc = " Create a half-block image from a [`DynamicImage`], resized to fit"]
    #[doc = " the given terminal cell dimensions."]
    pub fn from_dynamic(img: &DynamicImage, width: u32, height: u32) -> Self {
        let Some(pixel_height) = height.checked_mul(2) else {
            return Self::empty(width, height);
        };
        let pixels_total = u64::from(width).saturating_mul(u64::from(pixel_height));
        if pixels_total == 0 || pixels_total > crate::buffer::MAX_IMAGE_PIXELS {
            return Self::empty(width, height);
        }
        let resized = img.resize_exact(width, pixel_height, image::imageops::FilterType::Lanczos3);
        let rgba = resized.to_rgba8();

        let mut pixels = Vec::with_capacity((width as usize) * (height as usize));
        for row in 0..height {
            for col in 0..width {
                let upper_y = row * 2;
                let lower_y = row * 2 + 1;

                let up = rgba.get_pixel(col, upper_y);
                let lo = rgba.get_pixel(col, lower_y);

                let upper = Color::Rgb(up[0], up[1], up[2]);
                let lower = Color::Rgb(lo[0], lo[1], lo[2]);
                pixels.push((upper, lower));
            }
        }

        Self {
            width,
            height,
            pixels,
        }
    }
}

impl HalfBlockImage {
    #[doc = " Create a half-block image from raw RGB pixel data."]
    pub fn from_rgb(rgb_data: &[u8], width: u32, height: u32) -> Self {
        let Some(pixel_height) = height.checked_mul(2) else {
            return Self::empty(width, height);
        };
        let pixels_total = u64::from(width).saturating_mul(u64::from(pixel_height));
        if pixels_total == 0 || pixels_total > crate::buffer::MAX_IMAGE_PIXELS {
            return Self::empty(width, height);
        }
        let Some(stride) = (width as usize).checked_mul(3) else {
            return Self::empty(width, height);
        };
        let mut pixels = Vec::with_capacity((width as usize) * (height as usize));

        for row in 0..height {
            for col in 0..width {
                let upper_y = (row * 2) as usize;
                let lower_y = (row * 2 + 1) as usize;
                let x = (col * 3) as usize;

                let (ur, ug, ub) = if upper_y < pixel_height as usize {
                    let offset = upper_y * stride + x;
                    if offset + 2 < rgb_data.len() {
                        (rgb_data[offset], rgb_data[offset + 1], rgb_data[offset + 2])
                    } else {
                        (0, 0, 0)
                    }
                } else {
                    (0, 0, 0)
                };

                let (lr, lg, lb) = if lower_y < pixel_height as usize {
                    let offset = lower_y * stride + x;
                    if offset + 2 < rgb_data.len() {
                        (rgb_data[offset], rgb_data[offset + 1], rgb_data[offset + 2])
                    } else {
                        (0, 0, 0)
                    }
                } else {
                    (0, 0, 0)
                };

                pixels.push((Color::Rgb(ur, ug, ub), Color::Rgb(lr, lg, lb)));
            }
        }

        Self {
            width,
            height,
            pixels,
        }
    }

    fn empty(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_rgb_rejects_oversized_dimensions() {
        let img = HalfBlockImage::from_rgb(&[], 10_000, 10_000);
        assert!(img.pixels.is_empty());
    }

    #[test]
    fn from_rgb_rejects_overflowing_height() {
        let img = HalfBlockImage::from_rgb(&[], 1, u32::MAX);
        assert!(img.pixels.is_empty());
    }
}
