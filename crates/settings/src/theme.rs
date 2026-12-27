//! Windows 11's own colours for apps (WinUI theme resources), light and dark, and the user's accent colour.
use kit::look::grey;
use windows::UI::Color;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::System::Registry::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub light: bool,
    /// The taskbar has its own light or dark setting.
    pub light_bar: bool,
    pub text: Color,
    pub quiet: Color,
    /// A group of settings on the window.
    pub group: Color,
    /// Buttons and fields at rest.
    pub control: Color,
    pub hover: Color,
    /// The chosen one of several.
    pub chosen: Color,
    /// Outline of a switch that is off, and the empty part of a slider.
    pub outline: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Something small that lies above the page.
    pub above: Color,
    /// Behind text while it is being typed. Opaque.
    pub input: Color,
    /// The taskbar in the picture.
    pub bar: Color,
    /// Behind everything where Windows has no material for us.
    pub window: Color,
    pub thumb: Color,
}

fn on(name: PCWSTR) -> bool {
    let (mut v, mut n) = (0u32, 4u32);
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n)).is_ok() && v == 1 }
}

impl Theme {
    pub fn read() -> Self {
        Self::of(on(w!("AppsUseLightTheme")), on(w!("SystemUsesLightTheme")))
    }

    pub fn of(light: bool, light_bar: bool) -> Self {
        let accent = |t| UISettings::new().and_then(|s| s.GetColorValue(t)).unwrap_or(Color { A: 255, R: 0x60, G: 0xCD, B: 0xFF });
        let bar = grey(255, if light_bar { 0xEE } else { 0x1C });
        if light {
            Self {
                light, light_bar, bar, text: grey(0xE4, 0), quiet: grey(0x9E, 0), group: grey(0xB3, 255), control: grey(0x0B, 0), hover: grey(0x09, 0), chosen: grey(255, 255),
                outline: grey(0x72, 0), accent: accent(UIColorType::AccentDark1), on_accent: grey(255, 255), input: grey(255, 255), above: grey(255, 0xE8), window: grey(255, 0xF3), thumb: grey(255, 255),
            }
        } else {
            Self {
                light, light_bar, bar, text: grey(255, 255), quiet: grey(0xC5, 255), group: grey(0x0D, 255), control: grey(0x0F, 255), hover: grey(0x0F, 255), chosen: grey(0x1F, 255),
                outline: grey(0x8B, 255), accent: accent(UIColorType::AccentLight2), on_accent: grey(255, 0), input: grey(255, 0x1E), above: grey(255, 0x3A), window: grey(255, 0x20), thumb: grey(255, 0x45),
            }
        }
    }
}
