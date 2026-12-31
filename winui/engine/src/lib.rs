pub mod engine;
pub mod hotkey;
#[path = r"..\..\..\src\menu.rs"]
pub mod menu;
#[path = r"..\..\..\src\win32.rs"]
pub mod win32;

pub mod settings {
    mod pulse_ui {
        pub mod native {
            pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, MOD_SHIFT,
            };
        }
    }
    include!(r"..\..\..\src\settings.rs");
}
