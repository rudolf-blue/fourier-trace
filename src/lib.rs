pub mod anim;
pub mod edges;
pub mod fft;
pub mod gif;
pub mod html;
#[cfg(feature = "cli")]
pub mod play;
pub mod quant;
pub mod raster;
pub mod trace;
#[cfg(feature = "cli")]
pub mod tui;
#[cfg(feature = "cli")]
pub mod video;
#[cfg(feature = "cli")]
pub mod win;

pub type Rgb = [u8; 3];
pub type Pt = (f64, f64);
