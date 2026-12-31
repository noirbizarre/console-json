//! Streaming JSON pretty printing with terminal-aware colors.
//!
//! Use [`write_json_stdout`] for automatic stdout terminal detection. Generic
//! writers always use pretty formatting and default to uncolored JSON because
//! [`std::io::Write`] cannot identify a TTY. Stdout helpers use pretty formatting
//! on terminals and compact, uncolored JSON for pipes and redirection.
//!
//! ```
//! use console_json::{ColorMode, JsonOptions, write_json, write_json_with_options};
//!
//! let value = serde_json::json!({"ready": true, "items": [1, 2]});
//! let mut plain = Vec::new();
//! write_json(&mut plain, &value)?;
//! assert_eq!(plain, serde_json::to_vec_pretty(&value)?);
//!
//! let mut colored = Vec::new();
//! write_json_with_options(
//!     &mut colored,
//!     &value,
//!     JsonOptions::default().color(ColorMode::Always),
//! )?;
//! # Ok::<(), console_json::Error>(())
//! ```
//!
//! Pretty output uses Serde JSON's two-space indentation. No output appends a
//! newline or flushes. Errors can leave partial output, including an unfinished style.
//! Values are serialized directly; the document is never buffered or reparsed.

#![warn(missing_docs)]

use std::io::{self, IsTerminal, Write};

use serde::Serialize;

pub mod error;
mod formatter;
mod options;

pub use error::{Error, Result};
pub use options::{ColorMode, JsonOptions, Theme};

// Nothing else compiles the README examples, so a broken one would reach crates.io.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExamples;

/// Write pretty JSON to an arbitrary writer, without automatic colors.
///
/// For automatic terminal detection, use [`write_json_stdout`].
///
/// # Errors
///
/// Returns [`Error::Render`] if serialization or writing fails.
pub fn write_json<W: Write + ?Sized, T: Serialize + ?Sized>(
    writer: &mut W,
    value: &T,
) -> Result<()> {
    write_json_with_options(writer, value, JsonOptions::default())
}

/// Write pretty JSON with a color mode and theme.
///
/// [`ColorMode::Auto`] is plain for arbitrary writers, even a stdout handle:
/// use [`write_json_stdout_with_options`] for destination-aware detection, or
/// [`ColorMode::Always`] to explicitly request colors.
///
/// # Errors
///
/// Returns [`Error::Render`] if serialization or writing fails.
pub fn write_json_with_options<W: Write + ?Sized, T: Serialize + ?Sized>(
    writer: &mut W,
    value: &T,
    options: JsonOptions,
) -> Result<()> {
    // A generic writer cannot be identified as a terminal, so only an explicit request colors it.
    let enabled = options.color == ColorMode::Always;
    render(writer, value, options, enabled)
}

/// Write JSON to locked stdout with automatic terminal detection.
///
/// Colors follow the [`console_colors`] precedence: the choice recorded with
/// [`console_colors::set_color_choice`], then `NO_COLOR`, `FORCE_COLOR`,
/// `CLICOLOR_FORCE`, `CLICOLOR` and the capabilities of the terminal.
/// Terminals receive pretty JSON, even when colors are disabled. Redirected or
/// piped stdout receives compact, uncolored JSON.
///
/// # Errors
///
/// Returns [`Error::Render`] if serialization or writing fails.
pub fn write_json_stdout<T: Serialize + ?Sized>(value: &T) -> Result<()> {
    write_json_stdout_with_options(value, JsonOptions::default())
}

/// Write JSON to locked stdout with explicit color and theme options.
///
/// Terminals receive pretty JSON; pipes and redirected stdout always receive
/// compact, uncolored JSON, regardless of the selected color mode.
/// On terminals, [`ColorMode::Auto`] follows the [`console_colors`] precedence,
/// including the choice recorded with [`console_colors::set_color_choice`].
/// [`ColorMode::Always`] and [`ColorMode::Never`] override that choice and the
/// environment for this call only, without changing the layout.
/// The environment is read on every call. On Windows, writing colors enables ANSI
/// sequences in the console of stdout.
///
/// # Errors
///
/// Returns [`Error::Render`] if serialization or writing fails.
pub fn write_json_stdout_with_options<T: Serialize + ?Sized>(
    value: &T,
    options: JsonOptions,
) -> Result<()> {
    let stdout = io::stdout();
    let mut writer = stdout.lock();
    let is_terminal = writer.is_terminal();
    render_stdout(
        &mut writer,
        value,
        options,
        is_terminal,
        options::stdout_colors,
    )
}

fn render_stdout<W: Write + ?Sized, T: Serialize + ?Sized>(
    writer: &mut W,
    value: &T,
    options: JsonOptions,
    is_terminal: bool,
    detect_colors: impl FnOnce(ColorMode) -> bool,
) -> Result<()> {
    if !is_terminal {
        // Machine consumers need compact JSON without ANSI, even with forced colors.
        serde_json::to_writer(writer, value)?;
        return Ok(());
    }
    let enabled = detect_colors(options.color);
    render(writer, value, options, enabled)
}

