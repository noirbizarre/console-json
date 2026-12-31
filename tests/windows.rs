//! JSON written to a real Windows console is displayed in color.
//!
//! It has its own test binary, because it replaces stdout and the environment of the process.

#![cfg(windows)]

use std::io::{self, Write};
use std::ptr;

use console_json::{ColorMode, JsonOptions, write_json_stdout_with_options};
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
use windows_sys::Win32::System::Console::{
    AllocConsole, CONSOLE_TEXTMODE_BUFFER, COORD, CreateConsoleScreenBuffer,
    ENABLE_PROCESSED_OUTPUT, ENABLE_WRAP_AT_EOL_OUTPUT, FOREGROUND_BLUE, FOREGROUND_GREEN,
    FOREGROUND_INTENSITY, FOREGROUND_RED, GetStdHandle, ReadConsoleOutputAttribute,
    ReadConsoleOutputCharacterW, STD_OUTPUT_HANDLE, SetConsoleMode, SetStdHandle,
};

/// The displayed line that holds the only entry of the object.
const ENTRY: &str = r#"  "ready": true"#;
const FOREGROUND: u16 = FOREGROUND_RED | FOREGROUND_GREEN | FOREGROUND_BLUE | FOREGROUND_INTENSITY;
const CYAN: u16 = FOREGROUND_GREEN | FOREGROUND_BLUE;

/// A console screen buffer that stands for stdout until it is dropped.
struct Console {
    previous: HANDLE,
    buffer: HANDLE,
}

impl Console {
    fn replace_stdout() -> Self {
        // SAFETY: every pointer is null where the function allows it.
        unsafe {
            let buffer = CreateConsoleScreenBuffer(
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                CONSOLE_TEXTMODE_BUFFER,
                ptr::null(),
            );
            assert_ne!(buffer, INVALID_HANDLE_VALUE, "no console screen buffer");
            // Start without ANSI support, which some hosts enable by default.
            assert_ne!(
                SetConsoleMode(buffer, ENABLE_PROCESSED_OUTPUT | ENABLE_WRAP_AT_EOL_OUTPUT),
                0
            );
            let previous = GetStdHandle(STD_OUTPUT_HANDLE);
            assert_ne!(SetStdHandle(STD_OUTPUT_HANDLE, buffer), 0);
            Self { previous, buffer }
        }
    }

    /// The text and the foreground colors displayed on the second line.
    fn entry(&self) -> (String, Vec<u16>) {
        let start = COORD { X: 0, Y: 1 };
        let mut text = [0_u16; ENTRY.len()];
        let mut attributes = [0_u16; ENTRY.len()];
        let mut read = 0;
        // SAFETY: both arrays hold the requested number of cells.
        unsafe {
            assert_ne!(
                ReadConsoleOutputCharacterW(
                    self.buffer,
                    text.as_mut_ptr(),
                    text.len() as u32,
                    start,
                    &raw mut read,
                ),
                0
            );
            assert_ne!(
                ReadConsoleOutputAttribute(
                    self.buffer,
                    attributes.as_mut_ptr(),
                    attributes.len() as u32,
                    start,
                    &raw mut read,
                ),
                0
            );
        }
        (
            String::from_utf16(&text).unwrap(),
            attributes.iter().map(|cell| cell & FOREGROUND).collect(),
        )
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // So that the test harness can write its report, even after a failed assertion.
        // SAFETY: it restores the handle that stdout had.
        unsafe { SetStdHandle(STD_OUTPUT_HANDLE, self.previous) };
    }
}

/// One test, so that nothing else uses stdout or the environment while it runs.
#[test]
fn a_windows_console_displays_json_colors_instead_of_escape_codes() {
    // SAFETY: this binary has one test, so no other thread reads the environment.
    unsafe {
        for name in [
            "CI",
            "CLICOLOR",
            "CLICOLOR_FORCE",
            "COLORTERM",
            "FORCE_COLOR",
            "TERM",
            "TERM_PROGRAM",
        ] {
            std::env::remove_var(name);
        }
    }
    // A test runner can start a process without a console. The call fails when there is one.
    // SAFETY: the function has no argument.
    unsafe { AllocConsole() };

    for (mode, no_color, colored) in [
        (ColorMode::Auto, "", true),
        (ColorMode::Auto, "1", false),
        (ColorMode::Always, "1", true),
        (ColorMode::Never, "", false),
    ] {
        // SAFETY: this binary has one test, so no other thread reads the environment.
        unsafe { std::env::set_var("NO_COLOR", no_color) };
        let console = Console::replace_stdout();
        write_json_stdout_with_options(
            &serde_json::json!({"ready": true}),
            JsonOptions::default().color(mode),
        )
        .unwrap();
        // The library leaves flushing to its caller, and stdout buffers the last line.
        io::stdout().flush().unwrap();
        let (text, colors) = console.entry();
        drop(console);

        let case = format!("mode={mode:?}, NO_COLOR={no_color:?}");
        // Escape codes that the console does not interpret would show up in the text.
        assert_eq!(text, ENTRY, "{case}");
        let key = ENTRY.find('"').unwrap();
        assert_eq!(colors[key] == CYAN, colored, "{case}: {colors:?}");
        // Without color, the whole line keeps the color of its indentation.
        assert_eq!(
            colors.iter().all(|color| *color == colors[0]),
            !colored,
            "{case}: {colors:?}"
        );
    }
}