fn render<W: Write + ?Sized, T: Serialize + ?Sized>(
    writer: &mut W,
    value: &T,
    options: JsonOptions,
    enabled: bool,
) -> Result<()> {
    let formatter = formatter::JsonFormatter::new(options.theme, enabled);
    let mut serializer = serde_json::Serializer::with_formatter(writer, formatter);
    value.serialize(&mut serializer)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use console_colors::{ColorChoice, set_color_choice};
    use serde_json::json;

    use super::*;

    #[test]
    fn stdout_layout_follows_the_destination_and_colors_follow_detection() {
        let value = json!({"escaped\"key": ["café\n🦀", true, 42, null, {}, []]});
        for mode in [ColorMode::Auto, ColorMode::Always, ColorMode::Never] {
            let options = JsonOptions::default().color(mode);
            for colored in [false, true] {
                let mut actual = Vec::new();
                // Inject terminal status and detection so CI can exercise terminal
                // rendering without a platform-specific PTY.
                render_stdout(&mut actual, &value, options.clone(), true, |asked| {
                    assert_eq!(asked, mode);
                    colored
                })
                .unwrap();
                let actual = String::from_utf8(actual).unwrap();
                assert_eq!(actual.contains('\x1b'), colored);
                assert_eq!(
                    console::strip_ansi_codes(&actual),
                    serde_json::to_string_pretty(&value).unwrap()
                );
            }

            let mut redirected = Vec::new();
            render_stdout(&mut redirected, &value, options, false, |_| {
                panic!("forced colors must not be able to reach redirected output")
            })
            .unwrap();
            assert_eq!(redirected, serde_json::to_vec(&value).unwrap());
        }
    }

    #[test]
    fn stdout_colors_follow_the_recorded_choice_then_the_environment() {
        const PROBE: &str = "CONSOLE_JSON_TEST_STDOUT_COLORS";
        const CHOICE: &str = "CONSOLE_JSON_TEST_CHOICE";

        if let Ok(expected) = std::env::var(PROBE) {
            match std::env::var(CHOICE).as_deref() {
                Ok("always") => set_color_choice(ColorChoice::Always),
                Ok("never") => set_color_choice(ColorChoice::Never),
                _ => {}
            }
            assert_eq!(
                options::stdout_colors(ColorMode::Auto).to_string(),
                expected
            );
            assert!(options::stdout_colors(ColorMode::Always));
            assert!(!options::stdout_colors(ColorMode::Never));
            return;
        }

        // The child's stdout is a pipe, so only a rule that forces color can enable it.
        let cases: [(&[(&str, &str)], bool); 14] = [
            (&[], false),
            (&[("FORCE_COLOR", "1")], true),
            (&[("FORCE_COLOR", "3")], true),
            (&[("FORCE_COLOR", "true"), ("TERM", "dumb")], true),
            (&[("FORCE_COLOR", "0"), ("CLICOLOR_FORCE", "1")], false),
            (&[("FORCE_COLOR", "false"), ("CLICOLOR_FORCE", "1")], false),
            (&[("FORCE_COLOR", ""), ("CLICOLOR_FORCE", "1")], true),
            (&[("CLICOLOR_FORCE", "1"), ("TERM", "dumb")], true),
            (&[("CLICOLOR_FORCE", "0")], false),
            (&[("NO_COLOR", ""), ("FORCE_COLOR", "1")], true),
            (&[("NO_COLOR", "1"), ("FORCE_COLOR", "1")], false),
            (&[("NO_COLOR", "0"), ("CLICOLOR_FORCE", "1")], false),
            (&[(CHOICE, "always"), ("NO_COLOR", "1")], true),
            (&[(CHOICE, "never"), ("FORCE_COLOR", "1")], false),
        ];
        for (variables, expected) in cases {
            // Fresh children isolate the environment and the recorded choice, both process-wide.
            let mut command = Command::new(std::env::current_exe().unwrap());
            command.args([
                "--exact",
                "tests::stdout_colors_follow_the_recorded_choice_then_the_environment",
                "--nocapture",
            ]);
            for name in ["NO_COLOR", "FORCE_COLOR", "CLICOLOR_FORCE", "CLICOLOR"] {
                command.env_remove(name);
            }
            let child = command
                .env("TERM", "xterm-256color")
                .env(PROBE, expected.to_string())
                .envs(variables.iter().copied())
                .output()
                .unwrap();
            assert!(
                child.status.success(),
                "{variables:?}: {}{}",
                String::from_utf8_lossy(&child.stdout),
                String::from_utf8_lossy(&child.stderr)
            );
        }
    }

    struct Fails;

    impl Serialize for Fails {
        fn serialize<S: serde::Serializer>(&self, _: S) -> std::result::Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom(
                "deliberate serialization failure",
            ))
        }
    }

    #[test]
    fn stdout_serialization_errors_are_preserved_in_both_layouts() {
        for terminal in [false, true] {
            for mode in [ColorMode::Auto, ColorMode::Always, ColorMode::Never] {
                let error = render_stdout(
                    &mut Vec::new(),
                    &Fails,
                    JsonOptions::default().color(mode),
                    terminal,
                    |mode| mode == ColorMode::Always,
                )
                .unwrap_err();
                let Error::Render(source) = error;
                assert!(source.is_data());
                assert_eq!(source.to_string(), "deliberate serialization failure");
                assert!(std::error::Error::source(&Error::Render(source)).is_some());
            }
        }
    }

    #[test]
    fn stdout_write_errors_retain_their_io_kind_in_both_layouts() {
        for terminal in [false, true] {
            for mode in [ColorMode::Auto, ColorMode::Always, ColorMode::Never] {
                // An exhausted slice deterministically rejects writes without
                // depending on the OS's broken-pipe signal handling.
                let mut writer: &mut [u8] = &mut [];
                let Error::Render(source) = render_stdout(
                    &mut writer,
                    &json!({"ready": true}),
                    JsonOptions::default().color(mode),
                    terminal,
                    |mode| mode == ColorMode::Always,
                )
                .unwrap_err();
                assert_eq!(source.io_error_kind(), Some(io::ErrorKind::WriteZero));
            }
        }
    }
}
